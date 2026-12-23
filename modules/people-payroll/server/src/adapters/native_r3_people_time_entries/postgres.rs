//! sqlx execution for the time-entry writes: owner reads
//! (`people_payroll_rd_payroll_active_engagement_user_scoped`,
//! `people_payroll_rd_payroll_time_entry_scoped`, `?` renumbered
//! to `$n`) and one-transaction staged commits (active-engagement
//! guard + `people_payroll_stmt_12`; editable-time guard +
//! `people_payroll_stmt_13`; reviewable-time guard +
//! `people_payroll_stmt_14`/`15` with workflow decision-evidence
//! facts), each closing with the workflow ledger like the landed
//! lifecycle-writes slice. Guard failures roll the unit back and
//! surface `PEOPLE_CHANGED` (see lane report caveat).

use super::application::{
    AttachmentPort, TimeFuture, TimeReads, TimeUnit, key_invalid, reject_digest,
};
use super::domain::{
    AttachmentBinding, Bind, CreateInput, EngagementRow, EntryRow, OP_APPROVE, OP_CREATE,
    OP_REJECT, OP_UPDATE, ReviewInput, Stmt, TimeActor, TimeResult, UpdateInput, create_input_json,
    request_hash, review_input_json, unavailable, update_input_json, valid_commit_key, valid_id,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

/// `people_payroll_rd_payroll_active_engagement_user_scoped`
/// (binds `[engagementId, companyId, branchId, branchId, departmentId, departmentId]`).
pub const SQL_ENGAGEMENT: &str = "SELECT e.*,p.user_id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.id=$1 AND e.company_id=$2 AND e.status='active' AND p.status='active' AND ($3::text IS NULL OR e.branch_id=$4) AND ($5::text IS NULL OR e.department_id=$6)";
/// `people_payroll_rd_payroll_time_entry_scoped`
/// (binds `[entryId, companyId, userId, branchId, branchId, departmentId, departmentId]`).
pub const SQL_ENTRY: &str = "SELECT t.*,e.start_date,e.end_date FROM hr_time_entries t JOIN hr_engagements e ON e.id=t.engagement_id WHERE t.id=$1 AND t.company_id=$2 AND t.submitted_by=$3 AND e.status='active' AND ($4::text IS NULL OR e.branch_id=$5) AND ($6::text IS NULL OR e.department_id=$7)";
pub const SQL_REPLAY: &str = "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND record_id=$4 AND authority_json::jsonb->>'companyId'=$5 AND authority_json::jsonb->>'assignmentId'=$6 AND authority_json::jsonb->>'userId'=$7";
const SQL_REPLAY_POOL: &str = "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 AND ($3::text IS NULL OR record_id=$3)";
const SQL_REPLAY_EXISTS: &str = "SELECT 1 FROM command_receipts WHERE command_id=$1";
/// Guard `pp_guard_active_engagement`.
pub const GUARD_ACTIVE: &str =
    "EXISTS(SELECT 1 FROM hr_engagements WHERE id=$1 AND version=$2 AND status='active')";
/// Guard `pp_guard_editable_time_entry`.
pub const GUARD_EDITABLE: &str = "EXISTS(SELECT 1 FROM hr_time_entries WHERE id=$1 AND version=$2 AND status IN ('draft','submitted','rejected') AND submitted_by=$3)";
/// Guard `pp_guard_reviewable_time_entry`.
pub const GUARD_REVIEWABLE: &str = "EXISTS(SELECT 1 FROM hr_time_entries t JOIN hr_engagements e ON e.id=t.engagement_id JOIN hr_people p ON p.id=e.person_id WHERE t.id=$1 AND t.company_id=$2 AND t.version=$3 AND t.status='submitted' AND t.submitted_by!=$4 AND (p.user_id IS NULL OR p.user_id!=$5) AND ($6::text IS NULL OR e.branch_id=$7) AND ($8::text IS NULL OR e.department_id=$9))";
/// `people_payroll_stmt_12` time-entry insert (10 binds).
pub const SQL_CREATE: &str = "INSERT INTO hr_time_entries(id,engagement_id,company_id,work_date,regular_hours,overtime_hours,note,status,submitted_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,'submitted',$8,$9,$10)";
/// `people_payroll_stmt_13` time-entry update (6 binds).
pub const SQL_UPDATE: &str = "UPDATE hr_time_entries SET work_date=$1,regular_hours=$2,overtime_hours=$3,note=$4,status='submitted',approved_by=NULL,rejection_reason=NULL,version=version+1,updated_at=$5 WHERE id=$6";
/// `people_payroll_stmt_14` time-entry reject (3 binds).
pub const SQL_REJECT: &str = "UPDATE hr_time_entries SET status='rejected',rejection_reason=$1,version=version+1,updated_at=$2 WHERE id=$3";
/// `people_payroll_stmt_15` time-entry approve (3 binds).
pub const SQL_APPROVE: &str = "UPDATE hr_time_entries SET status='approved',approved_by=$1,version=version+1,updated_at=$2 WHERE id=$3";
/// Workflow `wf_native_payroll_owner_facts_12` (9 binds).
pub const SQL_FACTS_REJECT: &str = "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";
/// Workflow `wf_native_payroll_owner_facts_13` (9 binds).
pub const SQL_FACTS_APPROVE: &str = "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";

pub const ALL_STATEMENTS: [&str; 11] = [
    SQL_ENGAGEMENT,
    SQL_ENTRY,
    SQL_REPLAY,
    GUARD_ACTIVE,
    GUARD_EDITABLE,
    GUARD_REVIEWABLE,
    SQL_CREATE,
    SQL_UPDATE,
    SQL_REJECT,
    SQL_FACTS_REJECT,
    SQL_FACTS_APPROVE,
];

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn optional_text(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column).map_err(|_| unavailable())
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn conflict() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn people_changed(message: &'static str) -> BusinessError {
    err(FailureKind::Conflict, "PEOPLE_CHANGED", message)
}

fn prior_result<T: serde::de::DeserializeOwned>(
    stored_hash: &str,
    raw: Option<String>,
    expected: &str,
) -> Result<T, BusinessError> {
    if stored_hash != expected {
        return Err(conflict());
    }
    let text = raw.ok_or_else(unavailable)?;
    serde_json::from_str(&text).map_err(|_| unavailable())
}

/// One Pg store implementing the time-entry reads and write units.
pub struct PgTimeEntries {
    pool: DatabasePool,
    attachments: std::sync::Arc<dyn AttachmentPort>,
}

impl PgTimeEntries {
    pub fn new(pool: DatabasePool, attachments: std::sync::Arc<dyn AttachmentPort>) -> Self {
        Self { pool, attachments }
    }

    pub fn attachments(&self) -> std::sync::Arc<dyn AttachmentPort> {
        self.attachments.clone()
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

impl TimeReads for PgTimeEntries {
    fn engagement_scoped<'a>(
        &'a self,
        actor: &'a TimeActor,
        engagement_id: &'a str,
    ) -> TimeFuture<'a, Option<EngagementRow>> {
        let actor = actor.clone();
        let engagement_id = engagement_id.to_owned();
        Box::pin(async move {
            if !valid_id(&engagement_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_ENGAGEMENT))
                .bind(&engagement_id)
                .bind(&actor.company_id)
                .bind(&actor.branch_id)
                .bind(&actor.branch_id)
                .bind(&actor.department_id)
                .bind(&actor.department_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(EngagementRow {
                    version: integer(row, "version")?,
                    user_id: optional_text(row, "user_id")?,
                    start_date: text(row, "start_date")?,
                    end_date: optional_text(row, "end_date")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn entry_scoped<'a>(
        &'a self,
        actor: &'a TimeActor,
        entry_id: &'a str,
    ) -> TimeFuture<'a, Option<EntryRow>> {
        let actor = actor.clone();
        let entry_id = entry_id.to_owned();
        Box::pin(async move {
            if !valid_id(&entry_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_ENTRY))
                .bind(&entry_id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(&actor.branch_id)
                .bind(&actor.branch_id)
                .bind(&actor.department_id)
                .bind(&actor.department_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(EntryRow {
                    status: text(row, "status")?,
                    start_date: text(row, "start_date")?,
                    end_date: optional_text(row, "end_date")?,
                })),
                None => Ok(None),
            }
        })
    }
}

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

fn key_gate(key: &str) -> Result<(), BusinessError> {
    if !valid_commit_key(key) {
        return Err(key_invalid());
    }
    Ok(())
}

async fn replay_in_tx<T: serde::de::DeserializeOwned>(
    connection: &mut sqlx::PgConnection,
    actor: &TimeActor,
    operation: &str,
    record_id: &str,
    key: &str,
    hash: &str,
) -> Result<Option<T>, TxError> {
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
                return Err(biz(conflict()));
            }
            Ok(None)
        }
    }
}

async fn exec_stmt(connection: &mut sqlx::PgConnection, stmt: &Stmt) -> Result<(), TxError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(stmt.sql.as_str()));
    for bind in &stmt.binds {
        query = match bind {
            Bind::Text(value) => query.bind(value),
            Bind::OptText(value) => query.bind(value),
            Bind::I64(value) => query.bind(value),
            Bind::F64(value) => query.bind(value),
            Bind::Bool(value) => query.bind(value),
            Bind::Null => query.bind(Option::<String>::None),
        };
    }
    query
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    Ok(())
}

fn create_hash(actor: &TimeActor, input: &CreateInput, key: &str) -> String {
    request_hash(
        actor,
        OP_CREATE,
        &format!("time-{key}"),
        &create_input_json(input),
    )
}

fn update_hash(actor: &TimeActor, entry_id: &str, input: &UpdateInput) -> String {
    request_hash(actor, OP_UPDATE, entry_id, &update_input_json(input))
}

fn reject_hash(actor: &TimeActor, entry_id: &str, input: &ReviewInput) -> String {
    request_hash(actor, OP_REJECT, entry_id, &review_input_json(input))
}

fn approve_hash(actor: &TimeActor, entry_id: &str, expected_version: i64) -> String {
    request_hash(
        actor,
        OP_APPROVE,
        entry_id,
        &format!("{{\"expectedVersion\":{expected_version}}}"),
    )
}

async fn replay_pool<T: serde::de::DeserializeOwned>(
    pool: &DatabasePool,
    key: &str,
    hash: &str,
    operation: &str,
    record_id: Option<&str>,
) -> Result<Option<T>, BusinessError> {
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
                return Err(conflict());
            }
            Ok(None)
        }
    }
}

impl TimeUnit for PgTimeEntries {
    fn replay_create<'a>(&'a self, key: &'a str, hash: &str) -> TimeFuture<'a, Option<TimeResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            replay_pool(
                &self.pool,
                &key,
                &hash,
                OP_CREATE,
                Some(&format!("time-{key}")),
            )
            .await
        })
    }

    fn replay_update<'a>(&'a self, key: &'a str, hash: &str) -> TimeFuture<'a, Option<TimeResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move { replay_pool(&self.pool, &key, &hash, OP_UPDATE, None).await })
    }

    fn commit_create<'a>(
        &'a self,
        actor: &'a TimeActor,
        input: &'a CreateInput,
        engagement: &'a EngagementRow,
        key: &'a str,
        now_ms: i64,
    ) -> TimeFuture<'a, TimeResult> {
        let actor = actor.clone();
        let input = input.clone();
        let engagement = engagement.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = create_hash(&actor, &input, &key);
            let result = TimeResult {
                id: format!("time-{key}"),
                status: "submitted".to_owned(),
                version: 1,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let engagement = engagement.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<TimeResult>(
                        &mut *connection,
                        &actor,
                        OP_CREATE,
                        &result.id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    let ok: bool =
                        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT ({GUARD_ACTIVE})")))
                            .bind(&input.engagement_id)
                            .bind(engagement.version)
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(people_changed(
                            "Active employee placement changed; reload and resubmit.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_CREATE))
                        .bind(&result.id)
                        .bind(&input.engagement_id)
                        .bind(&actor.company_id)
                        .bind(&input.work_date)
                        .bind(input.regular_hours)
                        .bind(input.overtime_hours)
                        .bind(&input.note)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        Ledger {
                            key: &key,
                            operation: OP_CREATE,
                            record_type: "hr_time_entries",
                            audit_stem: "people-time-entry",
                            record_id: &result.id,
                            version: result.version,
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

    fn commit_update<'a>(
        &'a self,
        actor: &'a TimeActor,
        entry_id: &'a str,
        input: &'a UpdateInput,
        binding: &'a AttachmentBinding,
        key: &'a str,
        now_ms: i64,
    ) -> TimeFuture<'a, TimeResult> {
        let actor = actor.clone();
        let entry_id = entry_id.to_owned();
        let input = input.clone();
        let binding = binding.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = update_hash(&actor, &entry_id, &input);
            let result = TimeResult {
                id: entry_id.clone(),
                status: "submitted".to_owned(),
                version: input.expected_version + 1,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let entry_id = entry_id.clone();
                let input = input.clone();
                let binding = binding.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<TimeResult>(
                        &mut *connection,
                        &actor,
                        OP_UPDATE,
                        &entry_id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    for stmt in &binding.guards {
                        exec_stmt(&mut *connection, stmt).await?;
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_EDITABLE})"
                    )))
                    .bind(&entry_id)
                    .bind(input.expected_version)
                    .bind(&actor.user_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(people_changed(
                            "Time entry changed; reload and resubmit.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_UPDATE))
                        .bind(&input.work_date)
                        .bind(input.regular_hours)
                        .bind(input.overtime_hours)
                        .bind(&input.note)
                        .bind(now_ms)
                        .bind(&entry_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    for stmt in &binding.steps {
                        exec_stmt(&mut *connection, stmt).await?;
                    }
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        Ledger {
                            key: &key,
                            operation: OP_UPDATE,
                            record_type: "hr_time_entries",
                            audit_stem: "people-time-entry",
                            record_id: &result.id,
                            version: result.version,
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

    fn commit_reject<'a>(
        &'a self,
        actor: &'a TimeActor,
        entry_id: &'a str,
        input: &'a ReviewInput,
        key: &'a str,
        now_ms: i64,
    ) -> TimeFuture<'a, TimeResult> {
        let actor = actor.clone();
        let entry_id = entry_id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = reject_hash(&actor, &entry_id, &input);
            let result = TimeResult {
                id: entry_id.clone(),
                status: "rejected".to_owned(),
                version: input.expected_version + 1,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let entry_id = entry_id.clone();
                let input = input.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<TimeResult>(
                        &mut *connection,
                        &actor,
                        OP_REJECT,
                        &entry_id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    reviewable_guard(&mut *connection, &actor, &entry_id, input.expected_version)
                        .await?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_REJECT))
                        .bind(&input.reason)
                        .bind(now_ms)
                        .bind(&entry_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_FACTS_REJECT))
                        .bind(uuid::Uuid::new_v4().to_string())
                        .bind(&key)
                        .bind(&entry_id)
                        .bind(OP_REJECT)
                        .bind(&actor.user_id)
                        .bind(&actor.assignment_id)
                        .bind(input.expected_version)
                        .bind(reject_digest(&input))
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        Ledger {
                            key: &key,
                            operation: OP_REJECT,
                            record_type: "hr_time_entries",
                            audit_stem: "people-time-entry",
                            record_id: &result.id,
                            version: result.version,
                            result: &result,
                            state: "rejected",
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

    fn commit_approve<'a>(
        &'a self,
        actor: &'a TimeActor,
        entry_id: &'a str,
        expected_version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> TimeFuture<'a, TimeResult> {
        let actor = actor.clone();
        let entry_id = entry_id.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = approve_hash(&actor, &entry_id, expected_version);
            let result = TimeResult {
                id: entry_id.clone(),
                status: "approved".to_owned(),
                version: expected_version + 1,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let entry_id = entry_id.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<TimeResult>(
                        &mut *connection,
                        &actor,
                        OP_APPROVE,
                        &entry_id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    reviewable_guard(&mut *connection, &actor, &entry_id, expected_version).await?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_APPROVE))
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(&entry_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_FACTS_APPROVE))
                        .bind(uuid::Uuid::new_v4().to_string())
                        .bind(&key)
                        .bind(&entry_id)
                        .bind(OP_APPROVE)
                        .bind(&actor.user_id)
                        .bind(&actor.assignment_id)
                        .bind(expected_version)
                        .bind(&key)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        Ledger {
                            key: &key,
                            operation: OP_APPROVE,
                            record_type: "hr_time_entries",
                            audit_stem: "people-time-entry",
                            record_id: &result.id,
                            version: result.version,
                            result: &result,
                            state: "approved",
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

async fn reviewable_guard(
    connection: &mut sqlx::PgConnection,
    actor: &TimeActor,
    entry_id: &str,
    expected_version: i64,
) -> Result<(), TxError> {
    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT ({GUARD_REVIEWABLE})")))
        .bind(entry_id)
        .bind(&actor.company_id)
        .bind(expected_version)
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(&actor.branch_id)
        .bind(&actor.branch_id)
        .bind(&actor.department_id)
        .bind(&actor.department_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    if !ok {
        return Err(biz(people_changed(
            "Time entry changed or is not reviewable; reload and decide again.",
        )));
    }
    Ok(())
}

struct Ledger<'a, T> {
    key: &'a str,
    operation: &'a str,
    record_type: &'a str,
    audit_stem: &'a str,
    record_id: &'a str,
    version: i64,
    result: &'a T,
    state: &'a str,
    hash: &'a str,
    now_ms: i64,
}

async fn insert_ledger<T: serde::Serialize>(
    connection: &mut sqlx::PgConnection,
    actor: &TimeActor,
    ledger: Ledger<'_, T>,
) -> Result<(), TxError> {
    let Ledger {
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
        "branchId": serde_json::Value::Null,
        "departmentId": serde_json::Value::Null,
        "userId": actor.user_id,
    })
    .to_string();
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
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
        return Err(biz(conflict()));
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$7,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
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
        "authority": serde_json::from_str::<serde_json::Value>(&authority).unwrap_or(serde_json::Value::Null),
        "id": record_id,
        "state": state,
        "companyId": actor.company_id,
        "version": version,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_keep_retained_shape() {
        assert!(SQL_CREATE.contains("'submitted'"));
        assert!(SQL_UPDATE.contains("approved_by=NULL"));
        assert!(GUARD_REVIEWABLE.contains("t.status='submitted'"));
        assert_eq!(ALL_STATEMENTS.len(), 11);
        assert_eq!(
            crate::adapters::native_r3_people_time_entries::domain::invalid("X", "Y").message,
            "Y"
        );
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
        let err = prior_result::<TimeResult>("stored", Some("not json".to_owned()), "expected")
            .unwrap_err();
        assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
        let prior: TimeResult =
            prior_result("stored", Some("{\"id\":\"time-k\",\"status\":\"submitted\",\"version\":1}".to_owned()), "stored")
                .unwrap();
        assert_eq!(prior.id, "time-k");
    }
}
