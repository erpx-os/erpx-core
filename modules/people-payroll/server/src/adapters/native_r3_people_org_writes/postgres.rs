//! sqlx execution for the organization writes: retained statement
//! texts (`organization_owner_write` registry, people-payroll
//! `pp_organization_defaults_stmt_1/2`, lane-28 acceptance count,
//! people-payroll incomplete-placement read, collaboration
//! acceptance notifications; `?` renumbered to `$n`) and
//! one-transaction staged commits closing with the workflow ledger
//! like the landed lifecycle writes slice. Version/independent
//! guards re-run inside the commit transaction; guard failures map
//! to the named conflicts (see lane report caveat).

use super::application::{LeaveCommit, OrgFuture, OrgReads, OrgUnit, ReviewCommit};
use super::domain::{
    AcceptanceChecks, AcceptanceRow, OP_ACCEPT_REVIEW, OP_ACCEPT_REVOKE,
    OP_ACCEPT_SUBMIT, OP_LEAVE_SAVE, OrgActor, RevokeInput, SubmitInput, decision_input_json, err,
    invalid, leave_input_json, request_hash, revoke_input_json, submit_input_json, unavailable,
    valid_commit_key,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::Row;

/// `pc_staff_company_authority` (binds `[assignmentId, companyId, permission, now, now]`).
pub const SQL_AUTHORITY: &str = "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,$3) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=$4 AND valid_until>$5 LIMIT 1";
/// `staff_default_level` (binds `[levelId, companyId]`).
pub const SQL_LEVEL: &str =
    "SELECT level_number FROM staff_levels WHERE id=$1 AND company_id=$2 AND active=1";
/// `staff_default_leave_types` (binds `[companyId]`).
pub const SQL_LEAVE_TYPES: &str = "SELECT id,code FROM (SELECT \"id\",\"company_id\",\"code\",\"name\",\"description\",\"tracked\",\"evidence_after_units\",\"evidence_note\",\"private_evidence\",\"active\",\"effective_from\",\"effective_to\",\"created_by\",\"created_at\",\"updated_at\" FROM leave_types) leave_types WHERE company_id=$1 AND code IN ('annual','sick') AND active=true AND tracked=true";
/// `staff_default_leave_version` (binds `[companyId, levelId]`).
pub const SQL_LEAVE_VERSION: &str = "SELECT coalesce(max(version),0) version FROM level_leave_defaults WHERE company_id=$1 AND level_id=$2";
/// `pp_organization_defaults_stmt_1` (8 binds).
pub const SQL_POLICY_INSERT: &str = "INSERT INTO leave_policy_versions(id,company_id,policy_key,version,name,status,effective_from,timezone,workweek_json,created_by,created_at) VALUES($1,$2,$3,$4,$5,'active',$6,'UTC','[1,2,3,4,5]'::jsonb,$7,$8)";
/// `pp_organization_defaults_stmt_2` (3 binds).
pub const SQL_RULE_INSERT: &str = "INSERT INTO leave_policy_rules(policy_version_id,leave_type_id,grant_kind,grant_units,accrual_units,employee_eligible,contractor_eligible) VALUES($1,$2,'annual',$3,0,true,false)";
/// `level_leave_default_insert` (7 binds).
pub const SQL_LEVEL_INSERT: &str = "INSERT INTO level_leave_defaults(id,company_id,level_id,version,policy_version_id,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)";
/// `acceptance_read_company` (binds `[companyId, companyId]`).
pub const SQL_COMPANY: &str = "SELECT id,display_name,status FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='company'";
/// `acceptance_read_branches` (binds `[companyId]`).
pub const SQL_BRANCHES: &str = "SELECT count(*) count FROM organization_nodes WHERE company_id=$1 AND kind='branch' AND status='active'";
/// Lane-28 `ACCEPTANCE_COUNT_SQL` (binds `[companyId]`).
pub const SQL_LEVELS_COUNT: &str = "SELECT count(*)::bigint active_count FROM (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) staff_levels WHERE company_id=$1 AND active=1 AND level_number BETWEEN 1 AND 6";
/// `acceptance_read_ceo` (binds `[companyId]`).
pub const SQL_CEO: &str = "SELECT count(*) count FROM organization_positions WHERE company_id=$1 AND active=1 AND is_ceo=1";
/// `people_payroll_rd_company_acceptance_incomplete_placement` (binds `[companyId]`).
pub const SQL_INCOMPLETE: &str = "SELECT count(*) count FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id LEFT JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id WHERE e.company_id=$1 AND e.status='active' AND p.status='active' AND (l.id IS NULL OR l.active!=1 OR e.position_id IS NULL)";
/// `acceptance_read_current` (binds `[companyId]`).
pub const SQL_CURRENT: &str = "SELECT * FROM company_business_acceptance WHERE company_id=$1";
pub const SQL_REPLAY: &str = "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND record_id=$4 AND authority_json::jsonb->>'companyId'=$5 AND authority_json::jsonb->>'assignmentId'=$6 AND authority_json::jsonb->>'userId'=$7";
const SQL_REPLAY_POOL: &str = "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 AND record_id=$3";
const SQL_REPLAY_EXISTS: &str = "SELECT 1 FROM command_receipts WHERE command_id=$1";
/// `acceptance_submit_version_check` (binds `[companyId, version]`).
pub const GUARD_SUBMIT: &str = "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=$1 AND version=$2 AND status IN ('draft','rejected','revoked'))";
/// `acceptance_review_version_check` (binds `[companyId, version]`).
pub const GUARD_REVIEW: &str = "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=$1 AND version=$2 AND status='submitted')";
/// `acceptance_revoke_version_check` (binds `[companyId, expectedVersion]`).
pub const GUARD_REVOKE: &str = "EXISTS(SELECT 1 FROM company_business_acceptance WHERE company_id=$1 AND version=$2 AND status='accepted')";
/// Identity `independent-review` assertion (`NOT iam_same_person(?,?,?)`).
pub const GUARD_INDEPENDENT: &str = "SELECT NOT iam_same_person($1,$2,$3)";
/// `acceptance_submit` (6 binds).
pub const SQL_SUBMIT: &str = "INSERT INTO company_business_acceptance(company_id,status,version,requested_by,requested_at,reason,updated_at) VALUES($1,'submitted',$2,$3,$4,$5,$6) ON CONFLICT(company_id) DO UPDATE SET status='submitted',version=excluded.version,requested_by=excluded.requested_by,reviewed_by=NULL,requested_at=excluded.requested_at,reviewed_at=NULL,reason=excluded.reason,review_reason=NULL,updated_at=excluded.updated_at";
/// `acceptance_submitted_event` (6 binds).
pub const SQL_SUBMIT_EVENT: &str = "INSERT INTO company_business_acceptance_events(id,company_id,action,actor_id,version,reason,created_at) VALUES($1,$2,'submitted',$3,$4,$5,$6)";
/// `acceptance_review` (7 binds).
pub const SQL_REVIEW: &str = "UPDATE company_business_acceptance SET status=$1,version=$2,reviewed_by=$3,reviewed_at=$4,review_reason=$5,updated_at=$6 WHERE company_id=$7";
/// `acceptance_review_event` (7 binds).
pub const SQL_REVIEW_EVENT: &str = "INSERT INTO company_business_acceptance_events(id,company_id,action,actor_id,version,reason,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)";
/// `acceptance_revoke` (5 binds).
pub const SQL_REVOKE: &str = "UPDATE company_business_acceptance SET status='revoked',version=$1,reviewed_by=NULL,reviewed_at=$2,review_reason=$3,updated_at=$4 WHERE company_id=$5";
/// `acceptance_revoked_event` (6 binds).
pub const SQL_REVOKE_EVENT: &str = "INSERT INTO company_business_acceptance_events(id,company_id,action,actor_id,version,reason,created_at) VALUES($1,$2,'revoked',$3,$4,$5,$6)";
/// Collaboration `company_acceptance_reviewer` notification
/// (binds `[key, companyId, recordId, recordVersion, now, companyId,
/// excludedUserId, now, now]` in placeholder order).
pub const SQL_NOTIFY_REVIEWER: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT 'company-acceptance-notice-'||$1||'-'||a.user_id,$2,a.user_id,'company_business_acceptance',$3,$4,'Company setup acceptance is ready for independent review',$5 FROM assignments a WHERE a.company_id=$6 AND a.user_id<>$7 AND a.scope_kind='holding' AND iam_assignment_active(a.id,$8) AND iam_principal_active(a.user_id,a.company_id,$9) AND iam_role_allows(a.role,a.company_id,'organization.manage') ON CONFLICT DO NOTHING";
/// Collaboration `company_acceptance_result` notification (4 binds).
pub const SQL_NOTIFY_RESULT: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT 'company-acceptance-result-'||$1||'-'||requested_by,company_id,requested_by,'company_business_acceptance',company_id,version,$2,$3 FROM company_business_acceptance WHERE company_id=$4 ON CONFLICT DO NOTHING";

pub const ALL_STATEMENTS: [&str; 21] = [
    SQL_AUTHORITY,
    SQL_LEVEL,
    SQL_LEAVE_TYPES,
    SQL_LEAVE_VERSION,
    SQL_POLICY_INSERT,
    SQL_RULE_INSERT,
    SQL_LEVEL_INSERT,
    SQL_COMPANY,
    SQL_BRANCHES,
    SQL_LEVELS_COUNT,
    SQL_CEO,
    SQL_INCOMPLETE,
    SQL_CURRENT,
    SQL_REPLAY,
    SQL_SUBMIT,
    SQL_SUBMIT_EVENT,
    SQL_REVIEW,
    SQL_REVIEW_EVENT,
    SQL_REVOKE,
    SQL_REVOKE_EVENT,
    SQL_NOTIFY_REVIEWER,
];

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

fn map_tx(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn key_invalid() -> BusinessError {
    invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn key_gate(key: &str) -> Result<(), BusinessError> {
    if !valid_commit_key(key) {
        return Err(key_invalid());
    }
    Ok(())
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    err(FailureKind::Conflict, code, message.to_owned())
}

fn conflict_existing() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.".to_owned(),
    )
}

fn persistence() -> BusinessError {
    unavailable()
}

fn prior_result(
    stored_hash: &str,
    raw: Option<String>,
    expected: &str,
) -> Result<Value, BusinessError> {
    if stored_hash != expected {
        return Err(conflict_existing());
    }
    let text = raw.ok_or_else(unavailable)?;
    serde_json::from_str(&text).map_err(|_| unavailable())
}

async fn replay_in_tx(
    connection: &mut sqlx::PgConnection,
    actor: &OrgActor,
    operation: &str,
    record_id: &str,
    key: &str,
    hash: &str,
) -> Result<Option<Value>, TxError> {
    let prior = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .bind(operation)
        .bind(&actor.user_id)
        .bind(record_id)
        .bind(&actor.company_id)
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    match &prior {
        Some(row) => {
            let stored: String = row
                .try_get("request_hash")
                .map_err(|_| biz(unavailable()))?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| biz(unavailable()))?;
            Ok(Some(prior_result(&stored, raw, hash).map_err(biz)?))
        }
        None => {
            let recalled: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(SQL_REPLAY_EXISTS))
                .bind(key)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| biz(unavailable()))?;
            if recalled.is_some() {
                return Err(biz(conflict_existing()));
            }
            Ok(None)
        }
    }
}

async fn replay_pool(
    pool: &DatabasePool,
    key: &str,
    operation: &str,
    record_id: &str,
    hash: &str,
) -> Result<Option<Value>, BusinessError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY_POOL))
        .bind(key)
        .bind(operation)
        .bind(record_id)
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    match &row {
        Some(row) => {
            let stored: String = row.try_get("request_hash").map_err(|_| unavailable())?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
            Ok(Some(prior_result(&stored, raw, hash)?))
        }
        None => {
            let recalled: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(SQL_REPLAY_EXISTS))
                .bind(key)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            if recalled.is_some() {
                return Err(conflict_existing());
            }
            Ok(None)
        }
    }
}

async fn guard_bool(
    connection: &mut sqlx::PgConnection,
    sql: &str,
    company_id: &str,
    version: i64,
) -> Result<bool, TxError> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT ({sql})")))
        .bind(company_id)
        .bind(version)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))
}

struct Ledger<'a> {
    actor: &'a OrgActor,
    key: &'a str,
    operation: &'a str,
    record_type: &'a str,
    audit_stem: &'a str,
    record_id: &'a str,
    version: i64,
    result: &'a Value,
    state: &'a str,
    hash: &'a str,
    now_ms: i64,
}

async fn insert_ledger(
    connection: &mut sqlx::PgConnection,
    ledger: Ledger<'_>,
) -> Result<(), TxError> {
    let Ledger {
        actor,
        key,
        operation,
        record_type,
        audit_stem,
        record_id,
        version,
        result,
        state,
        hash,
        now_ms,
    } = ledger;
    let authority = serde_json::json!({
        "role": "",
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "userId": actor.user_id,
    })
    .to_string();
    let changed = sqlx::query("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING")
        .bind(key)
        .bind(operation)
        .bind(&actor.user_id)
        .bind(hash)
        .bind(record_id)
        .bind(serde_json::to_string(result).map_err(|_| biz(unavailable()))?)
        .bind(now_ms)
        .bind(&authority)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?
        .rows_affected();
    if changed != 1 {
        return Err(biz(conflict_existing()));
    }
    sqlx::query("INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$7,$9,$10) ON CONFLICT(id) DO NOTHING")
        .bind(format!("{audit_stem}-audit-{key}"))
        .bind(key)
        .bind(&actor.user_id)
        .bind(&actor.assignment_id)
        .bind(operation)
        .bind(record_type)
        .bind(record_id)
        .bind(version)
        .bind(now_ms)
        .bind(&authority)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    let payload = serde_json::json!({
        "authority": serde_json::from_str::<Value>(&authority).unwrap_or(Value::Null),
        "id": record_id,
        "state": state,
        "companyId": actor.company_id,
        "version": version,
    })
    .to_string();
    sqlx::query("INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING")
        .bind(format!("{audit_stem}-outbox-{key}"))
        .bind(key)
        .bind(operation)
        .bind(record_type)
        .bind(record_id)
        .bind(version)
        .bind(payload)
        .bind(now_ms)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    Ok(())
}

/// One Pg store implementing the organization-write reads and units.
pub struct PgOrgWrites {
    pool: DatabasePool,
}

impl PgOrgWrites {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

fn acceptance_row(row: &sqlx::postgres::PgRow) -> Result<AcceptanceRow, BusinessError> {
    Ok(AcceptanceRow {
        status: row
            .try_get::<String, _>("status")
            .map_err(|_| persistence())?,
        version: row
            .try_get::<i64, _>("version")
            .map_err(|_| persistence())?,
        requested_by: row
            .try_get::<String, _>("requested_by")
            .map_err(|_| persistence())?,
        reviewed_by: row
            .try_get::<Option<String>, _>("reviewed_by")
            .map_err(|_| persistence())?,
        reason: row
            .try_get::<String, _>("reason")
            .map_err(|_| persistence())?,
        review_reason: row
            .try_get::<Option<String>, _>("review_reason")
            .map_err(|_| persistence())?,
        updated_at: row
            .try_get::<i64, _>("updated_at")
            .map_err(|_| persistence())?,
    })
}

impl OrgReads for PgOrgWrites {
    fn company_authority<'a>(
        &'a self,
        actor: &'a OrgActor,
        permission: &'a str,
        now_ms: i64,
    ) -> OrgFuture<'a, bool> {
        let actor = actor.clone();
        let permission = permission.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_AUTHORITY))
                .bind(&actor.assignment_id)
                .bind(&actor.company_id)
                .bind(permission.as_str())
                .bind(now_ms)
                .bind(now_ms)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| persistence())?;
            Ok(row.is_some())
        })
    }

    fn level_number<'a>(
        &'a self,
        actor: &'a OrgActor,
        level_id: &'a str,
    ) -> OrgFuture<'a, Option<i64>> {
        let actor = actor.clone();
        let level_id = level_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_LEVEL))
                .bind(level_id.as_str())
                .bind(&actor.company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| persistence())?;
            match row {
                Some(row) => Ok(Some(
                    row.try_get::<i64, _>("level_number")
                        .map_err(|_| persistence())?,
                )),
                None => Ok(None),
            }
        })
    }

    fn leave_types<'a>(&'a self, actor: &'a OrgActor) -> OrgFuture<'a, Vec<(String, String)>> {
        let actor = actor.clone();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_LEAVE_TYPES))
                .bind(&actor.company_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| persistence())?;
            let mut types = Vec::with_capacity(rows.len());
            for row in &rows {
                types.push((
                    row.try_get::<String, _>("id").map_err(|_| persistence())?,
                    row.try_get::<String, _>("code")
                        .map_err(|_| persistence())?,
                ));
            }
            Ok(types)
        })
    }

    fn leave_version<'a>(&'a self, actor: &'a OrgActor, level_id: &'a str) -> OrgFuture<'a, i64> {
        let actor = actor.clone();
        let level_id = level_id.to_owned();
        Box::pin(async move {
            let value: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(SQL_LEAVE_VERSION))
                .bind(&actor.company_id)
                .bind(level_id.as_str())
                .fetch_one(self.pool.raw())
                .await
                .map_err(|_| persistence())?;
            Ok(value)
        })
    }

    fn acceptance_checks<'a>(&'a self, actor: &'a OrgActor) -> OrgFuture<'a, AcceptanceChecks> {
        let actor = actor.clone();
        Box::pin(async move {
            let company = sqlx::query(sqlx::AssertSqlSafe(SQL_COMPANY))
                .bind(&actor.company_id)
                .bind(&actor.company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| persistence())?;
            let (company_status, company_name) = match &company {
                Some(row) => (
                    row.try_get::<Option<String>, _>("status")
                        .map_err(|_| persistence())?,
                    row.try_get::<Option<String>, _>("display_name")
                        .map_err(|_| persistence())?,
                ),
                None => (None, None),
            };
            let count = |sql: &'static str| {
                let pool = self.pool.clone();
                let company_id = actor.company_id.clone();
                async move {
                    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                        .bind(company_id.as_str())
                        .fetch_one(pool.raw())
                        .await
                        .map_err(|_| persistence())
                }
            };
            Ok(AcceptanceChecks {
                company_status,
                company_name,
                branches: count(SQL_BRANCHES).await?,
                levels: count(SQL_LEVELS_COUNT).await?,
                ceo: count(SQL_CEO).await?,
                incomplete: count(SQL_INCOMPLETE).await?,
            })
        })
    }

    fn acceptance_current<'a>(
        &'a self,
        actor: &'a OrgActor,
    ) -> OrgFuture<'a, Option<AcceptanceRow>> {
        let actor = actor.clone();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_CURRENT))
                .bind(&actor.company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| persistence())?;
            row.as_ref().map(acceptance_row).transpose()
        })
    }
}

impl OrgUnit for PgOrgWrites {
    fn replay<'a>(
        &'a self,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        hash: &str,
    ) -> OrgFuture<'a, Option<Value>> {
        let key = key.to_owned();
        let operation = operation.to_owned();
        let record_id = record_id.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            replay_pool(&self.pool, &key, &operation, &record_id, &hash).await
        })
    }

    fn commit_leave<'a>(&'a self, commit: LeaveCommit<'a>) -> OrgFuture<'a, Value> {
        let LeaveCommit {
            actor,
            level_id,
            input,
            level_number,
            types,
            today,
            key,
            now_ms,
        } = commit;
        let actor = actor.clone();
        let level_id = level_id.to_owned();
        let input = input.clone();
        let types = types.to_vec();
        let today = today.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let id = format!("level-leave-{key}");
            let policy_id = format!("policy-{key}");
            let hash = request_hash(&actor, OP_LEAVE_SAVE, &id, &leave_input_json(&input));
            let version = input.expected_version + 1;
            let result =
                serde_json::json!({"id": id, "version": version, "policyVersionId": policy_id});
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let level_id = level_id.clone();
                let types = types.clone();
                let today = today.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx(
                        &mut *connection,
                        &actor,
                        OP_LEAVE_SAVE,
                        result["id"].as_str().unwrap_or_default(),
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_POLICY_INSERT))
                        .bind(result["policyVersionId"].as_str().unwrap_or_default())
                        .bind(&actor.company_id)
                        .bind(format!("level-{level_number}-default"))
                        .bind(version)
                        .bind(format!("Level {level_number} default leave"))
                        .bind(today.as_str())
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    for (type_id, code) in &types {
                        let days = if code == "annual" {
                            input.annual_days
                        } else {
                            input.sick_days
                        };
                        sqlx::query(sqlx::AssertSqlSafe(SQL_RULE_INSERT))
                            .bind(result["policyVersionId"].as_str().unwrap_or_default())
                            .bind(type_id)
                            .bind(days)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_LEVEL_INSERT))
                        .bind(result["id"].as_str().unwrap_or_default())
                        .bind(&actor.company_id)
                        .bind(level_id.as_str())
                        .bind(version)
                        .bind(result["policyVersionId"].as_str().unwrap_or_default())
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        Ledger {
                            actor: &actor,
                            key: &key,
                            operation: OP_LEAVE_SAVE,
                            record_type: "level_leave_default",
                            audit_stem: "org-level-leave",
                            record_id: result["id"].as_str().unwrap_or_default(),
                            version,
                            result: &result,
                            state: "saved",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_submit<'a>(
        &'a self,
        actor: &'a OrgActor,
        input: &'a SubmitInput,
        current_version: Option<i64>,
        record_version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> OrgFuture<'a, Value> {
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(
                &actor,
                OP_ACCEPT_SUBMIT,
                &actor.company_id,
                &submit_input_json(&input),
            );
            let result = serde_json::json!({"companyId": actor.company_id, "status": "submitted", "version": record_version});
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx(
                        &mut *connection,
                        &actor,
                        OP_ACCEPT_SUBMIT,
                        &actor.company_id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    if let Some(current) = current_version
                        && !guard_bool(&mut *connection, GUARD_SUBMIT, &actor.company_id, current)
                            .await?
                    {
                        return Err(biz(conflict(
                            "COMPANY_ACCEPTANCE_LOCKED",
                            "This Company acceptance is already submitted or accepted.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_SUBMIT))
                        .bind(&actor.company_id)
                        .bind(record_version)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(input.reason.as_str())
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_SUBMIT_EVENT))
                        .bind(format!("company-acceptance-event-{key}"))
                        .bind(&actor.company_id)
                        .bind(&actor.user_id)
                        .bind(record_version)
                        .bind(input.reason.as_str())
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_NOTIFY_REVIEWER))
                        .bind(key.as_str())
                        .bind(&actor.company_id)
                        .bind(&actor.company_id)
                        .bind(record_version)
                        .bind(now_ms)
                        .bind(&actor.company_id)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        Ledger {
                            actor: &actor,
                            key: &key,
                            operation: OP_ACCEPT_SUBMIT,
                            record_type: "company_business_acceptance",
                            audit_stem: "org-acceptance",
                            record_id: &actor.company_id,
                            version: record_version,
                            result: &result,
                            state: "submitted",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_review<'a>(&'a self, commit: ReviewCommit<'a>) -> OrgFuture<'a, Value> {
        let ReviewCommit {
            actor,
            input,
            requested_by,
            version,
            status,
            key,
            now_ms,
        } = commit;
        let actor = actor.clone();
        let input = input.clone();
        let requested_by = requested_by.to_owned();
        let status = status.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(
                &actor,
                OP_ACCEPT_REVIEW,
                &actor.company_id,
                &decision_input_json(&input),
            );
            let result = serde_json::json!({"companyId": actor.company_id, "status": status, "version": version});
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let requested_by = requested_by.clone();
                let status = status.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx(
                        &mut *connection,
                        &actor,
                        OP_ACCEPT_REVIEW,
                        &actor.company_id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    if !guard_bool(
                        &mut *connection,
                        GUARD_REVIEW,
                        &actor.company_id,
                        input.expected_version,
                    )
                    .await?
                    {
                        return Err(biz(conflict(
                            "STALE_VERSION",
                            "Company acceptance changed. Reload and review it again.",
                        )));
                    }
                    let independent: bool =
                        sqlx::query_scalar(sqlx::AssertSqlSafe(GUARD_INDEPENDENT))
                            .bind(&actor.user_id)
                            .bind(requested_by.as_str())
                            .bind(&actor.company_id)
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    if !independent {
                        return Err(biz(err(
                            FailureKind::Forbidden,
                            "INDEPENDENT_REVIEW_REQUIRED",
                            "A different Company administrator must review this acceptance."
                                .to_owned(),
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_REVIEW))
                        .bind(status.as_str())
                        .bind(version)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(input.reason.as_str())
                        .bind(now_ms)
                        .bind(&actor.company_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_REVIEW_EVENT))
                        .bind(format!("company-acceptance-event-{key}"))
                        .bind(&actor.company_id)
                        .bind(status.as_str())
                        .bind(&actor.user_id)
                        .bind(version)
                        .bind(input.reason.as_str())
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let message = if status == "accepted" {
                        "Company setup acceptance was approved"
                    } else {
                        "Company setup acceptance was returned for correction"
                    };
                    sqlx::query(sqlx::AssertSqlSafe(SQL_NOTIFY_RESULT))
                        .bind(key.as_str())
                        .bind(message)
                        .bind(now_ms)
                        .bind(&actor.company_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        Ledger {
                            actor: &actor,
                            key: &key,
                            operation: OP_ACCEPT_REVIEW,
                            record_type: "company_business_acceptance",
                            audit_stem: "org-acceptance",
                            record_id: &actor.company_id,
                            version,
                            result: &result,
                            state: &status,
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_revoke<'a>(
        &'a self,
        actor: &'a OrgActor,
        input: &'a RevokeInput,
        version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> OrgFuture<'a, Value> {
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(
                &actor,
                OP_ACCEPT_REVOKE,
                &actor.company_id,
                &revoke_input_json(&input),
            );
            let result = serde_json::json!({"companyId": actor.company_id, "status": "revoked", "version": version});
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx(
                        &mut *connection,
                        &actor,
                        OP_ACCEPT_REVOKE,
                        &actor.company_id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    if !guard_bool(
                        &mut *connection,
                        GUARD_REVOKE,
                        &actor.company_id,
                        input.expected_version,
                    )
                    .await?
                    {
                        return Err(biz(conflict(
                            "STALE_VERSION",
                            "Company acceptance changed. Reload and review it again.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_REVOKE))
                        .bind(version)
                        .bind(now_ms)
                        .bind(input.reason.as_str())
                        .bind(now_ms)
                        .bind(&actor.company_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_REVOKE_EVENT))
                        .bind(format!("company-acceptance-event-{key}"))
                        .bind(&actor.company_id)
                        .bind(&actor.user_id)
                        .bind(version)
                        .bind(input.reason.as_str())
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        Ledger {
                            actor: &actor,
                            key: &key,
                            operation: OP_ACCEPT_REVOKE,
                            record_type: "company_business_acceptance",
                            audit_stem: "org-acceptance",
                            record_id: &actor.company_id,
                            version,
                            result: &result,
                            state: "revoked",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_keep_retained_shape() {
        assert!(SQL_POLICY_INSERT.contains("leave_policy_versions"));
        assert!(SQL_SUBMIT.contains("ON CONFLICT(company_id)"));
        assert!(GUARD_INDEPENDENT.contains("iam_same_person"));
        assert!(SQL_NOTIFY_REVIEWER.contains("company-acceptance-notice-"));
        assert_eq!(ALL_STATEMENTS.len(), 21);
    }

    #[test]
    fn receipt_replay_is_scoped_to_persisted_actor_company_and_operation() {
        assert!(SQL_REPLAY.contains("command_receipts"));
        assert!(SQL_REPLAY.contains("command_id=$1"));
        assert!(SQL_REPLAY.contains("operation=$2"));
        assert!(SQL_REPLAY.contains("actor_id=$3"));
        assert!(SQL_REPLAY.contains("record_id=$4"));
        assert!(SQL_REPLAY.contains("authority_json::jsonb->>'companyId'=$5"));
        assert!(SQL_REPLAY.contains("authority_json::jsonb->>'assignmentId'=$6"));
        assert!(SQL_REPLAY.contains("authority_json::jsonb->>'userId'=$7"));
        assert!(!SQL_REPLAY.contains('?'));
        assert!(SQL_REPLAY_POOL.contains("operation=$2"));
        assert!(SQL_REPLAY_POOL.contains("record_id=$3"));
    }

    #[test]
    fn mismatched_digest_conflicts_before_decoding_prior_result() {
        let err = prior_result("stored", Some("not json".to_owned()), "expected").unwrap_err();
        assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
        let prior = prior_result(
            "stored",
            Some("{\"id\":\"level-leave-k\",\"version\":2}".to_owned()),
            "stored",
        )
        .unwrap();
        assert_eq!(prior["id"], "level-leave-k");
    }
}
