//! Pg engine for [`OvertimeCommandPort::eligibility`]: the retained
//! `setOvertimeEligibility` / `applyEligibility`
//! (`application/overtime.ts`) over the caller's connection —
//! replay first, the inner `requireCompanyAuthority(actor,
//! 'leave.policy.manage')` gate through
//! [`OvertimeCompanyAuthorityPort`], the engagement row lock, the
//! eligibility version read, stmt7/stmt8, the commit key-shape
//! gate, then the receipt/audit/outbox ledger.
//!
//! Owner-local divergences, documented for the lead: the purchased
//! **command** gate (`withWorkforcePurchasedCommand` over the
//! `configuration` target) is not bound — same decision as slices
//! B/C; the replay fingerprint binds the thin header actor
//! (`role: ""`, `authority`/`branch`/`department` null), so a
//! receipt written by the retained TS commit will not replay here
//! (and vice versa) until the header actor is extended. The
//! audit/outbox ids reuse slice B's scheme
//! (`people-overtime-audit-{key}` / `people-overtime-outbox-{key}`,
//! record/aggregate type `overtime`) with no new prefixes.
//!
//! Lane r15w10 wrote this engine module-locally (its four slice-B
//! helper copies above are identical bodies; dedupe is lead-owned).
//! Slice D (r16w118) wires it into the crate: `mod.rs` declares the
//! module, `create.rs` binds [`run_eligibility`] behind
//! `PgOvertimeCreate::eligibility` with a fail-closed default
//! authority, and [`PgOvertimeCompanyAuthority`] is the owner-local
//! Pg authority binding composition mounts (the operations
//! `SQL_STAFF_COMPANY_AUTHORITY` read on the caller's connection).

use super::domain::{OvertimeActor, invalid, unavailable};
use crate::domain::leave_gate::{LEAVE_POLICY_PERMISSION, authority_required};
use super::postgres::{SQL_OVERTIME_SET_TOP_LEVEL, SQL_OVERTIME_UPSERT_ELIGIBILITY};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

/// Retained idempotency-conflict wording (module-local copy of the
/// slice-B helper in `create.rs`; the lead may dedupe to `pub(crate)`
/// when wiring, since this lane must not edit `create.rs`).
fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

/// Retained commit key gate (`nativePpCommit`):
/// `/^[a-zA-Z0-9:_.-]{8,180}$/` (module-local copy, see above).
fn valid_commit_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

#[cfg(test)]
pub(crate) fn map_err(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Retained `applyEligibility` engagement miss (`fail(..., 404)`):
/// exact code `NOT_FOUND`, wording distinct from the
/// overtime-request 404 — do not reuse `overtime_not_found()`.
fn engagement_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Engagement not found.")
}

/// Retained stale-version gate (`fail()` default status 409).
fn stale_version() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STALE_VERSION",
        "Eligibility changed. Reload settings and review before saving.",
    )
}

/// Fail-loud unbound authority port code (503, decision 3): never
/// fabricates a grant. Message mirrors `unavailable()`.
fn authority_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_OVERTIME_AUTHORITY_UNAVAILABLE",
        "The native People Payroll overtime service is unavailable.",
    )
}

/// Company-authority gate on the caller's connection (retained
/// `requireCompanyAuthority(actor, 'leave.policy.manage')`): the
/// composition adapter binds assignment + company + permission +
/// now×2 and reports the retained `403 COMPANY_AUTHORITY_REQUIRED`
/// on a miss. The grant is never synthesized here.
pub trait OvertimeCompanyAuthorityPort: Send + Sync {
    fn require_leave_policy<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        assignment_id: &'a str,
        company_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Fail-loud unbound authority port: every eligibility call 503s
/// before any write, so an unwired composition can never fabricate
/// the inner grant.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoOvertimeCompanyAuthorityPort;

impl OvertimeCompanyAuthorityPort for NoOvertimeCompanyAuthorityPort {
    fn require_leave_policy<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _assignment_id: &'a str,
        _company_id: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(authority_unavailable().into()) })
    }
}

/// Retained company-authority read (`SQL_STAFF_COMPANY_AUTHORITY`,
/// identity-access control-read plan; the operations
/// `PgPeopleCorePorts::company_authority_at` statement) with `?`
/// renumbered `$1..$5`: binds assignment, company, permission,
/// now, now. The `$n` form is byte-identical modulo renumbering —
/// the statement carries no quoted `?`.
pub const SQL_OVERTIME_COMPANY_AUTHORITY: &str = "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,$3) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=$4 AND valid_until>$5 LIMIT 1";

/// Owner-local Pg authority binding: runs the retained read on the
/// caller's connection (the TS single-transaction shape), so the
/// gate observes exactly the eligibility transaction's snapshot.
/// A miss surfaces the retained `403 COMPANY_AUTHORITY_REQUIRED`;
/// a database error surfaces `503` like every other owner read.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgOvertimeCompanyAuthority;

impl OvertimeCompanyAuthorityPort for PgOvertimeCompanyAuthority {
    fn require_leave_policy<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        assignment_id: &'a str,
        company_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let granted: Option<i32> = sqlx::query_scalar(SQL_OVERTIME_COMPANY_AUTHORITY)
                .bind(assignment_id)
                .bind(company_id)
                .bind(LEAVE_POLICY_PERMISSION)
                .bind(now)
                .bind(now)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            if granted.is_none() {
                return Err(authority_required().into());
            }
            Ok(())
        })
    }
}

/// The parsed eligibility object (retained zod shape at
/// `application/overtime.ts:148`: `expectedVersion` defaults 0,
/// `topLevel` defaults false, `reason` trimmed).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct OvertimeEligibilityInput {
    pub(crate) engagement_id: String,
    pub(crate) expected_version: i64,
    pub(crate) eligible: bool,
    pub(crate) top_level: bool,
    pub(crate) reason: String,
}

/// Defensive re-mapping of the raw body (transport already bounded
/// it; B `preview_input` precedent): any mistype fails
/// `422 VALIDATION_FAILED` "Invalid overtime eligibility."
/// `engagementId` mirrors the landed transport cap (untrimmed,
/// non-empty, ≤200), not the zod min-1-only bound.
pub(crate) fn eligibility_input(body: &Value) -> Result<OvertimeEligibilityInput, BusinessError> {
    let bad = || invalid("VALIDATION_FAILED", "Invalid overtime eligibility.");
    let engagement_id = body
        .get("engagementId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .ok_or_else(bad)?
        .to_owned();
    let eligible = body
        .get("eligible")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let reason = body
        .get("reason")
        .and_then(Value::as_str)
        .map(|value| value.trim().to_owned())
        .filter(|value| (3..=500).contains(&value.len()))
        .ok_or_else(bad)?;
    let expected_version = match body.get("expectedVersion") {
        None => 0,
        Some(value) => value.as_i64().filter(|value| *value >= 0).ok_or_else(bad)?,
    };
    let top_level = match body.get("topLevel") {
        None => false,
        Some(value) => value.as_bool().ok_or_else(bad)?,
    };
    Ok(OvertimeEligibilityInput {
        engagement_id,
        expected_version,
        eligible,
        top_level,
        reason,
    })
}

/// The parsed input object in zod declaration order (the order the
/// retained fingerprint and ledger consume, never raw body order).
fn parsed_input_json(input: &OvertimeEligibilityInput) -> String {
    format!(
        "{{\"engagementId\":{},\"expectedVersion\":{},\"eligible\":{},\"topLevel\":{},\"reason\":{}}}",
        quoted(&input.engagement_id),
        input.expected_version,
        input.eligible,
        input.top_level,
        quoted(&input.reason),
    )
}

/// Retained workflow fingerprint payload (`commands.ts`): actor,
/// assignment, role, authority, company, branch, department,
/// operation, recordId, input — with the thin header actor's empty
/// role and null authority/branch/department (see module docs).
/// `recordId` is the engagement id.
fn fingerprint_payload(actor: &OvertimeActor, input: &OvertimeEligibilityInput) -> String {
    format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":\"\",\"authority\":null,\"company\":{},\"branch\":null,\"department\":null,\"operation\":\"overtime.eligibility\",\"recordId\":{},\"input\":{}}}",
        quoted(&actor.user_id),
        quoted(&actor.assignment_id),
        quoted(&actor.company_id),
        quoted(&input.engagement_id),
        parsed_input_json(input),
    )
}

fn request_hash(actor: &OvertimeActor, input: &OvertimeEligibilityInput) -> String {
    sha256_hex(&fingerprint_payload(actor, input))
}

fn result_json(id: &str, version: i64) -> String {
    format!("{{\"id\":{},\"version\":{}}}", quoted(id), version)
}

struct Ledger<'a> {
    actor: &'a OvertimeActor,
    key: &'a str,
    id: &'a str,
    hash: &'a str,
    result: &'a Value,
    version: i64,
    now: TimestampMillis,
}

async fn insert_eligibility_ledger(
    connection: &mut PgConnection,
    ledger: Ledger<'_>,
) -> Result<(), TxError> {
    let Ledger {
        actor,
        key,
        id,
        hash: request_hash,
        result,
        version,
        now,
    } = ledger;
    let authority = serde_json::json!({
        "role": "",
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": Value::Null,
        "departmentId": Value::Null,
        "userId": actor.user_id,
    });
    let authority_json = authority.to_string();
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
         result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind("overtime.eligibility")
    .bind(&actor.user_id)
    .bind(request_hash)
    .bind(id)
    .bind(result.to_string())
    .bind(now.get())
    .bind(&authority_json)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?
    .rows_affected();
    if changed != 1 {
        return Err(biz(conflict()));
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
         record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-overtime-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind("overtime.eligibility")
    .bind("overtime")
    .bind(id)
    .bind(version)
    .bind(now.get())
    .bind(&authority_json)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    let payload = serde_json::json!({
        "authority": authority,
        "id": id,
        "companyId": actor.company_id,
        "version": version,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-overtime-outbox-{key}"))
    .bind(key)
    .bind("overtime.eligibility")
    .bind("overtime")
    .bind(id)
    .bind(version)
    .bind(&payload)
    .bind(now.get())
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    Ok(())
}

/// The whole D engine on the caller's connection, in retained
/// `applyEligibility` order: replay → authority gate → engagement
/// lock → version read → stmt7 → stmt8 → commit key-shape gate →
/// ledger. Any failure rolls back the caller's whole unit (lock,
/// stmt7 bump, stmt8 upsert, ledger together). The caller computes
/// `input` (and captures `now`) before opening its unit, exactly as
/// slice B; the fingerprint hash is pure and computed first here,
/// before any SQL.
pub(crate) async fn run_eligibility(
    connection: &mut PgConnection,
    authority: &dyn OvertimeCompanyAuthorityPort,
    actor: &OvertimeActor,
    input: &OvertimeEligibilityInput,
    key: &str,
    now: TimestampMillis,
) -> Result<Value, TxError> {
    let hash = request_hash(actor, input);
    // Replay first (retained `applyEligibility` order): a stored
    // receipt with a matching fingerprint returns before the
    // authority gate, the lock, or any write — including when the
    // authority has been revoked since the original write.
    let prior = sqlx::query(
        "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND \
         operation=$2 AND actor_id=$3 AND record_id=$4 AND \
         authority_json::jsonb->>'companyId'=$5 AND \
         authority_json::jsonb->>'assignmentId'=$6 AND \
         authority_json::jsonb->>'userId'=$7",
    )
    .bind(key)
    .bind("overtime.eligibility")
    .bind(&actor.user_id)
    .bind(&input.engagement_id)
    .bind(&actor.company_id)
    .bind(&actor.assignment_id)
    .bind(&actor.user_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    if prior.is_none() {
        let recalled: Option<i32> =
            sqlx::query_scalar("SELECT 1 FROM command_receipts WHERE command_id=$1")
                .bind(key)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| biz(unavailable()))?;
        if recalled.is_some() {
            return Err(biz(conflict()));
        }
    }
    if let Some(row) = prior {
        let stored: String = row
            .try_get("request_hash")
            .map_err(|_| biz(unavailable()))?;
        if stored != hash {
            return Err(biz(conflict()));
        }
        let raw: Option<String> = row.try_get("result_json").map_err(|_| biz(unavailable()))?;
        let result = raw
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .ok_or_else(|| biz(unavailable()))?;
        return Ok(result);
    }
    // Inner company-authority gate (`leave.policy.manage`), on this
    // connection, before the engagement 404.
    authority
        .require_leave_policy(
            &mut *connection,
            &actor.assignment_id,
            &actor.company_id,
            now.get(),
        )
        .await?;
    // Engagement lock + existence (landed plan
    // `PP_LOCK_OVERTIME_ENGAGEMENT_ROW`, `?` renumbered `$1,$2`):
    // absent or foreign-company reads the same retained 404. The
    // lock serialises concurrent eligibility writes, which makes
    // the read-then-upsert version check below race-free.
    let locked: Option<String> = sqlx::query_scalar(
        "SELECT id FROM hr_engagements WHERE id=$1 AND company_id=$2 FOR UPDATE",
    )
    .bind(&input.engagement_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    if locked.is_none() {
        return Err(biz(engagement_not_found()));
    }
    // Eligibility version read (landed plan
    // `people_payroll_rd_overtime_eligibility_version`, binds
    // company, engagement): a first-ever write therefore requires
    // `expectedVersion` 0 (or absent). The column is INT4, hence
    // the `::bigint` cast for the i64 decode.
    let current: Option<i64> = sqlx::query_scalar(
        "SELECT version::bigint FROM overtime_eligibility WHERE company_id=$1 AND engagement_id=$2",
    )
    .bind(&actor.company_id)
    .bind(&input.engagement_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    if current.unwrap_or(0) != input.expected_version {
        return Err(biz(stale_version()));
    }
    let version = input.expected_version + 1;
    // stmt7: flips the engagement flag and bumps the engagement
    // version unconditionally (even when `topLevel` is unchanged,
    // and even on the first eligibility write); rows-affected
    // unchecked, exactly as retained staging.
    sqlx::query(SQL_OVERTIME_SET_TOP_LEVEL)
        .bind(input.top_level)
        .bind(&input.engagement_id)
        .bind(&actor.company_id)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    // stmt8: upsert the eligibility fact at the new version.
    sqlx::query(SQL_OVERTIME_UPSERT_ELIGIBILITY)
        .bind(&actor.company_id)
        .bind(&input.engagement_id)
        .bind(input.eligible)
        .bind(&input.reason)
        .bind(&actor.user_id)
        .bind(now.get())
        .bind(version)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    // Commit key-shape gate at the retained commit position:
    // after authority/lock/version/writes, before the ledger — the
    // executed writes roll back with the unit, observably identical
    // (bad key + stale version surfaces `STALE_VERSION`).
    if !valid_commit_key(key) {
        return Err(biz(invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        )));
    }
    let result: Value = serde_json::from_str(&result_json(&input.engagement_id, version))
        .map_err(|_| biz(unavailable()))?;
    insert_eligibility_ledger(
        &mut *connection,
        Ledger {
            actor,
            key,
            id: &input.engagement_id,
            hash: &hash,
            result: &result,
            version,
            now,
        },
    )
    .await?;
    Ok(result)
}

#[cfg(test)]
#[path = "../../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::domain::leave_gate::authority_required;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PgUnitOfWork, TransactionOptions, load_migrations,
        migrate_database,
    };
    use serde_json::json;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    const NOW: i64 = 1_700_000_000_000;

    fn actor() -> OvertimeActor {
        OvertimeActor {
            company_id: "company".into(),
            user_id: "hr-user".into(),
            assignment_id: "a-hr".into(),
            permissions: Vec::new(),
        }
    }

    /// Recording/scripted authority fake (leave-gate `AuthorityPort`
    /// precedent): the seeded `hr-role` grants only
    /// `workflow.hr_admin`, so owner DB tests must not use the real
    /// SQL authority read — that is lead-level composition coverage.
    struct FakeAuthority {
        grant: AtomicBool,
        calls: std::sync::Mutex<Vec<(String, String, i64)>>,
    }

    impl FakeAuthority {
        fn new(grant: bool) -> Self {
            Self {
                grant: AtomicBool::new(grant),
                calls: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn set(&self, grant: bool) {
            self.grant.store(grant, Ordering::SeqCst);
        }

        fn calls(&self) -> Vec<(String, String, i64)> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl OvertimeCompanyAuthorityPort for FakeAuthority {
        fn require_leave_policy<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            assignment_id: &'a str,
            company_id: &'a str,
            now: i64,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.calls.lock().unwrap().push((
                    assignment_id.to_owned(),
                    company_id.to_owned(),
                    now,
                ));
                if self.grant.load(Ordering::SeqCst) {
                    Ok(())
                } else {
                    Err(authority_required().into())
                }
            })
        }
    }

    async fn run(
        pool: &DatabasePool,
        authority: Arc<dyn OvertimeCompanyAuthorityPort>,
        actor: &OvertimeActor,
        body: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let input = eligibility_input(body)?;
        let unit = PgUnitOfWork::new(pool.clone());
        let actor = actor.clone();
        let key = key.to_owned();
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let authority = authority.clone();
            let actor = actor.clone();
            let input = input.clone();
            let key = key.clone();
            Box::pin(async move {
                run_eligibility(
                    &mut *connection,
                    authority.as_ref(),
                    &actor,
                    &input,
                    &key,
                    TimestampMillis::new(NOW),
                )
                .await
            })
        })
        .await
        .map_err(map_err)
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
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-a','department','dept-a','Department A','company','branch-1');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','plain-role','Plain',true,1,'active'),\
             ('*','hr-role','HR',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','plain-role',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0),\
             ('*','hr-role',1,'[\"workflow.hr_admin\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-head','head-user','company','Head User','TH','active',1,'fixture',0,0),\
             ('p-hr','hr-user','company','HR User','TH','active',1,'fixture',0,0),\
             ('p-req','requester-user','company','Requester User','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,level_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-head','p-head','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31',NULL,NULL,'Staff','THB',1,'fixture',0,0),\
             ('e-hr','p-hr','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-head',NULL,'Staff','THB',1,'fixture',0,0),\
             ('e-req','p-req','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-head',NULL,'Staff','THB',1,'fixture',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-head','head-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-hr','hr-user','hr-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-req','requester-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL);\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','head','dept-a','p-head',0),\
             ('company','hr','company','p-hr',0),\
             ('company','ceo','company','p-head',0) ON CONFLICT (company_id,kind,scope_id) DO UPDATE SET person_id=EXCLUDED.person_id,effective_at=EXCLUDED.effective_at;\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','head-user','local:head-user','p-head','active','local',1),\
             ('company','hr-user','local:hr-user','p-hr','active','local',1),\
             ('company','requester-user','local:requester-user','p-req','active','local',1);\
             INSERT INTO overtime_requests(id,company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,state,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,version,created_at,updated_at) VALUES \
             ('ot-draft','company','e-req','p-req','branch-1','dept-a','requester-user','advance','draft','UTC','2999-02-01T09:00','2999-02-01T11:00',32474854800000,32474862000000,30,90,'Release work',1,1,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    async fn count(pool: &DatabasePool, sql: String) -> i64 {
        // Test-only counts over fixed literal fragments and the
        // closed key/id constants above.
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql))
            .fetch_one(pool.raw())
            .await
            .unwrap()
    }

    #[test]
    fn eligibility_input_defaults_and_fingerprint_order() {
        // Absent `expectedVersion`/`topLevel` default 0/false; reason
        // trimmed; parsed order is schema order regardless of raw
        // body key order.
        let body = json!({"reason": " Not eligible ", "eligible": false, "engagementId": "e-req"});
        let input = eligibility_input(&body).unwrap();
        assert_eq!(input.expected_version, 0);
        assert!(!input.top_level);
        assert_eq!(input.reason, "Not eligible");
        assert_eq!(
            parsed_input_json(&input),
            "{\"engagementId\":\"e-req\",\"expectedVersion\":0,\"eligible\":false,\"topLevel\":false,\"reason\":\"Not eligible\"}"
        );
        let payload = fingerprint_payload(&actor(), &input);
        assert_eq!(
            payload,
            "{\"actor\":\"hr-user\",\"assignment\":\"a-hr\",\"role\":\"\",\"authority\":null,\"company\":\"company\",\"branch\":null,\"department\":null,\"operation\":\"overtime.eligibility\",\"recordId\":\"e-req\",\"input\":{\"engagementId\":\"e-req\",\"expectedVersion\":0,\"eligible\":false,\"topLevel\":false,\"reason\":\"Not eligible\"}}"
        );
        assert_eq!(request_hash(&actor(), &input), sha256_hex(&payload));
    }

    #[test]
    fn eligibility_input_rejects_mistypes() {
        let good = json!({"engagementId": "e-req", "eligible": true, "reason": "Valid reason"});
        let mut cases = Vec::new();
        let mut case = good.clone();
        case.as_object_mut().unwrap().remove("eligible");
        cases.push(case);
        let mut case = good.clone();
        case["eligible"] = json!(7);
        cases.push(case);
        let mut case = good.clone();
        case["expectedVersion"] = json!(0.5);
        cases.push(case);
        let mut case = good.clone();
        case["expectedVersion"] = json!(-1);
        cases.push(case);
        let mut case = good.clone();
        case["reason"] = json!("no");
        cases.push(case);
        let mut case = good.clone();
        case["reason"] = json!("x".repeat(501));
        cases.push(case);
        let mut case = good.clone();
        case["engagementId"] = json!("");
        cases.push(case);
        let mut case = good.clone();
        case["topLevel"] = json!("yes");
        cases.push(case);
        for case in cases {
            let error = eligibility_input(&case).unwrap_err();
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.message, "Invalid overtime eligibility.");
        }
        assert!(eligibility_input(&good).is_ok());
    }

    #[tokio::test]
    async fn eligibility_write_gates_and_replay() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let who = actor();
            let fake = Arc::new(FakeAuthority::new(true));
            let granted: Arc<dyn OvertimeCompanyAuthorityPort> = fake.clone();
            let first = json!({
                "engagementId": "e-req",
                "eligible": false,
                "topLevel": true,
                "reason": " Not eligible "
            });

            // Noop arm first: 503 decision-3 code before any write.
            let noop: Arc<dyn OvertimeCompanyAuthorityPort> =
                Arc::new(NoOvertimeCompanyAuthorityPort);
            let error = run(&pool, noop, &who, &first, "eligibility-key-noop")
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, "PEOPLE_PAYROLL_OVERTIME_AUTHORITY_UNAVAILABLE");
            let engagement = sqlx::query(
                "SELECT version,self_service_top_level FROM hr_engagements WHERE id='e-req'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(engagement.try_get::<i64, _>("version").unwrap(), 1);
            assert_eq!(
                count(&pool, "SELECT count(*) FROM overtime_eligibility WHERE engagement_id='e-req'".to_owned()).await,
                0
            );

            // First write: defaults fill expectedVersion 0; stmt7
            // bumps the engagement version on the first write too.
            let key = "eligibility-key-0001";
            let result = run(&pool, granted.clone(), &who, &first, key)
                .await
                .unwrap();
            assert_eq!(result, json!({"id": "e-req", "version": 1}));
            let row = sqlx::query(
                "SELECT eligible,reason,updated_by,version::bigint AS version FROM overtime_eligibility WHERE company_id='company' AND engagement_id='e-req'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert!(!row.try_get::<bool, _>("eligible").unwrap());
            assert_eq!(row.try_get::<String, _>("reason").unwrap(), "Not eligible");
            assert_eq!(row.try_get::<String, _>("updated_by").unwrap(), "hr-user");
            assert_eq!(row.try_get::<i64, _>("version").unwrap(), 1);
            let engagement = sqlx::query(
                "SELECT version,self_service_top_level FROM hr_engagements WHERE id='e-req'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(engagement.try_get::<i64, _>("version").unwrap(), 2);
            assert!(engagement.try_get::<bool, _>("self_service_top_level").unwrap());
            let receipt = sqlx::query(
                "SELECT operation,record_id,result_json FROM command_receipts WHERE command_id=$1",
            )
            .bind(key)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(receipt.try_get::<String, _>("operation").unwrap(), "overtime.eligibility");
            assert_eq!(receipt.try_get::<String, _>("record_id").unwrap(), "e-req");
            let stored_raw = receipt
                .try_get::<Option<String>, _>("result_json")
                .unwrap()
                .unwrap();
            let stored: Value = serde_json::from_str(&stored_raw).unwrap();
            assert_eq!(stored, result);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM audit_events WHERE command_id='{key}'")).await, 1);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM outbox_events WHERE command_id='{key}'")).await, 1);
            assert_eq!(
                fake.calls(),
                vec![("a-hr".to_string(), "company".to_string(), NOW)]
            );

            // Replay: identical result, no second bump, authority
            // not consulted again.
            let replay = run(&pool, granted.clone(), &who, &first, key)
                .await
                .unwrap();
            assert_eq!(replay, result);
            assert_eq!(fake.calls().len(), 1);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM command_receipts WHERE command_id='{key}'")).await, 1);

            // Same key, different input: retained conflict wording.
            let mut changed = first.clone();
            changed["eligible"] = json!(true);
            let error = run(&pool, granted.clone(), &who, &changed, key)
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
            assert_eq!(error.message, "This command key belongs to a different request.");

            let seeded_hash = request_hash(&who, &eligibility_input(&first).unwrap());
            let authority = "{\"role\":\"\",\"assignmentId\":\"a-hr\",\
                \"companyId\":\"company\",\"branchId\":null,\"departmentId\":null,\
                \"userId\":\"hr-user\"}";
            let foreign_authority = "{\"role\":\"\",\"assignmentId\":\"a-hr\",\
                \"companyId\":\"other-co\",\"branchId\":null,\"departmentId\":null,\
                \"userId\":\"hr-user\"}";
            let foreign_user_authority = "{\"role\":\"\",\"assignmentId\":\"a-hr\",\
                \"companyId\":\"company\",\"branchId\":null,\"departmentId\":null,\
                \"userId\":\"other-user\"}";
            for (foreign_key, operation, actor_id, authority_json) in [
                (
                    "eligibility-key-foreign-op",
                    "overtime.save",
                    "hr-user",
                    authority,
                ),
                (
                    "eligibility-key-foreign-user",
                    "overtime.eligibility",
                    "other-user",
                    foreign_user_authority,
                ),
                (
                    "eligibility-key-foreign-co",
                    "overtime.eligibility",
                    "hr-user",
                    foreign_authority,
                ),
            ] {
                sqlx::query(
                    "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,\
                     record_id,result_json,created_at,authority_json) \
                     VALUES($1,$2,$3,$4,'e-req','{\"id\":\"e-req\",\"version\":99}',$5,$6)",
                )
                .bind(foreign_key)
                .bind(operation)
                .bind(actor_id)
                .bind(&seeded_hash)
                .bind(NOW)
                .bind(authority_json)
                .execute(pool.raw())
                .await
                .unwrap();
                let error = run(&pool, granted.clone(), &who, &first, foreign_key)
                    .await
                    .unwrap_err();
                assert_eq!(error.kind, FailureKind::Conflict);
                assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
                assert_eq!(error.message, "This command key belongs to a different request.");
                assert_eq!(
                    count(
                        &pool,
                        format!("SELECT count(*) FROM command_receipts WHERE command_id='{foreign_key}'")
                    )
                    .await,
                    1
                );
            }
            assert_eq!(fake.calls().len(), 1);

            // Replay precedes the authority gate: revoked authority
            // still replays the prior result.
            fake.set(false);
            let replay = run(&pool, granted.clone(), &who, &first, key)
                .await
                .unwrap();
            assert_eq!(replay, result);
            fake.set(true);

            // Update: expectedVersion 1 → version 2; stmt7 bumps
            // the engagement version again (2 → 3).
            let update = json!({
                "engagementId": "e-req",
                "expectedVersion": 1,
                "eligible": true,
                "topLevel": false,
                "reason": " Now eligible "
            });
            let result = run(&pool, granted.clone(), &who, &update, "eligibility-key-0002")
                .await
                .unwrap();
            assert_eq!(result, json!({"id": "e-req", "version": 2}));
            let row = sqlx::query(
                "SELECT eligible,reason,version::bigint AS version FROM overtime_eligibility WHERE company_id='company' AND engagement_id='e-req'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert!(row.try_get::<bool, _>("eligible").unwrap());
            assert_eq!(row.try_get::<String, _>("reason").unwrap(), "Now eligible");
            assert_eq!(row.try_get::<i64, _>("version").unwrap(), 2);
            let engagement = sqlx::query(
                "SELECT version,self_service_top_level FROM hr_engagements WHERE id='e-req'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(engagement.try_get::<i64, _>("version").unwrap(), 3);
            assert!(!engagement.try_get::<bool, _>("self_service_top_level").unwrap());

            // Stale version: retained 409 wording, zero writes.
            let mut stale = update.clone();
            stale["expectedVersion"] = json!(0);
            let error = run(&pool, granted.clone(), &who, &stale, "eligibility-key-0003")
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "STALE_VERSION");
            assert_eq!(
                error.message,
                "Eligibility changed. Reload settings and review before saving."
            );
            assert_eq!(count(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='eligibility-key-0003'".to_owned()).await, 0);

            // Missing engagement and foreign company: same 404.
            let absent = json!({
                "engagementId": "e-absent",
                "eligible": true,
                "topLevel": false,
                "reason": "Valid reason"
            });
            let error = run(&pool, granted.clone(), &who, &absent, "eligibility-key-0004")
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.code, "NOT_FOUND");
            assert_eq!(error.message, "Engagement not found.");
            let foreign = OvertimeActor {
                company_id: "other-co".into(),
                ..actor()
            };
            let theirs = json!({
                "engagementId": "e-req",
                "expectedVersion": 2,
                "eligible": true,
                "topLevel": false,
                "reason": "Valid reason"
            });
            let error = run(&pool, granted.clone(), &foreign, &theirs, "eligibility-key-0005")
                .await
                .unwrap_err();
            assert_eq!(error.code, "NOT_FOUND");
            assert_eq!(error.message, "Engagement not found.");

            // Authority precedes the lock and the version read:
            // deny + missing engagement and deny + stale both 403.
            fake.set(false);
            let error = run(&pool, granted.clone(), &who, &absent, "eligibility-key-0006")
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "COMPANY_AUTHORITY_REQUIRED");
            assert_eq!(
                error.message,
                "A company-authorized HR administrator or owner is required."
            );
            let error = run(&pool, granted.clone(), &who, &stale, "eligibility-key-0007")
                .await
                .unwrap_err();
            assert_eq!(error.code, "COMPANY_AUTHORITY_REQUIRED");
            fake.set(true);
            assert_eq!(count(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='eligibility-key-0006'".to_owned()).await, 0);
            assert_eq!(count(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='eligibility-key-0007'".to_owned()).await, 0);

            // Key gate last: stale version wins over a bad-shape
            // key; the bad key alone fails 422 and stmt7 rolls
            // back (engagement version unchanged, no receipt).
            let error = run(&pool, granted.clone(), &who, &stale, "short")
                .await
                .unwrap_err();
            assert_eq!(error.code, "STALE_VERSION");
            let current = json!({
                "engagementId": "e-req",
                "expectedVersion": 2,
                "eligible": true,
                "topLevel": false,
                "reason": "Now eligible"
            });
            let error = run(&pool, granted.clone(), &who, &current, "short")
                .await
                .unwrap_err();
            assert_eq!(error.code, "COMMAND_KEY_REQUIRED");
            assert_eq!(error.message, "Use a valid Idempotency-Key for this action.");
            let engagement = sqlx::query("SELECT version FROM hr_engagements WHERE id='e-req'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(engagement.try_get::<i64, _>("version").unwrap(), 3);
            assert_eq!(count(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='short'".to_owned()).await, 0);
        })
        .await;
    }

    #[test]
    fn company_authority_sql_is_the_retained_read_renumbered() {
        // `SQL_STAFF_COMPANY_AUTHORITY` with `?` renumbered `$1..$5`:
        // holding scope only, single row, no quoted binds to drift.
        assert!(SQL_OVERTIME_COMPANY_AUTHORITY.contains("scope_kind='holding'"));
        assert!(SQL_OVERTIME_COMPANY_AUTHORITY.ends_with("LIMIT 1"));
        assert_eq!(SQL_OVERTIME_COMPANY_AUTHORITY.matches('?').count(), 0);
        for bind in ["$1", "$2", "$3", "$4", "$5"] {
            assert!(SQL_OVERTIME_COMPANY_AUTHORITY.contains(bind), "{bind}");
        }
        assert_eq!(LEAVE_POLICY_PERMISSION, "leave.policy.manage");
    }

    #[tokio::test]
    async fn pg_authority_grants_only_leave_policy_holders() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            sqlx::raw_sql(
                "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
                 ('*','policy-role','Policy',true,1,'active');\
                 INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
                 ('*','policy-role',1,'[\"leave.policy.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
                 INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
                 ('a-policy','hr-user','policy-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let authority: Arc<dyn OvertimeCompanyAuthorityPort> =
                Arc::new(PgOvertimeCompanyAuthority);
            let body = json!({
                "engagementId": "e-req",
                "expectedVersion": 0,
                "eligible": true,
                "topLevel": false,
                "reason": "Now eligible"
            });
            // The seeded a-hr assignment (`workflow.hr_admin` only)
            // is denied before any write.
            let error = run(&pool, authority.clone(), &actor(), &body, "pg-auth-key-0001")
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "COMPANY_AUTHORITY_REQUIRED");
            assert_eq!(
                count(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='pg-auth-key-0001'".to_owned()).await,
                0
            );
            // The holding-scoped `leave.policy.manage` assignment
            // passes the gate on the caller's connection.
            let granted_actor = OvertimeActor {
                assignment_id: "a-policy".into(),
                ..actor()
            };
            let result = run(
                &pool,
                authority,
                &granted_actor,
                &body,
                "pg-auth-key-0002",
            )
            .await
            .unwrap();
            assert_eq!(result, json!({"id": "e-req", "version": 1}));
        })
        .await;
    }
}
