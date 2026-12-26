//! Native Payroll visibility delegate for the Inbox destination port.
//!
//! This mirrors the retained two-layer TypeScript oracle for the
//! notification-visible Payroll sources:
//!
//! - Layer 1 (`payrollNotificationTarget` in
//!   `modules/people-payroll/server/src/adapters/record-purchases.ts`):
//!   enforced package mode only. A correction resolves to its run when the
//!   correction row joins its run, the reader's frame is holding, a current
//!   `payroll.read` assignment exists, and the `people.payroll` history
//!   decision grants. An advance resolves to itself when the reader is the
//!   advance's person with a current assignment over the engagement scope, or
//!   a current holding `payroll.read` assignment exists, and the same history
//!   decision grants. Misses yield null, never an error.
//! - Layer 2 (the application `payrollCorrectionAlertTarget` /
//!   `payrollAdvanceAlertTarget` fallbacks, used exactly when layer 1 yields
//!   undefined, i.e. outside enforced mode): the correction resolves to its
//!   run for any current holding `payroll.read` assignment; the advance
//!   resolves for its person or any current holding `payroll.read`
//!   assignment. Misses yield null, never an error.
//!
//! projection, including both encoded segments and the `#correction-` /
//! `#payroll-advance-` fragments. Neither branch sets a source override, so
//! the composition final map applies the retained defaults (`{kind, id,
//! href, label}` with `Payroll correction` / `Payroll advance` labels).
//!
//! Nothing here opens a pool, commits, or retries. It runs serializable-safe
//! SELECTs on the caller's connection.
//!
//! Faithful-mirror notes (documented, not silent): the JWT-static
//! `hasPermission` halves are enforced database-current via `iam_role_allows`
//! on the reader's assignment; purchase is evaluated through the native
//! Commercial decision port (`check`, never throwing — layer 1 maps a denied
//! decision to invisible exactly like the retained predicate); the
//! command-side guards authorize commands, not reads. `now` is the database
//! clock, matching the retained `packageClockSql` snapshots.
use crate::adapters::inbox_pg::{InboxTarget, InboxTargetFuture, InboxTargetPort};
use crate::adapters::inbox_targets::{
    encode_uri_component, retained_inbox_destination,
};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use sqlx::{PgConnection, Row};

/// Source types this delegate can prove against Payroll rows.
pub fn is_payroll_inbox_target(source_type: &str) -> bool {
    matches!(source_type, "payroll_correction" | "payroll_advance")
}

/// Retained destination address for one correction, byte-identical to the
/// TypeScript
/// `` `/people/payroll/runs/${encodeURIComponent(runId)}#correction-${encodeURIComponent(id)}` ``.
pub fn payroll_correction_href(run_id: &str, source_id: &str) -> String {
    format!(
        "/people/payroll/runs/{}#correction-{}",
        encode_uri_component(run_id),
        encode_uri_component(source_id),
    )
}

/// Retained destination address for one advance, byte-identical to the
/// TypeScript
/// `` `/people/payroll/advances#payroll-advance-${encodeURIComponent(id)}` ``.
pub fn payroll_advance_href(advance_id: &str) -> String {
    format!(
        "/people/payroll/advances#payroll-advance-{}",
        encode_uri_component(advance_id),
    )
}

/// Layer selection: the retained port runs its scoped proof exactly in
/// enforced mode and defers to the application fallback otherwise (shadow
/// included, mirroring the `!=="enforced"` check).
pub fn uses_enforced_layer(mode: PackageEnforcementMode) -> bool {
    mode == PackageEnforcementMode::Enforced
}

fn unsupported() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INBOX_TARGET_SOURCE_UNSUPPORTED",
        "This Inbox source is not part of the retained projection.",
    )
}

fn owner_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INBOX_TARGET_PORT_UNAVAILABLE",
        "This Inbox destination requires its owning workspace.",
    )
}

fn storage() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INBOX_TARGET_QUERY_FAILED",
        "The Inbox destination is unavailable.",
    )
}

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAYROLL_ACCESS_CHANGED",
        "Choose a current payroll assignment.",
    )
}

fn pivot(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => storage(),
    }
}

/// Native Payroll visibility delegate, composed via
/// `PgInboxTargets::with_delegate`. Payroll-only: every other source type
/// defers to the existing fail-closed behavior instead of inventing a link.
///
/// `branch_id`/`department_id` carry the selected Work frame. The retained
/// correction proof requires a holding frame; the advance proof scopes the
/// frame against the engagement. Neither document read is record-scoped
/// beyond its Company.
pub struct PayrollInboxTargets {
    branch_id: Option<String>,
    department_id: Option<String>,
    assignment_id: Option<String>,
    enforcement: Option<PackageEnforcementMode>,
}

impl PayrollInboxTargets {
    pub fn new(branch_id: Option<&str>, department_id: Option<&str>) -> Self {
        Self {
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            assignment_id: None,
            enforcement: None,
        }
    }

    /// Bind the exact selected assignment. Without it the unit resolves the
    /// highest active assignment for the current user and Company.
    pub fn assignment(mut self, assignment_id: Option<&str>) -> Self {
        self.assignment_id = assignment_id
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        self
    }

    /// Pin the package-enforcement mode. Without it the delegate mirrors the
    /// retained people environment-driven mode exactly. This seam exists so
    /// tests and composition can select a mode deterministically; it never
    /// changes what the mode means.
    pub fn enforcement_mode(mut self, mode: PackageEnforcementMode) -> Self {
        self.enforcement = Some(mode);
        self
    }
}

impl Default for PayrollInboxTargets {
    fn default() -> Self {
        Self::new(None, None)
    }
}

/// Retained `peoplePackageEnforcementMode`, mirrored from the TypeScript
/// oracle: disabled opens the read, a non-local environment fails with the
/// environment code for every non-disabled mode (the oracle guards on
/// `mode !== "disabled"`, shadow included), and an unknown value fails
/// closed with the configuration code.
fn enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    enforcement_mode_for(
        std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")
            .ok()
            .as_deref(),
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
    )
}

/// Pure mirror of the oracle's mode resolution. An unset enforcement
/// variable defaults to disabled, exactly like the oracle's `?? "disabled"`.
fn enforcement_mode_for(
    value: Option<&str>,
    environment: Option<&str>,
) -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match value.unwrap_or("disabled") {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled && environment != Some("local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

/// Retained `companyAuthority` frame half: a branch or department frame is
/// never holding.
fn holding_frame(branch_id: Option<&str>, department_id: Option<&str>) -> bool {
    branch_id.is_none() && department_id.is_none()
}

/// Retained `authority` outside-scope clause for the advance self arm:
/// `(? IS NULL OR engagement_branch = ?)` with the reader's frame bound on
/// both sides, so an unset frame passes, an equal engagement scope passes,
/// and a NULL engagement scope never equals a set frame.
fn frame_matches(
    frame_branch: Option<&str>,
    frame_department: Option<&str>,
    engagement_branch: Option<&str>,
    engagement_department: Option<&str>,
) -> bool {
    frame_branch.is_none_or(|frame| {
        engagement_branch.is_some_and(|branch| branch == frame)
    }) && frame_department.is_none_or(|frame| {
        engagement_department.is_some_and(|department| department == frame)
    })
}

/// Retained assignment half of the oracle: a current assignment for the
/// reader over the given scope. `permission` selects the `assignmentReadSql`
/// shape — `Some` checks the retained permission via `iam_role_allows`, `None`
/// checks bare assignment currency exactly like the permission-free arm.
struct SelectedAssignment<'a> {
    company_id: &'a str,
    user_id: &'a str,
    assignment_id: Option<&'a str>,
    permission: Option<&'a str>,
    scope_branch_id: Option<&'a str>,
    scope_department_id: Option<&'a str>,
    now: i64,
}

async fn selected_assignment(
    c: &mut PgConnection,
    selected: SelectedAssignment<'_>,
) -> Result<bool, BusinessError> {
    let SelectedAssignment {
        company_id,
        user_id,
        assignment_id,
        permission,
        scope_branch_id,
        scope_department_id,
        now,
    } = selected;
    let permission_check = match permission {
        Some(permission) => format!(
            "AND iam_role_allows(g.role,g.company_id,{permission})",
            permission = sql_quote(permission),
        ),
        None => "AND EXISTS(SELECT 1 FROM iam_roles role \
          WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) \
          AND role.status='active')"
            .to_owned(),
    };
    let authorized: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT g.id FROM assignments g \
          WHERE g.company_id=$1 AND g.user_id=$2 AND ($3::text IS NULL OR g.id=$3) \
          AND g.revoked_at IS NULL \
          AND g.valid_from<=$4 AND g.valid_until>$4 \
          AND iam_assignment_active(g.id,$4) \
          AND iam_principal_active(g.user_id,g.company_id,$4) \
          {permission_check} \
          AND (g.scope_kind='holding' \
            OR (g.scope_kind='branch' AND g.scope_node_id=$5) \
            OR (g.scope_kind='department' AND g.scope_node_id=$6)) \
          ORDER BY g.version DESC LIMIT 1",
    )))
    .bind(company_id)
    .bind(user_id)
    .bind(assignment_id)
    .bind(now)
    .bind(scope_branch_id)
    .bind(scope_department_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())?;
    Ok(authorized.is_some())
}

/// Static permission names only; this never interpolates caller input.
fn sql_quote(value: &str) -> String {
    debug_assert!(value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'.'));
    format!("'{value}'")
}

fn history_visible(mode: PackageEnforcementMode, allowed: Option<bool>) -> bool {
    mode != PackageEnforcementMode::Enforced || allowed.unwrap_or(false)
}

/// Retained purchase predicate: the `people.payroll` history decision. A
/// denied decision reads as invisible, exactly like the retained predicate
/// filtering the row out — layer 1 never throws.
async fn payroll_history(
    c: &mut PgConnection,
    company_id: &CompanyId,
    mode: PackageEnforcementMode,
    now: i64,
) -> Result<bool, BusinessError> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(true);
    }
    let catalogue = current_package_catalogue()?;
    let mut reader = PgCapabilityDecisionReader::new(company_id.clone(), c, &catalogue);
    let check = reader
        .check(
            "people.payroll",
            CapabilityPurpose::History,
            mode,
            TimestampMillis::new(now),
        )
        .await
        .map_err(pivot)?;
    Ok(history_visible(
        mode,
        check.decision().map(|decision| decision.allowed),
    ))
}

/// Layer-1 correction proof: the correction row joins its run, the frame is
/// holding, a current `payroll.read` assignment exists, and history grants.
struct Layer1Correction<'a> {
    company: &'a CompanyId,
    user_id: &'a str,
    assignment_id: Option<&'a str>,
    holding_frame: bool,
    mode: PackageEnforcementMode,
    now: i64,
    source_id: &'a str,
}

async fn layer1_correction(
    c: &mut PgConnection,
    correction: Layer1Correction<'_>,
) -> Result<Option<String>, BusinessError> {
    let Layer1Correction {
        company,
        user_id,
        assignment_id,
        holding_frame,
        mode,
        now,
        source_id,
    } = correction;
    let run_id: Option<String> = sqlx::query_scalar(
        "SELECT s.run_id FROM hr_payroll_corrections s \
          JOIN hr_payroll_runs r ON r.id=s.run_id AND r.company_id=s.company_id \
          WHERE s.id=$1 AND s.company_id=$2",
    )
    .bind(source_id)
    .bind(company.as_str())
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())?;
    let Some(run_id) = run_id else {
        return Ok(None);
    };
    if !holding_frame {
        return Ok(None);
    }
    if !selected_assignment(
        c,
        SelectedAssignment {
            company_id: company.as_str(),
            user_id,
            assignment_id,
            permission: Some("payroll.read"),
            scope_branch_id: None,
            scope_department_id: None,
            now,
        },
    )
    .await?
    {
        return Ok(None);
    }
    if !payroll_history(c, company, mode, now).await? {
        return Ok(None);
    }
    Ok(Some(run_id))
}

/// Layer-1 advance proof: the person-or-privileged policy plus history.
struct Layer1Advance<'a> {
    company: &'a CompanyId,
    user_id: &'a str,
    assignment_id: Option<&'a str>,
    branch_id: Option<&'a str>,
    department_id: Option<&'a str>,
    mode: PackageEnforcementMode,
    now: i64,
    source_id: &'a str,
}

async fn layer1_advance(
    c: &mut PgConnection,
    advance: Layer1Advance<'_>,
) -> Result<Option<String>, BusinessError> {
    let Layer1Advance {
        company,
        user_id,
        assignment_id,
        branch_id,
        department_id,
        mode,
        now,
        source_id,
    } = advance;
    let row = sqlx::query(
        "SELECT s.id,payroll_engagement.branch_id,payroll_engagement.department_id,p.user_id \
          FROM hr_payroll_advances s \
          JOIN hr_engagements payroll_engagement \
            ON payroll_engagement.id=s.engagement_id \
            AND payroll_engagement.company_id=s.company_id \
          JOIN hr_people p ON p.id=s.person_id AND p.id=payroll_engagement.person_id \
            AND p.company_id=s.company_id \
          WHERE s.id=$1 AND s.company_id=$2",
    )
    .bind(source_id)
    .bind(company.as_str())
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())?;
    let Some(row) = row else {
        return Ok(None);
    };
    let id: String = row.try_get("id").map_err(|_| storage())?;
    let engagement_branch: Option<String> =
        row.try_get("branch_id").map_err(|_| storage())?;
    let engagement_department: Option<String> =
        row.try_get("department_id").map_err(|_| storage())?;
    let person_user: Option<String> = row.try_get("user_id").map_err(|_| storage())?;
    let frame_matches = frame_matches(
        branch_id,
        department_id,
        engagement_branch.as_deref(),
        engagement_department.as_deref(),
    );
    // Self arm: the reader is the advance's person, the frame matches the
    // engagement scope, and a current assignment covers that scope.
    let is_self = person_user.as_deref() == Some(user_id);
    let self_visible = is_self
        && frame_matches
        && selected_assignment(
            c,
            SelectedAssignment {
                company_id: company.as_str(),
                user_id,
                assignment_id,
                permission: None,
                scope_branch_id: engagement_branch.as_deref(),
                scope_department_id: engagement_department.as_deref(),
                now,
            },
        )
        .await?;
    // Privileged arm: holding frame plus a current payroll.read assignment.
    let privileged_visible = holding_frame(branch_id, department_id)
        && selected_assignment(
            c,
            SelectedAssignment {
                company_id: company.as_str(),
                user_id,
                assignment_id,
                permission: Some("payroll.read"),
                scope_branch_id: None,
                scope_department_id: None,
                now,
            },
        )
        .await?;
    if !(self_visible || privileged_visible) {
        return Ok(None);
    }
    if !payroll_history(c, company, mode, now).await? {
        return Ok(None);
    }
    Ok(Some(id))
}

/// Layer-2 correction fallback, literal mirror: any current holding
/// `payroll.read` assignment resolves the run. No principal check, exactly
/// like the retained query.
const LAYER2_CORRECTION_SQL: &str = "SELECT c.run_id FROM hr_payroll_corrections c \
          JOIN assignments a ON a.company_id=c.company_id AND a.user_id=$1 \
          WHERE c.id=$2 AND c.company_id=$3 \
          AND ($5::text IS NULL OR a.id=$5) \
          AND a.scope_kind='holding' AND a.revoked_at IS NULL \
          AND iam_assignment_active(a.id,$4) \
          AND iam_role_allows(a.role,a.company_id,'payroll.read') \
          LIMIT 1";

async fn layer2_correction(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    assignment_id: Option<&str>,
    now: i64,
    source_id: &str,
) -> Result<Option<String>, BusinessError> {
    sqlx::query_scalar(LAYER2_CORRECTION_SQL)
    .bind(user_id)
    .bind(source_id)
    .bind(company_id)
    .bind(now)
    .bind(assignment_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())
}

const LAYER2_ADVANCE_SQL: &str = "SELECT a.id FROM hr_payroll_advances a \
          JOIN hr_people p ON p.id=a.person_id AND p.company_id=a.company_id \
          WHERE a.id=$1 AND a.company_id=$2 \
          AND (p.user_id=$3 OR EXISTS( \
            SELECT 1 FROM assignments x \
            WHERE x.company_id=a.company_id AND x.user_id=$4 \
            AND ($6::text IS NULL OR x.id=$6) \
            AND x.scope_kind='holding' AND x.revoked_at IS NULL \
            AND iam_assignment_active(x.id,$5) \
            AND iam_role_allows(x.role,x.company_id,'payroll.read'))) \
          LIMIT 1";

/// Layer-2 advance fallback, literal mirror: the advance's person or any
/// current holding `payroll.read` assignment resolves the advance.
async fn layer2_advance(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    assignment_id: Option<&str>,
    now: i64,
    source_id: &str,
) -> Result<Option<String>, BusinessError> {
    sqlx::query_scalar(LAYER2_ADVANCE_SQL)
    .bind(source_id)
    .bind(company_id)
    .bind(user_id)
    .bind(user_id)
    .bind(now)
    .bind(assignment_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())
}

const PINNED_CURRENT_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments a \
     WHERE a.company_id=$1 AND a.user_id=$2 AND a.id=$3 \
     AND a.revoked_at IS NULL \
     AND a.valid_from<=$4 AND a.valid_until>$4 \
     AND iam_assignment_active(a.id,$4) \
     AND iam_principal_active(a.user_id,a.company_id,$4))";

async fn pinned_current(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    assignment_id: Option<&str>,
    now: i64,
) -> Result<bool, BusinessError> {
    let Some(assignment_id) = assignment_id else {
        return Ok(true);
    };
    sqlx::query_scalar(PINNED_CURRENT_SQL)
        .bind(company_id)
        .bind(user_id)
        .bind(assignment_id)
        .bind(now)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| storage())
}

const CORRECTION_EXISTS_SQL: &str = "SELECT EXISTS(SELECT 1 FROM hr_payroll_corrections s \
          JOIN hr_payroll_runs r ON r.id=s.run_id AND r.company_id=s.company_id \
          WHERE s.id=$1 AND s.company_id=$2)";

const ADVANCE_EXISTS_SQL: &str = "SELECT EXISTS(SELECT 1 FROM hr_payroll_advances s \
          JOIN hr_engagements payroll_engagement \
            ON payroll_engagement.id=s.engagement_id \
            AND payroll_engagement.company_id=s.company_id \
          JOIN hr_people p ON p.id=s.person_id AND p.id=payroll_engagement.person_id \
            AND p.company_id=s.company_id \
          WHERE s.id=$1 AND s.company_id=$2)";

async fn recognized(
    c: &mut PgConnection,
    company_id: &str,
    source_type: &str,
    source_id: &str,
) -> Result<bool, BusinessError> {
    let sql = match source_type {
        "payroll_correction" => CORRECTION_EXISTS_SQL,
        "payroll_advance" => ADVANCE_EXISTS_SQL,
        _ => return Ok(false),
    };
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(source_id)
        .bind(company_id)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| storage())
}

fn deferral(source_type: &str, source_id: &str) -> Option<BusinessError> {
    if is_payroll_inbox_target(source_type) {
        return None;
    }
    if retained_inbox_destination(source_type, source_id).is_some() {
        Some(owner_unavailable())
    } else {
        Some(unsupported())
    }
}

impl InboxTargetPort for PayrollInboxTargets {
    fn target<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        source_type: &'a str,
        source_id: &'a str,
        _source_version: i64,
    ) -> InboxTargetFuture<'a> {
        Box::pin(async move {
            if let Some(error) = deferral(source_type, source_id) {
                return Err(error);
            }
            let company = CompanyId::new(company_id).map_err(|_| storage())?;
            let mode = match self.enforcement {
                Some(mode) => mode,
                None => enforcement_mode()?,
            };
            let now: i64 = sqlx::query_scalar(
                "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
            )
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| storage())?;
            let branch_id = self.branch_id.as_deref();
            let department_id = self.department_id.as_deref();
            let assignment_id = self.assignment_id.as_deref();
            match source_type {
                "payroll_correction" => {
                    if assignment_id.is_some()
                        && recognized(connection, company.as_str(), source_type, source_id).await?
                        && !pinned_current(
                            connection,
                            company.as_str(),
                            user_id,
                            assignment_id,
                            now,
                        )
                        .await?
                    {
                        return Err(access_changed());
                    }
                    let run_id = if uses_enforced_layer(mode) {
                        layer1_correction(
                            connection,
                            Layer1Correction {
                                company: &company,
                                user_id,
                                assignment_id,
                                holding_frame: holding_frame(branch_id, department_id),
                                mode,
                                now,
                                source_id,
                            },
                        )
                        .await?
                    } else {
                        layer2_correction(
                            connection,
                            company.as_str(),
                            user_id,
                            assignment_id,
                            now,
                            source_id,
                        )
                            .await?
                    };
                    let Some(run_id) = run_id else {
                        return Ok(None);
                    };
                    // No source override: the composition final map applies
                    // the retained correction default.
                    Ok(Some(InboxTarget {
                        href: Some(payroll_correction_href(&run_id, source_id)),
                        source: None,
                    }))
                }
                "payroll_advance" => {
                    if assignment_id.is_some()
                        && recognized(connection, company.as_str(), source_type, source_id).await?
                        && !pinned_current(
                            connection,
                            company.as_str(),
                            user_id,
                            assignment_id,
                            now,
                        )
                        .await?
                    {
                        return Err(access_changed());
                    }
                    let advance_id = if uses_enforced_layer(mode) {
                        layer1_advance(
                            connection,
                            Layer1Advance {
                                company: &company,
                                user_id,
                                assignment_id,
                                branch_id,
                                department_id,
                                mode,
                                now,
                                source_id,
                            },
                        )
                        .await?
                    } else {
                        layer2_advance(
                            connection,
                            company.as_str(),
                            user_id,
                            assignment_id,
                            now,
                            source_id,
                        )
                            .await?
                    };
                    let Some(advance_id) = advance_id else {
                        return Ok(None);
                    };
                    // No source override: the composition final map applies
                    // the retained advance default.
                    Ok(Some(InboxTarget {
                        href: Some(payroll_advance_href(&advance_id)),
                        source: None,
                    }))
                }
                _ if retained_inbox_destination(source_type, source_id).is_some() => {
                    Err(owner_unavailable())
                }
                _ => Err(unsupported()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::inbox_targets::source_record_label;

    #[test]
    fn routing_covers_only_the_payroll_slice() {
        assert!(is_payroll_inbox_target("payroll_correction"));
        assert!(is_payroll_inbox_target("payroll_advance"));
        for other in [
            "notice",
            "collaboration_action",
            "calendar_appointment",
            "crm_lead",
            "commerce_order",
            "invoice",
            "refund",
            "supplier_batch",
            "support_ticket",
            "payroll",
            "future_source",
            "",
        ] {
            assert!(!is_payroll_inbox_target(other), "{other}");
        }
    }

    #[test]
    fn deferral_decides_non_payroll_sources_before_any_gate() {
        assert!(deferral("payroll_correction", "cor-1").is_none());
        assert!(deferral("payroll_advance", "adv-1").is_none());
        let owned = deferral("support_ticket", "t-1").expect("retained owner source must defer");
        assert_eq!(owned.code, "INBOX_TARGET_PORT_UNAVAILABLE");
        let unknown = deferral("future_source", "x").expect("unknown source must defer");
        assert_eq!(unknown.code, "INBOX_TARGET_SOURCE_UNSUPPORTED");
    }

    #[test]
    fn hrefs_encode_both_segments_exactly_like_the_typescript_projection() {
        assert_eq!(
            payroll_correction_href("run-1", "cor-1"),
            "/people/payroll/runs/run-1#correction-cor-1"
        );
        assert_eq!(
            payroll_correction_href("seg/one two", "a b"),
            "/people/payroll/runs/seg%2Fone%20two#correction-a%20b"
        );
        assert_eq!(
            payroll_advance_href("adv-1"),
            "/people/payroll/advances#payroll-advance-adv-1"
        );
        assert_eq!(
            payroll_advance_href("seg/one two"),
            "/people/payroll/advances#payroll-advance-seg%2Fone%20two"
        );
        assert_eq!(
            payroll_advance_href("😀"),
            "/people/payroll/advances#payroll-advance-%F0%9F%98%80"
        );
    }

    #[test]
    fn enforced_mode_selects_the_scoped_layer() {
        assert!(uses_enforced_layer(PackageEnforcementMode::Enforced));
        assert!(!uses_enforced_layer(PackageEnforcementMode::Disabled));
        assert!(!uses_enforced_layer(PackageEnforcementMode::Shadow));
    }

    #[test]
    fn payroll_kinds_keep_their_retained_labels() {
        assert_eq!(source_record_label("payroll_correction"), "Payroll correction");
        assert_eq!(source_record_label("payroll_advance"), "Payroll advance");
    }

    #[test]
    fn enforcement_mode_defaults_disabled_and_ignores_environment() {
        for environment in [None, Some("local"), Some("production"), Some("staging")] {
            assert_eq!(
                enforcement_mode_for(None, environment).ok(),
                Some(PackageEnforcementMode::Disabled)
            );
            assert_eq!(
                enforcement_mode_for(Some("disabled"), environment).ok(),
                Some(PackageEnforcementMode::Disabled)
            );
        }
    }

    #[test]
    fn enforcement_mode_requires_local_for_shadow_and_enforced() {
        // The oracle guards on `mode !== "disabled"`: shadow outside a
        // local environment fails with the environment code, never silently
        // degrades to the layer-2 fallback.
        for value in ["shadow", "enforced"] {
            assert_eq!(
                enforcement_mode_for(Some(value), Some("local")).ok(),
                Some(if value == "shadow" {
                    PackageEnforcementMode::Shadow
                } else {
                    PackageEnforcementMode::Enforced
                }),
                "{value}"
            );
            for environment in [None, Some("production"), Some("staging"), Some("")] {
                let error = enforcement_mode_for(Some(value), environment)
                    .unwrap_err();
                assert_eq!(error.kind, FailureKind::Unavailable, "{value}");
                assert_eq!(error.code, "PACKAGE_ENFORCEMENT_ENVIRONMENT", "{value}");
                assert_eq!(
                    error.message,
                    "Package enforcement is unavailable in this environment.",
                    "{value}"
                );
            }
        }
    }

    #[test]
    fn enforcement_mode_unknown_values_fail_closed_with_configuration_code() {
        for value in ["", "enforce", "ENFORCED", "on", "true"] {
            let error = enforcement_mode_for(Some(value), Some("local")).unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable, "{value:?}");
            assert_eq!(error.code, "PACKAGE_ENFORCEMENT_CONFIGURATION", "{value:?}");
            assert_eq!(error.message, "Package enforcement is unavailable.", "{value:?}");
        }
    }

    #[test]
    fn holding_frame_requires_both_frames_unset() {
        assert!(holding_frame(None, None));
        assert!(!holding_frame(Some("branch"), None));
        assert!(!holding_frame(None, Some("department")));
        assert!(!holding_frame(Some("branch"), Some("department")));
        assert!(!holding_frame(Some(""), None));
    }

    #[test]
    fn frame_matches_mirrors_the_retained_null_or_equal_clause() {
        // Unset reader frame passes against any engagement scope.
        assert!(frame_matches(None, None, None, None));
        assert!(frame_matches(None, None, Some("b1"), Some("d1")));
        // Equal engagement scope passes; a different one does not.
        assert!(frame_matches(Some("b1"), Some("d1"), Some("b1"), Some("d1")));
        assert!(frame_matches(Some("b1"), None, Some("b1"), Some("d9")));
        assert!(!frame_matches(Some("b1"), None, Some("b2"), None));
        assert!(!frame_matches(None, Some("d1"), None, Some("d2")));
        // A NULL engagement scope never equals a set frame (SQL NULL = ?).
        assert!(!frame_matches(Some("b1"), None, None, None));
        assert!(!frame_matches(None, Some("d1"), None, None));
        assert!(!frame_matches(Some("b1"), Some("d1"), None, Some("d1")));
    }

    #[test]
    fn delegate_builders_pin_frame_assignment_and_mode() {
        let default = PayrollInboxTargets::default();
        assert_eq!(default.branch_id, None);
        assert_eq!(default.department_id, None);
        assert_eq!(default.assignment_id, None);
        assert_eq!(default.enforcement, None);

        let framed = PayrollInboxTargets::new(Some("b1"), Some("d1"));
        assert_eq!(framed.branch_id.as_deref(), Some("b1"));
        assert_eq!(framed.department_id.as_deref(), Some("d1"));

        // An empty assignment pin binds nothing, exactly like the retained
        // highest-active-assignment resolution when unpinned.
        assert_eq!(
            PayrollInboxTargets::new(None, None)
                .assignment(Some(""))
                .assignment_id,
            None
        );
        assert_eq!(
            PayrollInboxTargets::new(None, None)
                .assignment(Some("grant-1"))
                .assignment_id
                .as_deref(),
            Some("grant-1")
        );
        assert_eq!(
            PayrollInboxTargets::new(None, None)
                .enforcement_mode(PackageEnforcementMode::Shadow)
                .enforcement,
            Some(PackageEnforcementMode::Shadow)
        );
    }

    #[test]
    fn fail_closed_error_codes_are_pinned() {
        let error = unsupported();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "INBOX_TARGET_SOURCE_UNSUPPORTED");
        assert_eq!(
            error.message,
            "This Inbox source is not part of the retained projection."
        );

        let error = owner_unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "INBOX_TARGET_PORT_UNAVAILABLE");
        assert_eq!(
            error.message,
            "This Inbox destination requires its owning workspace."
        );

        let error = storage();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "INBOX_TARGET_QUERY_FAILED");
        assert_eq!(error.message, "The Inbox destination is unavailable.");
    }

    #[test]
    fn history_denial_is_invisible_and_never_selects_the_fallback() {
        assert!(!history_visible(PackageEnforcementMode::Enforced, None));
        assert!(!history_visible(
            PackageEnforcementMode::Enforced,
            Some(false)
        ));
        assert!(history_visible(
            PackageEnforcementMode::Enforced,
            Some(true)
        ));
        assert!(uses_enforced_layer(PackageEnforcementMode::Enforced));
    }

    #[test]
    fn shadow_history_denial_never_blocks() {
        for mode in [
            PackageEnforcementMode::Disabled,
            PackageEnforcementMode::Shadow,
        ] {
            assert!(history_visible(mode, None), "{mode:?}");
            assert!(history_visible(mode, Some(false)), "{mode:?}");
            assert!(history_visible(mode, Some(true)), "{mode:?}");
            assert!(!uses_enforced_layer(mode), "{mode:?}");
        }
    }

    #[test]
    fn layer2_advance_rejects_a_foreign_company_person() {
        assert!(LAYER2_ADVANCE_SQL.contains("p.company_id=a.company_id"));
        assert!(LAYER2_ADVANCE_SQL.contains("a.company_id=$2"));
        assert!(LAYER2_ADVANCE_SQL.contains("x.company_id=a.company_id"));
    }

    #[test]
    fn layer2_arms_pin_selected_assignment() {
        assert!(LAYER2_CORRECTION_SQL.contains("($5::text IS NULL OR a.id=$5)"));
        assert!(LAYER2_ADVANCE_SQL.contains("($6::text IS NULL OR x.id=$6)"));
        assert!(LAYER2_ADVANCE_SQL.contains("p.user_id=$3 OR EXISTS("));
    }

    #[test]
    fn revoked_pin_denial_is_the_retained_payroll_error() {
        let denied = access_changed();
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert_eq!(denied.code, "PAYROLL_ACCESS_CHANGED");
        assert_eq!(denied.message, "Choose a current payroll assignment.");
        assert!(PINNED_CURRENT_SQL.contains("a.company_id=$1 AND a.user_id=$2 AND a.id=$3"));
        assert!(PINNED_CURRENT_SQL.contains("a.revoked_at IS NULL"));
        assert!(PINNED_CURRENT_SQL.contains("iam_assignment_active(a.id,$4)"));
        assert!(PINNED_CURRENT_SQL.contains("iam_principal_active(a.user_id,a.company_id,$4)"));
    }

    #[test]
    fn recognized_rows_keep_their_company_joins() {
        assert!(CORRECTION_EXISTS_SQL.contains("r.company_id=s.company_id"));
        assert!(CORRECTION_EXISTS_SQL.contains("s.company_id=$2"));
        assert!(ADVANCE_EXISTS_SQL.contains("payroll_engagement.company_id=s.company_id"));
        assert!(ADVANCE_EXISTS_SQL.contains("p.company_id=s.company_id"));
        assert!(ADVANCE_EXISTS_SQL.contains("s.company_id=$2"));
    }
}
