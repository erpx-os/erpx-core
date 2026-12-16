//! Owner-local legacy approval initialization prep: the retained
//! `initializeLegacyApproval` trigger detection and init-request
//! construction for expense/leave records, so the purchased-read
//! wrapper (and the retained `approvalView` lazy path) can invoke
//! exactly the oracle's semantics without people-payroll owning the
//! workflow write.
//!
//! Census (TypeScript oracle, `workflow/application/approvals.ts`
//! `initializeLegacyApproval`, called from `approvalView` unless
//! `actor.inspection`):
//! - Trigger (verbatim): record type is **not** one of
//!   `task | overtime | leave_cancellation | legal`, the latest
//!   instance state is exactly `blocked`, and the instance has
//!   **no steps**. Every other shape returns the instance unchanged.
//! - For expenses, the route is computed with creator/preparer
//!   exclusions (`readInitializeLegacyApprovalExpense`:
//!   `created_by, prepared_by`); a route `blockedReason` reports
//!   `approval_route_blocked` and returns the instance with that
//!   reason — no write.
//! - The record must currently be at the pending state
//!   (`in_review` for expense, `pending_approval` for leave);
//!   missing/wrong-state records return the instance unchanged.
//! - The write batch then guards instance version + record
//!   version/state, staff-guards requester and step approvers,
//!   inserts steps, stamps scope/state/version on instance and
//!   record, writes receipt + event + notification, and clears
//!   guards. A constraint/UNIQUE race (concurrent init) swallows to
//!   "return current instance"; other errors propagate. The caller
//!   then re-reads the current instance.
//!
//! This crate deliberately has no workflow dependency and never
//! writes approval rows: detection reads execute the registered
//! plans verbatim (`RD_EXPENSE_LEGACY_TWO_COLUMN`,
//! `RD_LEGACY_APPROVAL_EXPENSE_VERSION`,
//! `RD_LEGACY_APPROVAL_LEAVE_VERSION`), the latest-instance read
//! mirrors the Workflow `read_latest_instance` CURRENT form (the
//! same provenance as `expense_approval::SQL_CURRENT_INSTANCE`,
//! extended with `version` the init guards bind), and the write
//! itself sits behind [`LegacyApprovalInitPort`] — composition
//! binds the workflow owner init (the retained batch above) and
//! the fail-loud [`UnavailableLegacyApprovalInit`] default proves
//! an unbound composition can never silently skip initialization.
//! The coarser `ExpensePurchasedReadPorts::initialize_legacy_approval`
//! hook in `expense_purchased_read` is the outer wrapper seam
//! (per expense id, inside the purchased read); this module is the
//! detection/request layer that hook's composition implementation
//! drives against the workflow write port.
use crate::adapters::native_read_sql::{
    RD_EXPENSE_LEGACY_TWO_COLUMN, RD_LEGACY_APPROVAL_EXPENSE_VERSION,
    RD_LEGACY_APPROVAL_LEAVE_VERSION, read_statement,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

/// Caller-connection init future (the port-trait precedent shape).
pub type LegacyApprovalInitFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// Retained trigger predicate, verbatim: non-excluded record type,
/// `blocked` instance state, and no steps. Excluded kinds are
/// `task`, `overtime`, `leave_cancellation` and `legal` (their
/// approval lifecycles never lazy-initialize here); every other
/// kind (in practice `expense` and `leave`) is eligible.
pub fn legacy_approval_init_trigger(
    record_type: &str,
    instance_state: &str,
    has_steps: bool,
) -> bool {
    !matches!(
        record_type,
        "task" | "overtime" | "leave_cancellation" | "legal"
    ) && instance_state == "blocked"
        && !has_steps
}

/// Pending record state the init writes toward / requires:
/// `pending_approval` for leave, `in_review` for everything else
/// (retained `pendingState` selection).
pub fn legacy_approval_pending_state(record_type: &str) -> &'static str {
    if record_type == "leave" {
        "pending_approval"
    } else {
        "in_review"
    }
}

/// Latest approval instance projected to the facts detection and
/// the init request consume. `has_steps` is `stepsFor(instance)`
/// non-emptiness reduced to the boolean the trigger binds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyApprovalInstanceFacts {
    pub id: String,
    pub record_type: String,
    pub record_id: String,
    pub company_id: String,
    pub requester_user_id: String,
    pub state: String,
    pub version: i64,
    pub has_steps: bool,
}

/// Init-request builder inputs already read owner-side: the
/// instance facts, the pending-state record version (`None` when
/// the record is missing or not at the pending state — the oracle
/// then returns the instance unchanged), and for expenses the
/// creator/preparer route exclusions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyApprovalInitRequest {
    pub instance_id: String,
    pub record_type: String,
    pub record_id: String,
    pub company_id: String,
    pub requester_user_id: String,
    pub instance_version: i64,
    pub pending_state: &'static str,
    pub record_version: i64,
    pub expense_created_by: Option<String>,
    pub expense_prepared_by: Option<String>,
}

/// Pure request construction: `Some` exactly when the retained
/// trigger holds *and* the record read proved the pending state
/// (record version present). Route computation is deliberately not
/// part of detection — it is the workflow port's first step, and
/// its blocked verdict returns through the port outcome.
pub fn build_legacy_approval_init_request(
    instance: &LegacyApprovalInstanceFacts,
    record_version: Option<i64>,
    expense_created_by: Option<String>,
    expense_prepared_by: Option<String>,
) -> Option<LegacyApprovalInitRequest> {
    if !legacy_approval_init_trigger(&instance.record_type, &instance.state, instance.has_steps) {
        return None;
    }
    let record_version = record_version?;
    Some(LegacyApprovalInitRequest {
        instance_id: instance.id.clone(),
        record_type: instance.record_type.clone(),
        record_id: instance.record_id.clone(),
        company_id: instance.company_id.clone(),
        requester_user_id: instance.requester_user_id.clone(),
        instance_version: instance.version,
        pending_state: legacy_approval_pending_state(&instance.record_type),
        record_version,
        expense_created_by,
        expense_prepared_by,
    })
}

/// Detection result before any write: the instance does not exist,
/// the trigger does not hold, the record is not at the pending
/// state (oracle returns the instance unchanged in both no-op
/// shapes), or a complete init request is ready for the port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegacyApprovalInitCandidate {
    NoInstance,
    NotTriggered {
        instance: LegacyApprovalInstanceFacts,
    },
    RecordNotPending {
        instance: LegacyApprovalInstanceFacts,
    },
    Ready {
        request: LegacyApprovalInitRequest,
    },
}

/// Port outcome mirroring the retained write batch's three exits:
/// written (caller re-reads the current instance), constraint race
/// (already initialized concurrently — oracle swallows and
/// re-reads), or route blocked (no write, reason surfaced).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegacyApprovalInitOutcome {
    Initialized,
    AlreadyInitialized,
    RouteBlocked { blocked_reason: String },
}

/// The workflow init write, composition-bound. Implementations run
/// the retained batch (guards, step inserts, scope/state/version
/// stamps, receipt/event/notification) on the caller's connection
/// and map its exits to [`LegacyApprovalInitOutcome`]; this crate
/// never writes approval rows itself.
pub trait LegacyApprovalInitPort: Sync {
    fn initialize_legacy_approval<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a LegacyApprovalInitRequest,
    ) -> LegacyApprovalInitFuture<'a, LegacyApprovalInitOutcome>;
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGACY_APPROVAL_INIT_UNAVAILABLE",
        "The legacy approval initialization composition is unavailable.",
    )
}

/// Fail-loud default port: an unbound composition can never
/// silently skip a required initialization.
pub struct UnavailableLegacyApprovalInit;

impl LegacyApprovalInitPort for UnavailableLegacyApprovalInit {
    fn initialize_legacy_approval<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a LegacyApprovalInitRequest,
    ) -> LegacyApprovalInitFuture<'a, LegacyApprovalInitOutcome> {
        Box::pin(async move { Err(unavailable().into()) })
    }
}

/// Full preparation result after the port has run (or the detection
/// short-circuited): exactly the retained `approvalView` lazy-init
/// exits, with the built request attached where the write path was
/// reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegacyApprovalInitPreparation {
    NoInstance,
    NotTriggered {
        instance: LegacyApprovalInstanceFacts,
    },
    RecordNotPending {
        instance: LegacyApprovalInstanceFacts,
    },
    RouteBlocked {
        request: LegacyApprovalInitRequest,
        blocked_reason: String,
    },
    Initialized {
        request: LegacyApprovalInitRequest,
    },
    AlreadyInitialized {
        request: LegacyApprovalInitRequest,
    },
}

/// Retained `?` -> `$n` bind renumbering for the registered native
/// read plans, mirroring `expense_work::numbered`.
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

fn plan_sql(kind: &str) -> String {
    let statement = read_statement(kind).expect("legacy approval plan must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} plan bind count drift"
    );
    numbered(statement.sql)
}

/// Workflow `read_latest_instance` CURRENT form (provenance:
/// `modules/workflow/server/src/adapters/staff_approval.rs`, the
/// same extended form as `expense_approval::SQL_CURRENT_INSTANCE`),
/// plus the `version` column the retained init guards bind.
/// Binds: record_id, company, record_type.
const SQL_LATEST_INSTANCE: &str = "SELECT id,record_type,record_id,company_id,requester_user_id,state,version FROM approval_instances WHERE record_type=$3 AND record_id=$1 AND company_id=$2 ORDER BY insertion_order DESC LIMIT 1";

async fn read_latest_instance_facts(
    connection: &mut PgConnection,
    company_id: &str,
    record_type: &str,
    record_id: &str,
) -> Result<Option<LegacyApprovalInstanceFacts>, Error> {
    let row = sqlx::query(sqlx::AssertSqlSafe(SQL_LATEST_INSTANCE))
        .bind(record_id)
        .bind(company_id)
        .bind(record_type)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let instance_id: String = row.try_get("id")?;
    let has_steps = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM approval_steps WHERE instance_id = $1)",
    )
    .bind(&instance_id)
    .fetch_one(&mut *connection)
    .await?;
    Ok(Some(LegacyApprovalInstanceFacts {
        id: instance_id,
        record_type: row.try_get("record_type")?,
        record_id: row.try_get("record_id")?,
        company_id: row.try_get("company_id")?,
        requester_user_id: row.try_get("requester_user_id")?,
        state: row.try_get("state")?,
        version: row.try_get("version")?,
        has_steps,
    }))
}

async fn read_record_version(
    connection: &mut PgConnection,
    record_type: &str,
    record_id: &str,
    company_id: &str,
) -> Result<Option<i64>, Error> {
    // Retained selection (`legacyApprovalRecord`): leave reads the
    // leave version plan; every other kind reads the expense plan.
    let kind = if record_type == "leave" {
        RD_LEGACY_APPROVAL_LEAVE_VERSION
    } else {
        RD_LEGACY_APPROVAL_EXPENSE_VERSION
    };
    let pending_state = legacy_approval_pending_state(record_type);
    let row = sqlx::query(sqlx::AssertSqlSafe(plan_sql(kind)))
        .bind(record_id)
        .bind(company_id)
        .bind(pending_state)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(Some(row.try_get::<i64, _>("version")?)),
        None => Ok(None),
    }
}

async fn read_expense_route_exclusions(
    connection: &mut PgConnection,
    record_id: &str,
    company_id: &str,
) -> Result<(Option<String>, Option<String>), Error> {
    let row = sqlx::query(sqlx::AssertSqlSafe(plan_sql(RD_EXPENSE_LEGACY_TWO_COLUMN)))
        .bind(record_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok((
            row.try_get::<Option<String>, _>("created_by")?,
            row.try_get::<Option<String>, _>("prepared_by")?,
        )),
        None => Ok((None, None)),
    }
}

/// Detection read in retained order: latest instance -> trigger
/// predicate -> (expense route exclusions) -> pending-state record
/// version -> request. No route computation and no writes happen
/// here; both stay with the port/composition behind
/// [`prepare_legacy_approval_init`].
pub async fn read_legacy_approval_init_candidate(
    connection: &mut PgConnection,
    company_id: &str,
    record_type: &str,
    record_id: &str,
) -> Result<LegacyApprovalInitCandidate, Error> {
    let Some(instance) =
        read_latest_instance_facts(connection, company_id, record_type, record_id).await?
    else {
        return Ok(LegacyApprovalInitCandidate::NoInstance);
    };
    if !legacy_approval_init_trigger(&instance.record_type, &instance.state, instance.has_steps) {
        return Ok(LegacyApprovalInitCandidate::NotTriggered { instance });
    }
    let (expense_created_by, expense_prepared_by) = if instance.record_type == "expense" {
        read_expense_route_exclusions(connection, record_id, company_id).await?
    } else {
        (None, None)
    };
    let record_version =
        read_record_version(connection, record_type, record_id, company_id).await?;
    match build_legacy_approval_init_request(
        &instance,
        record_version,
        expense_created_by,
        expense_prepared_by,
    ) {
        Some(request) => Ok(LegacyApprovalInitCandidate::Ready { request }),
        None => Ok(LegacyApprovalInitCandidate::RecordNotPending { instance }),
    }
}

/// Detection + port invocation in one call, mirroring the retained
/// `approvalView` lazy-init position: run detection, and only on a
/// ready request invoke the composition-bound workflow write.
/// No-instance / not-triggered / record-not-pending return without
/// touching the port, exactly as the oracle returns the instance
/// unchanged at those exits.
pub async fn prepare_legacy_approval_init<P: LegacyApprovalInitPort>(
    connection: &mut PgConnection,
    port: &P,
    company_id: &str,
    record_type: &str,
    record_id: &str,
) -> Result<LegacyApprovalInitPreparation, Error> {
    let candidate =
        read_legacy_approval_init_candidate(connection, company_id, record_type, record_id).await?;
    match candidate {
        LegacyApprovalInitCandidate::NoInstance => Ok(LegacyApprovalInitPreparation::NoInstance),
        LegacyApprovalInitCandidate::NotTriggered { instance } => {
            Ok(LegacyApprovalInitPreparation::NotTriggered { instance })
        }
        LegacyApprovalInitCandidate::RecordNotPending { instance } => {
            Ok(LegacyApprovalInitPreparation::RecordNotPending { instance })
        }
        LegacyApprovalInitCandidate::Ready { request } => {
            match port
                .initialize_legacy_approval(connection, &request)
                .await?
            {
                LegacyApprovalInitOutcome::Initialized => {
                    Ok(LegacyApprovalInitPreparation::Initialized { request })
                }
                LegacyApprovalInitOutcome::AlreadyInitialized => {
                    Ok(LegacyApprovalInitPreparation::AlreadyInitialized { request })
                }
                LegacyApprovalInitOutcome::RouteBlocked { blocked_reason } => {
                    Ok(LegacyApprovalInitPreparation::RouteBlocked {
                        request,
                        blocked_reason,
                    })
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn instance(record_type: &str, state: &str, has_steps: bool) -> LegacyApprovalInstanceFacts {
        LegacyApprovalInstanceFacts {
            id: "inst-1".into(),
            record_type: record_type.into(),
            record_id: "rec-1".into(),
            company_id: "company".into(),
            requester_user_id: "requester-1".into(),
            state: state.into(),
            version: 3,
            has_steps,
        }
    }

    #[test]
    fn trigger_matrix_matches_retained_exclusions() {
        // Eligible kinds: blocked + step-less only.
        assert!(legacy_approval_init_trigger("expense", "blocked", false));
        assert!(legacy_approval_init_trigger("leave", "blocked", false));
        assert!(!legacy_approval_init_trigger("expense", "blocked", true));
        assert!(!legacy_approval_init_trigger("expense", "pending", false));
        assert!(!legacy_approval_init_trigger("leave", "approved", false));
        // Excluded kinds never trigger, even blocked + step-less.
        for excluded in ["task", "overtime", "leave_cancellation", "legal"] {
            assert!(
                !legacy_approval_init_trigger(excluded, "blocked", false),
                "{excluded}"
            );
        }
        // The retained check is an exclusion list, not an allowlist:
        // any other kind proceeds (ApprovalKind has no others today).
        assert!(legacy_approval_init_trigger("custom", "blocked", false));
    }

    #[test]
    fn pending_state_selection_matches_retained() {
        assert_eq!(legacy_approval_pending_state("leave"), "pending_approval");
        assert_eq!(legacy_approval_pending_state("expense"), "in_review");
        assert_eq!(legacy_approval_pending_state("custom"), "in_review");
    }

    #[test]
    fn request_builder_requires_trigger_and_pending_record() {
        let blocked = instance("expense", "blocked", false);
        let request = build_legacy_approval_init_request(
            &blocked,
            Some(7),
            Some("creator-x".into()),
            Some("preparer-x".into()),
        )
        .expect("ready request");
        assert_eq!(request.instance_id, "inst-1");
        assert_eq!(request.record_type, "expense");
        assert_eq!(request.record_id, "rec-1");
        assert_eq!(request.company_id, "company");
        assert_eq!(request.requester_user_id, "requester-1");
        assert_eq!(request.instance_version, 3);
        assert_eq!(request.pending_state, "in_review");
        assert_eq!(request.record_version, 7);
        assert_eq!(request.expense_created_by.as_deref(), Some("creator-x"));
        assert_eq!(request.expense_prepared_by.as_deref(), Some("preparer-x"));
        // Record missing / not pending: no request (oracle no-op).
        assert!(build_legacy_approval_init_request(&blocked, None, None, None).is_none());
        // Not triggered shapes never build, even with a version.
        assert!(
            build_legacy_approval_init_request(
                &instance("expense", "blocked", true),
                Some(7),
                None,
                None,
            )
            .is_none()
        );
        assert!(
            build_legacy_approval_init_request(
                &instance("overtime", "blocked", false),
                Some(7),
                None,
                None,
            )
            .is_none()
        );
        // Leave pending state flows through.
        let leave = build_legacy_approval_init_request(
            &instance("leave", "blocked", false),
            Some(4),
            None,
            None,
        )
        .expect("leave request");
        assert_eq!(leave.pending_state, "pending_approval");
        assert_eq!(leave.record_version, 4);
    }

    /// Stub port records the request it was handed and returns a
    /// preset outcome, pinning prepare's port invocation contract.
    struct StubPort {
        outcome: LegacyApprovalInitOutcome,
        seen: Mutex<Option<LegacyApprovalInitRequest>>,
    }

    impl LegacyApprovalInitPort for StubPort {
        fn initialize_legacy_approval<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            request: &'a LegacyApprovalInitRequest,
        ) -> LegacyApprovalInitFuture<'a, LegacyApprovalInitOutcome> {
            Box::pin(async move {
                *self.seen.lock().unwrap() = Some(request.clone());
                Ok(match &self.outcome {
                    LegacyApprovalInitOutcome::RouteBlocked { blocked_reason } => {
                        LegacyApprovalInitOutcome::RouteBlocked {
                            blocked_reason: blocked_reason.clone(),
                        }
                    }
                    other => other.clone(),
                })
            })
        }
    }

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        use erpx_platform_runtime_server::public::postgres::{
            MigrationTrack, load_migrations, migrate_database,
        };
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO employees(id,company_id,branch_id,display_name,created_at) VALUES \
             ('emp-1','company','branch-1','Employee One',1);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-1','requester-1','company','Requester One','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-1','p-1','company',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,NULL,'Finance','THB',1,'system',0,0);\
             INSERT INTO finance_expenses(id,company_id,created_by,prepared_by,status,version,created_at,updated_at,claimant_user_id,business_purpose,workflow_version,workflow_stage,accounting_json) VALUES \
             ('expense-legacy','company','creator-x','preparer-x','in_review',7,1,1,'creator-x','Team reference books',1,'department_approval','{}'),\
             ('expense-ready','company','creator-x','preparer-x','in_review',9,1,1,'creator-x','Team reference books',1,'department_approval','{}'),\
             ('expense-with-steps','company','creator-x',NULL,'in_review',2,1,1,'creator-x','Team reference books',1,'department_approval','{}'),\
             ('expense-pending-inst','company','creator-x',NULL,'in_review',2,1,1,'creator-x','Team reference books',1,'department_approval','{}');\
             INSERT INTO leave_requests(id,number,employee_id,person_id,engagement_id,company_id,branch_id,start_date,days,state,created_by,created_at,updated_at,version) VALUES \
             ('leave-legacy','L1','emp-1','p-1','e-1','company','branch-1','2026-02-01',2,'pending_approval','requester-1',1,1,4),\
             ('leave-draft','L2','emp-1','p-1','e-1','company','branch-1','2026-02-01',2,'draft','requester-1',1,1,2);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
             ('inst-exp-legacy','company','expense','expense-legacy','request',1,'requester-1',NULL,'blocked',0,'No route',3,1,1),\
             ('inst-exp-steps','company','expense','expense-with-steps','request',1,'requester-1',NULL,'blocked',0,'No route',3,1,1),\
             ('inst-exp-pending','company','expense','expense-pending-inst','request',1,'requester-1',NULL,'pending',0,NULL,1,1,1),\
             ('inst-leave-legacy','company','leave','leave-legacy','request',1,'requester-1',NULL,'blocked',0,'No route',2,1,1),\
             ('inst-leave-draft','company','leave','leave-draft','request',1,'requester-1',NULL,'blocked',0,'No route',2,1,1),\
             ('inst-ot','company','overtime','ot-1','request',1,'requester-1',NULL,'blocked',0,'No route',1,1,1),\
             ('inst-ready','company','expense','expense-ready','request',1,'requester-1',NULL,'blocked',0,NULL,5,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state) VALUES \
             ('step-1','inst-exp-steps',0,'someone-else','named','pending');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn legacy_detection_and_prepare_over_postgres() {
        use sqlx::Connection as _;
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        super::fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Expense legacy: blocked + step-less + in_review record
            // with creator/preparer exclusions read owner-side.
            let candidate = read_legacy_approval_init_candidate(
                &mut transaction,
                "company",
                "expense",
                "expense-legacy",
            )
            .await
            .unwrap();
            match candidate {
                LegacyApprovalInitCandidate::Ready { request } => {
                    assert_eq!(request.instance_id, "inst-exp-legacy");
                    assert_eq!(request.record_type, "expense");
                    assert_eq!(request.record_id, "expense-legacy");
                    assert_eq!(request.company_id, "company");
                    assert_eq!(request.requester_user_id, "requester-1");
                    assert_eq!(request.instance_version, 3);
                    assert_eq!(request.pending_state, "in_review");
                    assert_eq!(request.record_version, 7);
                    assert_eq!(request.expense_created_by.as_deref(), Some("creator-x"));
                    assert_eq!(request.expense_prepared_by.as_deref(), Some("preparer-x"));
                }
                other => panic!("expected Ready, got {other:?}"),
            }

            // Steps present: not triggered (oracle returns instance).
            let candidate = read_legacy_approval_init_candidate(
                &mut transaction,
                "company",
                "expense",
                "expense-with-steps",
            )
            .await
            .unwrap();
            assert!(matches!(
                candidate,
                LegacyApprovalInitCandidate::NotTriggered { .. }
            ));
            // Not blocked: not triggered.
            let candidate = read_legacy_approval_init_candidate(
                &mut transaction,
                "company",
                "expense",
                "expense-pending-inst",
            )
            .await
            .unwrap();
            assert!(matches!(
                candidate,
                LegacyApprovalInitCandidate::NotTriggered { .. }
            ));

            // Leave legacy: pending_approval record, no exclusions.
            let candidate = read_legacy_approval_init_candidate(
                &mut transaction,
                "company",
                "leave",
                "leave-legacy",
            )
            .await
            .unwrap();
            match candidate {
                LegacyApprovalInitCandidate::Ready { request } => {
                    assert_eq!(request.pending_state, "pending_approval");
                    assert_eq!(request.record_version, 4);
                    assert_eq!(request.expense_created_by, None);
                    assert_eq!(request.expense_prepared_by, None);
                }
                other => panic!("expected Ready, got {other:?}"),
            }
            // Leave record not yet pending_approval: no-op shape.
            let candidate = read_legacy_approval_init_candidate(
                &mut transaction,
                "company",
                "leave",
                "leave-draft",
            )
            .await
            .unwrap();
            assert!(matches!(
                candidate,
                LegacyApprovalInitCandidate::RecordNotPending { .. }
            ));

            // Excluded kind (overtime) never triggers; foreign
            // company and unknown record have no instance.
            let candidate = read_legacy_approval_init_candidate(
                &mut transaction,
                "company",
                "overtime",
                "ot-1",
            )
            .await
            .unwrap();
            assert!(matches!(
                candidate,
                LegacyApprovalInitCandidate::NotTriggered { .. }
            ));
            let candidate = read_legacy_approval_init_candidate(
                &mut transaction,
                "other-company",
                "expense",
                "expense-legacy",
            )
            .await
            .unwrap();
            assert_eq!(candidate, LegacyApprovalInitCandidate::NoInstance);
            let candidate = read_legacy_approval_init_candidate(
                &mut transaction,
                "company",
                "expense",
                "expense-missing",
            )
            .await
            .unwrap();
            assert_eq!(candidate, LegacyApprovalInitCandidate::NoInstance);

            // Prepare: stub port receives the exact request and its
            // outcomes map through; not-triggered shapes never
            // invoke the port.
            let stub = StubPort {
                outcome: LegacyApprovalInitOutcome::Initialized,
                seen: Mutex::new(None),
            };
            let prepared = prepare_legacy_approval_init(
                &mut transaction,
                &stub,
                "company",
                "expense",
                "expense-ready",
            )
            .await
            .unwrap();
            match &prepared {
                LegacyApprovalInitPreparation::Initialized { request } => {
                    assert_eq!(request.record_version, 9);
                    assert_eq!(request.instance_version, 5);
                }
                other => panic!("expected Initialized, got {other:?}"),
            }
            assert_eq!(
                stub.seen
                    .lock()
                    .unwrap()
                    .as_ref()
                    .map(|r| r.record_id.as_str()),
                Some("expense-ready")
            );
            let prepared = prepare_legacy_approval_init(
                &mut transaction,
                &stub,
                "company",
                "expense",
                "expense-with-steps",
            )
            .await
            .unwrap();
            assert!(matches!(
                prepared,
                LegacyApprovalInitPreparation::NotTriggered { .. }
            ));

            // Route-blocked outcome propagates with its reason.
            let stub = StubPort {
                outcome: LegacyApprovalInitOutcome::RouteBlocked {
                    blocked_reason: "No eligible reviewer".into(),
                },
                seen: Mutex::new(None),
            };
            let prepared = prepare_legacy_approval_init(
                &mut transaction,
                &stub,
                "company",
                "expense",
                "expense-ready",
            )
            .await
            .unwrap();
            match prepared {
                LegacyApprovalInitPreparation::RouteBlocked { blocked_reason, .. } => {
                    assert_eq!(blocked_reason, "No eligible reviewer");
                }
                other => panic!("expected RouteBlocked, got {other:?}"),
            }

            // Fail-loud default: unbound port errors, never no-ops.
            let error = prepare_legacy_approval_init(
                &mut transaction,
                &UnavailableLegacyApprovalInit,
                "company",
                "expense",
                "expense-ready",
            )
            .await
            .unwrap_err();
            match error {
                Error::Business(error) => {
                    assert_eq!(error.code, "LEGACY_APPROVAL_INIT_UNAVAILABLE");
                    assert_eq!(error.kind, FailureKind::Unavailable);
                }
                Error::Persistence(_) => panic!("must stay business"),
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
