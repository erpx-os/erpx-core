//! Owner-local workforce purchase guard for Workflow flow reads.
//!
//! Exact Rust port of the read half of the retained TypeScript
//! `requireWorkforceFlowHistory` + `workforceDocumentFlow`
//! (`adapters/workforce-record-purchases.ts`) for the `leave` kind:
//!
//! 1. people package-enforcement mode (disabled admits with no
//!    access fact and no source check, exactly like the retained
//!    early return);
//! 2. the scoped workforce source read (unpurchased form): current
//!    assignment scope + leave participant/evidence policy, via the
//!    assembled `RD_WORKFORCE_FLOW_SOURCE_*` native statements — a
//!    missing source is `WORKFORCE_SOURCE_NOT_FOUND`;
//! 3. the `people.workforce` history purpose (shadow admits;
//!    enforced evaluates the Commercial catalogue decision) — a
//!    denial is the decision code with the retained message.
//!
//! The decoration is folded into the returned access fact: under
//! enforcement the purchased source read's `can_act` is exactly
//! `draft|rejected ? newWork : settleExisting` over the same
//! catalogue decisions, and a granted history fact makes the
//! purchased read's visibility identical to the unpurchased read's.
use crate::adapters::native_lock_sql::{
    PP_LOCK_PAYROLL_AUTHORITY_ASSIGNMENT_SHARE, lock_statement,
};
use crate::adapters::native_read_sql::{
    RD_WORKFORCE_FLOW_SOURCE_EVIDENCE_AUTH_HR, RD_WORKFORCE_FLOW_SOURCE_EVIDENCE_AUTH_NOHR,
    RD_WORKFORCE_FLOW_SOURCE_EVIDENCE_NOAUTH_HR, RD_WORKFORCE_FLOW_SOURCE_EVIDENCE_NOAUTH_NOHR,
    RD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_AUTH_HR, RD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_AUTH_NOHR,
    RD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_NOAUTH_HR, RD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_NOAUTH_NOHR,
    read_statement,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, CompanyPackageGrant, CompanyPackageHistoryRight,
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{PgConnection, Row};
use std::sync::OnceLock;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The actor facts the retained source read binds. Composition
/// projects its authorized context (incl. the IAM version pins) onto
/// these fields; `has_leave_evidence_read` is the retained
/// `hasPermission(actor, "leave.evidence.read")` result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkforceFlowActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub has_leave_evidence_read: bool,
    pub has_authority_context: bool,
    pub session_id: Option<String>,
    pub authority_revision: Option<i64>,
    pub assignment_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub identity_version: Option<i64>,
    pub emergency_until: Option<i64>,
    pub hr_appointment_version: Option<i64>,
}

/// The purchased-access subset the flow decoration consumes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkforcePurchasedAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

#[derive(Clone)]
enum Bind {
    Text(Option<String>),
    Int(Option<i64>),
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// The assembled guard statements end with the command-assertion
/// image bind (`WHERE visible.image=?`); the read form drops it,
/// leaving exactly the retained `read()` bind list.
fn source_sql(kind: &str) -> String {
    let statement =
        read_statement(kind).expect("workforce flow source statement must be registered");
    let sql = statement
        .sql
        .strip_suffix(" WHERE visible.image=?)")
        .expect("workforce flow source statement must carry the image bind");
    numbered(&format!("{sql})"))
}

/// Retained `peoplePackageEnforcementMode` mirror.
pub(crate) fn people_enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")
        .ok()
        .as_deref()
        .unwrap_or("disabled")
    {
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
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").ok().as_deref() != Some("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

fn catalogue() -> Result<&'static CommercialCatalogue, BusinessError> {
    static CATALOGUE: OnceLock<Result<CommercialCatalogue, String>> = OnceLock::new();
    CATALOGUE
        .get_or_init(|| current_package_catalogue().map_err(|error| error.code.to_owned()))
        .as_ref()
        .map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_CATALOGUE_UNAVAILABLE",
                "The package catalogue is unavailable.",
            )
        })
}

/// `currentAssignmentReadScope` binds for one actor shape.
fn current_binds(actor: &WorkforceFlowActor) -> Vec<Bind> {
    let text = |value: &str| Bind::Text(Some(value.to_owned()));
    let mut binds = vec![
        text(&actor.assignment_id),
        text(&actor.user_id),
        text(&actor.role),
        Bind::Int(actor.assignment_version),
        Bind::Int(actor.assignment_version),
        Bind::Int(actor.role_revision),
        Bind::Int(actor.role_revision),
        Bind::Text(actor.session_id.clone()),
        text(&actor.company_id),
        text(&actor.user_id),
        Bind::Int(actor.identity_version),
        text(&actor.company_id),
        text(&actor.user_id),
        Bind::Int(actor.identity_version),
        Bind::Int(actor.emergency_until),
        Bind::Int(actor.emergency_until),
    ];
    if actor.has_authority_context {
        binds.extend([
            Bind::Text(actor.session_id.clone()),
            text(&actor.company_id),
            text(&actor.user_id),
            text(&actor.assignment_id),
            Bind::Int(actor.authority_revision),
            Bind::Int(actor.assignment_version),
        ]);
    }
    if actor.hr_appointment_version.is_some() {
        binds.extend([
            text(&actor.company_id),
            text(&actor.company_id),
            Bind::Int(actor.hr_appointment_version),
            text(&actor.user_id),
        ]);
    }
    binds
}

fn source_kind(actor: &WorkforceFlowActor) -> &'static str {
    match (
        actor.has_leave_evidence_read,
        actor.has_authority_context,
        actor.hr_appointment_version.is_some(),
    ) {
        (true, true, true) => RD_WORKFORCE_FLOW_SOURCE_EVIDENCE_AUTH_HR,
        (true, true, false) => RD_WORKFORCE_FLOW_SOURCE_EVIDENCE_AUTH_NOHR,
        (true, false, true) => RD_WORKFORCE_FLOW_SOURCE_EVIDENCE_NOAUTH_HR,
        (true, false, false) => RD_WORKFORCE_FLOW_SOURCE_EVIDENCE_NOAUTH_NOHR,
        (false, true, true) => RD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_AUTH_HR,
        (false, true, false) => RD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_AUTH_NOHR,
        (false, false, true) => RD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_NOAUTH_HR,
        (false, false, false) => RD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_NOAUTH_NOHR,
    }
}

async fn source_visible(
    connection: &mut PgConnection,
    actor: &WorkforceFlowActor,
    id: &str,
) -> TxResult<bool> {
    let current = current_binds(actor);
    let mut binds: Vec<Bind> = vec![
        Bind::Text(Some(id.to_owned())),
        Bind::Text(Some(actor.company_id.clone())),
        Bind::Text(actor.branch_id.clone()),
        Bind::Text(actor.branch_id.clone()),
        Bind::Text(actor.department_id.clone()),
        Bind::Text(actor.department_id.clone()),
    ];
    binds.extend(current.iter().map(|bind| match bind {
        Bind::Text(value) => Bind::Text(value.clone()),
        Bind::Int(value) => Bind::Int(*value),
    }));
    // Leave policy: created_by, decided_by, participant x2
    // (user, assignment), then the evidence scope binds when the
    // actor carries the evidence permission.
    let user = Bind::Text(Some(actor.user_id.clone()));
    let assignment = Bind::Text(Some(actor.assignment_id.clone()));
    binds.extend([
        user.clone(),
        user.clone(),
        user.clone(),
        assignment.clone(),
        user,
        assignment,
    ]);
    if actor.has_leave_evidence_read {
        binds.extend(current);
    }
    let statement = format!("SELECT {}", source_sql(source_kind(actor)));
    let mut query = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(statement.as_str()));
    for bind in &binds {
        query = match bind {
            Bind::Text(value) => query.bind(value.clone()),
            Bind::Int(value) => query.bind(*value),
        };
    }
    Ok(query.fetch_one(&mut *connection).await?)
}

pub(crate) async fn purchased_decisions(
    connection: &mut PgConnection,
    company: &str,
    capability: &str,
    now: i64,
) -> TxResult<(
    bool,
    bool,
    erpx_commercial_server::public::purchases::PackageDecision,
)> {
    let grants = sqlx::query(
        "SELECT company_id,package_id,package_version::bigint AS package_version,state,starts_at,ends_at,version::bigint AS version,reason,evidence \
         FROM company_package_grants WHERE company_id=$1 ORDER BY package_id",
    )
    .bind(company)
    .fetch_all(&mut *connection)
    .await?
    .iter()
    .map(|row| {
        Ok(CompanyPackageGrant {
            company_id: row.try_get("company_id")?,
            package_id: row.try_get("package_id")?,
            package_version: row.try_get("package_version")?,
            state: row.try_get("state")?,
            starts_at: row.try_get("starts_at")?,
            ends_at: row.try_get("ends_at")?,
            version: row.try_get("version")?,
            reason: row.try_get("reason")?,
            evidence: row.try_get("evidence")?,
        })
    })
    .collect::<Result<Vec<_>, sqlx::Error>>()?;
    let history = sqlx::query(
        "SELECT company_id,package_id,package_version::bigint AS package_version,source_grant_version::bigint AS source_grant_version,source_event_id,retained_at \
         FROM company_package_history_rights WHERE company_id=$1 ORDER BY package_id,package_version",
    )
    .bind(company)
    .fetch_all(&mut *connection)
    .await?
    .iter()
    .map(|row| {
        Ok(CompanyPackageHistoryRight {
            company_id: row.try_get("company_id")?,
            package_id: row.try_get("package_id")?,
            package_version: row.try_get("package_version")?,
            source_grant_version: row.try_get("source_grant_version")?,
            source_event_id: row.try_get("source_event_id")?,
            retained_at: row.try_get("retained_at")?,
        })
    })
    .collect::<Result<Vec<_>, sqlx::Error>>()?;
    let catalogue = catalogue()?;
    let decision = |purpose: CapabilityPurpose| {
        catalogue.purchased_capability(&grants, company, capability, purpose, now, &history)
    };
    Ok((
        decision(CapabilityPurpose::NewWork).allowed,
        decision(CapabilityPurpose::SettleExisting).allowed,
        decision(CapabilityPurpose::History),
    ))
}

/// Retained `requireWorkforceFlowHistory` + decoration read half for
/// one leave record.
pub async fn require_leave_flow_read(
    connection: &mut PgConnection,
    actor: &WorkforceFlowActor,
    id: &str,
    now: TimestampMillis,
) -> TxResult<Option<WorkforcePurchasedAccess>> {
    leave_flow_read(connection, actor, id, now, people_enforcement_mode()?).await
}

async fn leave_flow_read(
    connection: &mut PgConnection,
    actor: &WorkforceFlowActor,
    id: &str,
    now: TimestampMillis,
    mode: PackageEnforcementMode,
) -> TxResult<Option<WorkforcePurchasedAccess>> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    if !source_visible(connection, actor, id).await? {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "WORKFORCE_SOURCE_NOT_FOUND",
            "The original Leave source is unavailable in the current role.",
        )
        .into());
    }
    if mode == PackageEnforcementMode::Shadow {
        return Ok(Some(WorkforcePurchasedAccess {
            new_work: true,
            settle_existing: true,
            history: true,
        }));
    }
    let (new_work, settle_existing, history_decision) =
        purchased_decisions(connection, &actor.company_id, "people.workforce", now.get()).await?;
    if !history_decision.allowed {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            history_decision.code.as_code(),
            "This package does not permit the requested work.",
        )
        .into());
    }
    Ok(Some(WorkforcePurchasedAccess {
        new_work,
        settle_existing,
        history: true,
    }))
}

/// Retained `payrollPurchasedAccess` read half: people enforcement
/// mode, the current-assignment share read, then the
/// `people.payroll` catalogue facts. Unlike the leave guard the
/// history denial is **returned** as a fact (the workflow
/// decoration throws `PACKAGE_REQUIRED` over it, exactly like the
/// retained `payrollDocumentFlow`); only a stale assignment throws
/// here (`PAYROLL_ACCESS_CHANGED`).
pub async fn require_payroll_flow_access(
    connection: &mut PgConnection,
    actor: &WorkforceFlowActor,
    now: TimestampMillis,
) -> TxResult<Option<WorkforcePurchasedAccess>> {
    payroll_flow_access(connection, actor, now, people_enforcement_mode()?).await
}

async fn payroll_flow_access(
    connection: &mut PgConnection,
    actor: &WorkforceFlowActor,
    now: TimestampMillis,
    mode: PackageEnforcementMode,
) -> TxResult<Option<WorkforcePurchasedAccess>> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    let statement = lock_statement(PP_LOCK_PAYROLL_AUTHORITY_ASSIGNMENT_SHARE)
        .expect("payroll authority assignment statement must be registered");
    let assignment: Option<String> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(numbered(statement.sql).as_str()))
            .bind(&actor.assignment_id)
            .bind(&actor.user_id)
            .bind(&actor.role)
            .bind(&actor.company_id)
            .bind(now.get())
            .bind(now.get())
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .fetch_optional(&mut *connection)
            .await?;
    if assignment.is_none() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PAYROLL_ACCESS_CHANGED",
            "Choose a current payroll assignment.",
        )
        .into());
    }
    if mode == PackageEnforcementMode::Shadow {
        return Ok(Some(WorkforcePurchasedAccess {
            new_work: true,
            settle_existing: true,
            history: true,
        }));
    }
    let (new_work, settle_existing, history_decision) =
        purchased_decisions(connection, &actor.company_id, "people.payroll", now.get()).await?;
    Ok(Some(WorkforcePurchasedAccess {
        new_work,
        settle_existing,
        history: history_decision.allowed,
    }))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    const NOW: i64 = 1_700_000_000_000;

    fn actor() -> WorkforceFlowActor {
        WorkforceFlowActor {
            user_id: "owner-user".into(),
            assignment_id: "a-owner".into(),
            role: "counter".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            has_leave_evidence_read: false,
            has_authority_context: false,
            session_id: None,
            authority_revision: None,
            assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1');\
             INSERT INTO employees(id,company_id,branch_id,display_name,created_at) VALUES \
             ('emp-1','company','branch-1','Employee One',1);\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','counter','Counter',true,1,'active'),\
             ('*','hr-role','HR',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','counter',1,'[\"leave.evidence.read\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
             ('*','hr-role',1,'[\"leave.evidence.read\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-owner','owner-user','company','Owner User','TH','active',1,'system',0,0),\
             ('p-hr','hr-user','company','HR User','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-owner','p-owner','company','employee','salaried','active','2000-01-01','Staff','THB',1,'system',0,0),\
             ('e-hr','p-hr','company','employee','salaried','active','2000-01-01','Staff','THB',1,'system',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-owner','owner-user','counter','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-hr','hr-user','hr-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO leave_requests(id,number,employee_id,person_id,engagement_id,company_id,branch_id,start_date,days,state,created_by,created_at,updated_at) VALUES \
             ('leave-1','L1','emp-1','p-owner','e-owner','company','branch-1','2026-02-01',2,'pending_approval','owner-user',1,1);\
",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn leave_flow_guard_modes_and_visibility() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let now = TimestampMillis::new(NOW);

            // Disabled admits without any source read.
            let access = leave_flow_read(
                &mut transaction,
                &actor(),
                "leave-missing",
                now,
                PackageEnforcementMode::Disabled,
            )
            .await
            .unwrap();
            assert_eq!(access, None);

            // Shadow: source visibility decides existence.
            let access = leave_flow_read(
                &mut transaction,
                &actor(),
                "leave-1",
                now,
                PackageEnforcementMode::Shadow,
            )
            .await
            .unwrap();
            assert_eq!(
                access,
                Some(WorkforcePurchasedAccess {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                })
            );
            let error = leave_flow_read(
                &mut transaction,
                &actor(),
                "leave-missing",
                now,
                PackageEnforcementMode::Shadow,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "WORKFORCE_SOURCE_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Branch mismatch makes the source invisible.
            let mut scoped = actor();
            scoped.branch_id = Some("branch-9".into());
            let error = leave_flow_read(
                &mut transaction,
                &scoped,
                "leave-1",
                now,
                PackageEnforcementMode::Shadow,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "WORKFORCE_SOURCE_NOT_FOUND")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Evidence arm: an HR actor who is neither creator nor
            // participant sees the source only with the evidence
            // permission bound.
            let mut hr = actor();
            hr.user_id = "hr-user".into();
            hr.assignment_id = "a-hr".into();
            hr.role = "hr-role".into();
            let error = leave_flow_read(
                &mut transaction,
                &hr,
                "leave-1",
                now,
                PackageEnforcementMode::Shadow,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "WORKFORCE_SOURCE_NOT_FOUND")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            hr.has_leave_evidence_read = true;
            let access = leave_flow_read(
                &mut transaction,
                &hr,
                "leave-1",
                now,
                PackageEnforcementMode::Shadow,
            )
            .await
            .unwrap();
            assert!(access.is_some());

            // Grants are seeded inside this transaction: the deferred
            // current-audit trigger only fires at commit, and this
            // unit rolls back.
            sqlx::raw_sql(
                "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES \
                 ('company','people-workforce',1,'active',0,NULL,1,'test','test',0),\
                 ('company','people',1,'active',0,NULL,1,'test','test',0);",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();

            // Enforced with seeded grants: history granted.
            let access = leave_flow_read(
                &mut transaction,
                &actor(),
                "leave-1",
                now,
                PackageEnforcementMode::Enforced,
            )
            .await
            .unwrap();
            let access = access.expect("enforced grant");
            assert!(access.history, "seeded people-workforce grant must grant history");
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn payroll_flow_access_modes() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let now = TimestampMillis::new(NOW);

            // Disabled admits with no fact and no assignment check.
            let mut stale = actor();
            stale.assignment_id = "a-missing".into();
            let access = payroll_flow_access(
                &mut transaction,
                &stale,
                now,
                PackageEnforcementMode::Disabled,
            )
            .await
            .unwrap();
            assert_eq!(access, None);

            // Shadow still revalidates the current assignment.
            let error = payroll_flow_access(
                &mut transaction,
                &stale,
                now,
                PackageEnforcementMode::Shadow,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PAYROLL_ACCESS_CHANGED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            let access = payroll_flow_access(
                &mut transaction,
                &actor(),
                now,
                PackageEnforcementMode::Shadow,
            )
            .await
            .unwrap();
            assert_eq!(
                access,
                Some(WorkforcePurchasedAccess {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                })
            );

            // Foreign company: the assignment read binds the actor
            // company, so the row does not match.
            let mut foreign = actor();
            foreign.company_id = "empty-co".into();
            let error = payroll_flow_access(
                &mut transaction,
                &foreign,
                now,
                PackageEnforcementMode::Enforced,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "PAYROLL_ACCESS_CHANGED")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Enforced without payroll grants: the fact is returned
            // with history denied (the workflow decoration throws).
            let access = payroll_flow_access(
                &mut transaction,
                &actor(),
                now,
                PackageEnforcementMode::Enforced,
            )
            .await
            .unwrap()
            .expect("enforced fact");
            assert!(!access.history, "no people.payroll grant must deny history");

            // Enforced with seeded grants (deferred audit trigger
            // never fires: this unit rolls back).
            sqlx::raw_sql(
                "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES \
                 ('company','people-payroll',1,'active',0,NULL,1,'test','test',0),\
                 ('company','people',1,'active',0,NULL,1,'test','test',0);",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let access = payroll_flow_access(
                &mut transaction,
                &actor(),
                now,
                PackageEnforcementMode::Enforced,
            )
            .await
            .unwrap()
            .expect("enforced grant");
            assert!(access.history, "seeded people-payroll grant must grant history");
            assert!(access.new_work);
            assert!(access.settle_existing);
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
