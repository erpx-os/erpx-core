//! Erpx manage-authority port on caller-owned transactions.
//!
//! Composition retains both units (Holding for work/account reads, Control
//! for Platform reads), verifies the session, resolves the `erpx` company
//! hint, and extracts the header/cookie facts. This adapter then proves the
//! exact TS gates (`domain::erpx_manage_authority`) reading current facts
//! through the existing native builders and byte-pinned control plans:
//! selected-work inspection + current IAM facts on Holding, and
//! `PC_PLATFORM_CONTEXT_ASSIGNMENTS` / `PC_PLATFORM_REVOKED_SESSION` /
//! `PC_WORKSPACE_PREFERENCE` / `PC_PROVIDER_CONTEXT` /
//! `PC_MANAGE_ERPX_GRANTS` on their owning units. Plans are executed after
//! numbering their `?` markers; no new SQL is introduced for those reads.
//! The account fallback is an existence probe over `PC_MANAGE_ERPX_GRANTS`
//! (the same plan the TS `canEnterManageErpx` predicate uses) instead of
//! the TS resolved-options list; see the lead report for the note.

use super::control_read_plan::{
    PC_MANAGE_ERPX_GRANTS, PC_PLATFORM_CONTEXT_ASSIGNMENTS, PC_PLATFORM_REVOKED_SESSION,
    PC_PROVIDER_CONTEXT, PC_WORKSPACE_PREFERENCE, plan,
};
use super::permission_catalog::permission_catalog;
use super::postgres_effective_authority::current_iam_authority_facts;
use super::postgres_work_context::PgWorkContextReader;
use crate::application::effective_authority::evaluate_current_iam_authority;
use crate::application::work_context::inspect_current_work_selection;
use crate::domain::effective_authority::IamAuthorityQuery;
use crate::domain::erpx_manage_authority as gate;
use crate::domain::work_context::{
    WorkAssignmentFact, WorkContextRequest, WorkScopeKind, WorkspaceLineageFact,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, RecordId, TimestampMillis, UserId,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};

#[derive(Clone)]
struct SnapshotClock(i64);
impl Clock for SnapshotClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_ACCESS_UNAVAILABLE",
        "Unable to read current account access.",
    )
}

fn iam_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "IAM_AUTHORITY_UNAVAILABLE",
        "Unable to read current authority.",
    )
}

/// Caller-verified inputs. `company_id` is the resolved company for the
/// `erpx` holding scope (composition owns the TS `nativeCompanyHint`
/// precedence); `session_expires_at` comes from the verified session.
#[derive(Clone, Debug)]
pub struct ManageErpxRequest {
    pub user_id: String,
    pub session_id: String,
    pub session_expires_at: i64,
    pub company_id: String,
    pub headers: gate::ManageHeaders,
    /// True only on the admin product host, where the provider-context
    /// seed participates in platform selection (TS `selection` port).
    pub is_admin_host: bool,
    /// Decoded `erpx_assignment_platform` cookie value, if present.
    pub selected_cookie: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManageErpxContext {
    pub user_id: String,
    pub work_assignment_id: String,
    pub work_role: String,
    pub platform_assignment_id: String,
    pub platform_role: String,
    pub platform_assignment_ids: Vec<String>,
}

pub(crate) enum Bind {
    Text(String),
    Int(i64),
}

fn numbered(sql: &str, count: usize) -> Result<String, BusinessError> {
    let mut out = String::with_capacity(sql.len() + count * 2);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    if index != count {
        return Err(iam_unavailable());
    }
    Ok(out)
}

/// Execute one pinned plan on the caller's connection. Only the bind shapes
/// used by this port are supported; anything else is a programming error
/// surfaced as IAM unavailability rather than a partial read.
pub(crate) async fn run_plan(
    connection: &mut PgConnection,
    kind: &str,
    binds: &[Bind],
    persistence: BusinessError,
) -> Result<Vec<sqlx::postgres::PgRow>, BusinessError> {
    let values: Vec<Value> = binds
        .iter()
        .map(|bind| match bind {
            Bind::Text(value) => Value::from(value.clone()),
            Bind::Int(value) => Value::from(*value),
        })
        .collect();
    let planned = plan(kind, &values)?;
    let sql = numbered(planned.sql, binds.len())?;
    let persistence = move |_: sqlx::Error| persistence.clone();
    match binds {
        [] => sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .fetch_all(&mut *connection)
            .await
            .map_err(persistence),
        [Bind::Text(a)] => sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .bind(a)
            .fetch_all(&mut *connection)
            .await
            .map_err(persistence),
        [Bind::Text(a), Bind::Text(b)] => sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .bind(a)
            .bind(b)
            .fetch_all(&mut *connection)
            .await
            .map_err(persistence),
        [Bind::Text(a), Bind::Int(b), Bind::Int(c)] => {
            sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                .bind(a)
                .bind(b)
                .bind(c)
                .fetch_all(&mut *connection)
                .await
                .map_err(persistence)
        }
        [
            Bind::Text(a),
            Bind::Int(b),
            Bind::Int(c),
            Bind::Int(d),
            Bind::Int(e),
        ] => sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
            .bind(a)
            .bind(b)
            .bind(c)
            .bind(d)
            .bind(e)
            .fetch_all(&mut *connection)
            .await
            .map_err(persistence),
        _ => Err(iam_unavailable()),
    }
}

/// TS work-model messages for the two fallback codes; every other work
/// failure keeps the native resolver's own business error unchanged.
fn work_error(error: BusinessError) -> BusinessError {
    match error.code {
        "WORK_ROLE_REQUIRED" => BusinessError::new(
            FailureKind::Conflict,
            "WORK_ROLE_REQUIRED",
            "Choose a work role to continue.",
        ),
        "WORK_ROLE_UNAVAILABLE" => BusinessError::new(
            FailureKind::Conflict,
            "WORK_ROLE_UNAVAILABLE",
            "Your selected role no longer covers this workspace. Choose an available role.",
        ),
        _ => error,
    }
}

fn transaction_business(
    error: PgTransactionError<BusinessError>,
    persistence: BusinessError,
) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => persistence,
    }
}

fn selected_scope_kind(
    assignment: &WorkAssignmentFact,
    _workspace: &WorkspaceLineageFact,
) -> WorkScopeKind {
    assignment.scope_kind
}

async fn read_work_facts(
    holding: &mut PgConnection,
    input: &ManageErpxRequest,
    now: i64,
) -> Result<gate::WorkFacts, BusinessError> {
    let holding_id = HoldingId::new(gate::ERPX_HOLDING_ID).map_err(|_| unavailable())?;
    let request = WorkContextRequest {
        holding_id: holding_id.clone(),
        company_id: CompanyId::new(input.company_id.clone()).map_err(|_| unavailable())?,
        branch_slug: None,
        department_slug: None,
        session_id: RecordId::new(input.session_id.clone()).map_err(|_| unavailable())?,
        user_id: UserId::new(input.user_id.clone()).map_err(|_| unavailable())?,
        session_expires_at: input.session_expires_at,
        expected: None,
        mutation: false,
    };
    let selection = inspect_current_work_selection(
        &mut PgWorkContextReader::new(holding_id, &mut *holding),
        &SnapshotClock(now),
        &request,
    )
    .await
    .map_err(|error| work_error(transaction_business(error, unavailable())))?;
    let iam = current_iam_authority_facts(
        &mut *holding,
        &IamAuthorityQuery {
            company_id: request.company_id.clone(),
            user_id: request.user_id.clone(),
            role: selection.assignment().role.clone(),
            session_id: Some(request.session_id.clone()),
        },
        now,
    )
    .await
    .map_err(|error| transaction_business(error, iam_unavailable()))?;
    let evaluated = evaluate_current_iam_authority(&iam, now)?;
    let catalog = permission_catalog()?;
    let assignment = selection.assignment();
    let scope_kind = selected_scope_kind(assignment, selection.workspace());
    Ok(gate::WorkFacts {
        user_id: assignment.user_id.as_str().to_owned(),
        holding_id: request.holding_id.as_str().to_owned(),
        scope_kind,
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        has_manage_permission: gate::has_manage_erpx_access(
            catalog,
            &scope_kind,
            &evaluated.permissions,
        ),
    })
}

/// Account-access fallback probe: any current holding-scope grant for the
/// user on the Holding unit (`PC_MANAGE_ERPX_GRANTS` already filters
/// `scope_kind='holding'`, active companies and the validity window).
async fn has_holding_assignment(
    holding: &mut PgConnection,
    user_id: &str,
    now: i64,
) -> Result<bool, BusinessError> {
    let rows = run_plan(
        &mut *holding,
        PC_MANAGE_ERPX_GRANTS,
        &[
            Bind::Text(user_id.to_owned()),
            Bind::Int(now),
            Bind::Int(now),
            Bind::Int(now),
            Bind::Int(now),
        ],
        unavailable(),
    )
    .await?;
    Ok(!rows.is_empty())
}

/// Platform resolution in TS order: assignments, revoked probe, saved
/// preference, admin provider seed, selection, IAM authority. The revoked
/// and no-assignment failures use the exact TS wire codes/messages.
pub(crate) async fn read_platform_facts(
    control: &mut PgConnection,
    user_id: &str,
    session_id: &str,
    is_admin_host: bool,
    selected_cookie: Option<&str>,
    now: i64,
) -> Result<gate::PlatformFacts, BusinessError> {
    let rows = run_plan(
        &mut *control,
        PC_PLATFORM_CONTEXT_ASSIGNMENTS,
        &[
            Bind::Text(user_id.to_owned()),
            Bind::Int(now),
            Bind::Int(now),
        ],
        iam_unavailable(),
    )
    .await?;
    let mut raw = Vec::with_capacity(rows.len());
    for row in &rows {
        let modules_json: String = row.try_get("modules_json").map_err(|_| iam_unavailable())?;
        let modules: Vec<String> =
            serde_json::from_str(&modules_json).map_err(|_| iam_unavailable())?;
        raw.push(gate::PlatformAssignmentFact {
            id: row.try_get("id").map_err(|_| iam_unavailable())?,
            role: row.try_get("role").map_err(|_| iam_unavailable())?,
            modules,
        });
    }
    let revoked = run_plan(
        &mut *control,
        PC_PLATFORM_REVOKED_SESSION,
        &[
            Bind::Text(session_id.to_owned()),
            Bind::Text(user_id.to_owned()),
        ],
        iam_unavailable(),
    )
    .await?;
    if !revoked.is_empty() {
        return Err(gate::platform_session_revoked());
    }
    let preference_rows = run_plan(
        &mut *control,
        PC_WORKSPACE_PREFERENCE,
        &[Bind::Text(user_id.to_owned())],
        iam_unavailable(),
    )
    .await?;
    let saved = preference_rows
        .first()
        .and_then(|row| {
            row.try_get::<Option<String>, _>("platform_assignment_id")
                .ok()
        })
        .flatten();
    let provider_selected = if is_admin_host {
        let provider_rows = run_plan(
            &mut *control,
            PC_PROVIDER_CONTEXT,
            &[Bind::Text(session_id.to_owned())],
            iam_unavailable(),
        )
        .await?;
        match provider_rows.first() {
            Some(row) => {
                let stored_user: String = row.try_get("user_id").map_err(|_| iam_unavailable())?;
                if stored_user != user_id {
                    return Err(gate::provider_context_changed());
                }
                Some(
                    row.try_get::<String, _>("assignment_id")
                        .map_err(|_| iam_unavailable())?,
                )
            }
            None => None,
        }
    } else {
        None
    };
    let selected = gate::select_platform_assignment(
        &raw,
        provider_selected.as_deref(),
        selected_cookie,
        saved.as_deref(),
    )
    .ok_or_else(gate::platform_assignment_forbidden)?;
    let iam = current_iam_authority_facts(
        &mut *control,
        &IamAuthorityQuery {
            company_id: CompanyId::new("platform").map_err(|_| iam_unavailable())?,
            user_id: UserId::new(user_id.to_owned()).map_err(|_| iam_unavailable())?,
            role: selected.role.clone(),
            session_id: Some(RecordId::new(session_id.to_owned()).map_err(|_| iam_unavailable())?),
        },
        now,
    )
    .await
    .map_err(|error| transaction_business(error, iam_unavailable()))?;
    evaluate_current_iam_authority(&iam, now)?;
    Ok(gate::PlatformFacts {
        user_id: user_id.to_owned(),
        assignment_id: selected.id.clone(),
        role: selected.role.clone(),
        assignments: raw
            .into_iter()
            .filter(|assignment| gate::is_role_valid_at_platform_scope(&assignment.role))
            .collect(),
    })
}

/// Prove the manage-Erpx gate on the caller's Holding + Control units.
/// Neither connection is begun, committed or closed here.
pub async fn require_manage_erpx_context(
    control: &mut PgConnection,
    holding: &mut PgConnection,
    input: &ManageErpxRequest,
    now: i64,
) -> Result<ManageErpxContext, BusinessError> {
    gate::require_mutation_headers(&input.headers)?;
    let work = match read_work_facts(&mut *holding, input, now).await {
        Ok(work) => work,
        Err(error) => {
            if gate::is_work_fallback_code(error.code) {
                let has_holding =
                    has_holding_assignment(&mut *holding, &input.user_id, now).await?;
                return Err(gate::resolve_work_error(&error, has_holding));
            }
            return Err(error);
        }
    };
    gate::require_selected_manage_role(&work)?;
    let platform = read_platform_facts(
        &mut *control,
        &input.user_id,
        &input.session_id,
        input.is_admin_host,
        input.selected_cookie.as_deref(),
        now,
    )
    .await?;
    gate::require_platform_agreement(&work, &platform, &input.headers)?;
    Ok(ManageErpxContext {
        user_id: platform.user_id.clone(),
        work_assignment_id: work.assignment_id,
        work_role: work.role,
        platform_assignment_id: platform.assignment_id,
        platform_role: platform.role,
        platform_assignment_ids: platform
            .assignments
            .into_iter()
            .map(|assignment| assignment.id)
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::AssignmentId;

    fn assignment(scope_kind: WorkScopeKind) -> WorkAssignmentFact {
        WorkAssignmentFact {
            id: AssignmentId::new("grant").unwrap(),
            user_id: UserId::new("user").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            role: "holding_owner".into(),
            modules: vec!["iam".into()],
            scope_kind,
            scope_node_id: None,
            version: 1,
            valid_from: 0,
            valid_until: 2_000,
            revoked: false,
        }
    }

    fn workspace(branch_id: Option<&str>, department_id: Option<&str>) -> WorkspaceLineageFact {
        WorkspaceLineageFact {
            company_id: CompanyId::new("company").unwrap(),
            branch_id: branch_id.map(|id| RecordId::new(id).unwrap()),
            department_id: department_id.map(|id| RecordId::new(id).unwrap()),
            branch_slug: None,
            department_slug: None,
        }
    }

    #[test]
    fn holding_selected_role_survives_branch_workspace_lineage() {
        let holding = assignment(WorkScopeKind::Holding);
        assert_eq!(
            selected_scope_kind(&holding, &workspace(Some("branch"), Some("department"))),
            WorkScopeKind::Holding
        );
        assert_eq!(
            selected_scope_kind(&holding, &workspace(Some("branch"), None)),
            WorkScopeKind::Holding
        );
        assert_eq!(
            selected_scope_kind(&holding, &workspace(None, None)),
            WorkScopeKind::Holding
        );
        let branch = assignment(WorkScopeKind::Branch);
        assert_eq!(
            selected_scope_kind(&branch, &workspace(None, None)),
            WorkScopeKind::Branch
        );
    }
}
