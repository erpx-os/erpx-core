//! sqlx execution for the lifecycle writes: owner reads
//! (`people_payroll_rd_lifecycle_engagement_status`,
//! `people_payroll_rd_lifecycle_case_row`,
//! `people_payroll_rd_lifecycle_engagement_person`,
//! Organization `lifecycle_read_rehire_position`, `?` renumbered
//! to `$n`) and one-transaction staged commits (settings version +
//! IT-assignee guards and upsert/reassign; org graph-snapshot +
//! no-active-engagement guards and engagement/person writes;
//! open-case guard and case/cutoff/IAM revoke+fail-review/task
//! effects), each closing with the workflow ledger like the landed
//! hire-consume slice. Guard failures roll the unit back and
//! surface the step's domain conflict (see lane report caveat).

use super::application::{LifecycleFuture, LifecycleReads, LifecycleUnit};
use super::domain::{
    CancelResult, CaseRow, LifecycleActor, OP_CANCEL, OP_REHIRE, OP_SETTINGS, OldEngagementRow,
    PositionRow, RehireInput, RehirePlan, RehireResult, SettingsInput, SettingsResult, invalid,
    rehire_input_json, request_hash, settings_input_json, unavailable, valid_commit_key, valid_id,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

/// `people_payroll_rd_lifecycle_engagement_status` (binds
/// `[companyId, engagementId, personId]`).
pub const SQL_OLD: &str = "SELECT e.*,p.status person_status FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.company_id=$1 AND e.id=$2 AND e.person_id=$3 AND p.merged_into_id IS NULL";
/// Organization `lifecycle_read_rehire_position` (binds
/// `[companyId, positionId]`).
pub const SQL_POSITION: &str =
    "SELECT * FROM organization_positions WHERE company_id=$1 AND id=$2 AND active=1";
/// `people_payroll_rd_lifecycle_case_row` (retained `SELECT *`;
/// only consumed columns projected, definition cast to text).
pub const SQL_CASE: &str = "SELECT status,effective_at,definition::text definition FROM people_lifecycle_cases WHERE company_id=$1 AND id=$2";
/// `people_payroll_rd_lifecycle_engagement_person` scope projection.
pub const SQL_ENGAGEMENT_SCOPE: &str = "SELECT e.branch_id,e.department_id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.id=$1 AND e.person_id=$2 AND e.company_id=$3 AND p.merged_into_id IS NULL";
/// Workflow replay read (binds `[key]`).
pub const SQL_REPLAY: &str = "SELECT request_hash,result_json,operation,actor_id,record_id,authority_json FROM command_receipts WHERE command_id=$1";
/// Guard `pp_guard_lifecycle_settings_version`.
pub const GUARD_SETTINGS_VERSION: &str =
    "COALESCE((SELECT version FROM people_lifecycle_settings WHERE company_id=$1),0)=$2";
/// Guard `pc_lifecycle_directory_guard` (Identity Access owned).
pub const GUARD_IT_ASSIGNEE: &str = "$1::text IS NULL OR EXISTS(SELECT 1 FROM assignments WHERE company_id=$2 AND user_id=$3 AND scope_kind='holding' AND iam_role_allows(role,company_id,'iam.directory.manage') AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint))";
/// Guard `org_guard_organization_graph` (Organization owned,
/// renumbered; snapshot binds last).
pub const GUARD_ORG_GRAPH: &str = r#"((SELECT jsonb_build_object(
 'people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=$1),
 'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=$2),
 'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=$3),
 'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=$4),
 'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=$5)
)::text snapshot)::jsonb = $6::jsonb)"#;
/// Guard `pp_guard_engagement_active_for_person`.
pub const GUARD_NEW_ENGAGEMENT: &str =
    "NOT EXISTS(SELECT 1 FROM hr_engagements WHERE company_id=$1 AND person_id=$2)";
/// Guard `pp_guard_lifecycle_open_case`.
pub const GUARD_OPEN_CASE: &str = "EXISTS(SELECT 1 FROM people_lifecycle_cases WHERE id=$1 AND company_id=$2 AND version=$3 AND status NOT IN ('completed','cancelled') AND (status!='scheduled' OR effective_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))";
/// `people_lifecycle_stmt_14` settings upsert (3 binds).
pub const SQL_SETTINGS_UPSERT: &str = "INSERT INTO people_lifecycle_settings VALUES($1,$2,$3) ON CONFLICT(company_id) DO UPDATE SET version=excluded.version,definition=excluded.definition";
/// `people_lifecycle_stmt_15` pending-task assignee sweep (2 binds).
pub const SQL_SETTINGS_REASSIGN: &str = "UPDATE people_preparation_tasks SET assignee_id=$1,version=version+1 WHERE company_id=$2 AND assignee_id IS NULL AND status='pending' AND clearance_type IS NULL";
/// `people_lifecycle_stmt_12` rehire engagement insert (15 binds).
pub const SQL_REHIRE_INSERT: &str = "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,position_id,level_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,'onboarding',$10,$11,$12,$13,$14,$15)";
/// `people_lifecycle_stmt_13` person reactivation (3 binds).
pub const SQL_REHIRE_PERSON: &str = "UPDATE hr_people SET status='active',version=version+1,updated_at=$1 WHERE company_id=$2 AND id=$3";
/// `people_lifecycle_stmt_9` case cancel (2 binds).
pub const SQL_CANCEL_CASE: &str = "UPDATE people_lifecycle_cases SET status='cancelled',version=version+1,updated_at=$1 WHERE id=$2";
/// `people_lifecycle_stmt_10` cutoff cancel (2 binds).
pub const SQL_CANCEL_CUTOFF: &str =
    "UPDATE people_access_cutoffs SET cancelled_at=$1 WHERE case_id=$2";
/// Identity `pc_lifecycle_revoke_case_assignments` (2 binds).
pub const SQL_CANCEL_REVOKE: &str = "UPDATE assignments SET revoked_at=$1,version=version+1 WHERE id IN (SELECT assignment_id FROM (SELECT \"id\", \"company_id\", \"case_id\", \"user_id\", \"grant_index\", \"definition\", \"review_id\", \"assignment_id\" FROM people_lifecycle_grants) people_lifecycle_grants WHERE case_id=$2) AND revoked_at IS NULL";
/// Identity `pc_lifecycle_fail_review_case` (1 bind).
pub const SQL_CANCEL_FAIL_REVIEW: &str = "UPDATE iam_reviews SET status='failed',version=version+1 WHERE id IN (SELECT review_id FROM (SELECT \"id\", \"company_id\", \"case_id\", \"user_id\", \"grant_index\", \"definition\", \"review_id\", \"assignment_id\" FROM people_lifecycle_grants) people_lifecycle_grants WHERE case_id=$1) AND status='pending'";
/// `people_lifecycle_stmt_11` pending-task cancel (1 bind).
pub const SQL_CANCEL_TASKS: &str = "UPDATE people_preparation_tasks SET status='cancelled',version=version+1 WHERE case_id=$1 AND status='pending'";

pub const ALL_STATEMENTS: [&str; 19] = [
    SQL_OLD,
    SQL_POSITION,
    SQL_CASE,
    SQL_ENGAGEMENT_SCOPE,
    SQL_REPLAY,
    GUARD_SETTINGS_VERSION,
    GUARD_IT_ASSIGNEE,
    GUARD_ORG_GRAPH,
    GUARD_NEW_ENGAGEMENT,
    GUARD_OPEN_CASE,
    SQL_SETTINGS_UPSERT,
    SQL_SETTINGS_REASSIGN,
    SQL_REHIRE_INSERT,
    SQL_REHIRE_PERSON,
    SQL_CANCEL_CASE,
    SQL_CANCEL_CUTOFF,
    SQL_CANCEL_REVOKE,
    SQL_CANCEL_FAIL_REVIEW,
    SQL_CANCEL_TASKS,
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

fn old_row(row: &sqlx::postgres::PgRow) -> Result<OldEngagementRow, BusinessError> {
    Ok(OldEngagementRow {
        version: integer(row, "version")?,
        status: text(row, "status")?,
        person_status: text(row, "person_status")?,
        branch_id: optional_text(row, "branch_id")?,
        department_id: optional_text(row, "department_id")?,
        worker_type: text(row, "worker_type")?,
        employment_type: text(row, "employment_type")?,
        currency: text(row, "currency")?,
    })
}

fn position_row(row: &sqlx::postgres::PgRow) -> Result<PositionRow, BusinessError> {
    Ok(PositionRow {
        branch_id: optional_text(row, "branch_id")?,
        department_id: optional_text(row, "department_id")?,
        level_id: text(row, "level_id")?,
        title: text(row, "title")?,
    })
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

struct StoredReceipt {
    hash: String,
    operation: String,
    actor_id: String,
    record_id: String,
    company_id: Option<String>,
}

struct ReceiptScope<'a> {
    operation: &'a str,
    actor_id: &'a str,
    company_id: &'a str,
    record_id: &'a str,
}

fn receipt_company(authority_json: Option<&str>) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(authority_json?).ok()?;
    value.get("companyId")?.as_str().map(ToOwned::to_owned)
}

fn stored_receipt(
    row: &sqlx::postgres::PgRow,
) -> Result<(StoredReceipt, Option<String>), BusinessError> {
    let authority: Option<String> = optional_text(row, "authority_json")?;
    Ok((
        StoredReceipt {
            hash: text(row, "request_hash")?,
            operation: text(row, "operation")?,
            actor_id: text(row, "actor_id")?,
            record_id: text(row, "record_id")?,
            company_id: receipt_company(authority.as_deref()),
        },
        optional_text(row, "result_json")?,
    ))
}

fn prior_result<T: serde::de::DeserializeOwned>(
    stored: &StoredReceipt,
    raw: Option<String>,
    expected: &str,
    scope: &ReceiptScope<'_>,
) -> Result<T, BusinessError> {
    if stored.hash != expected
        || stored.operation != scope.operation
        || scope.actor_id != stored.actor_id
        || Some(scope.company_id) != stored.company_id.as_deref()
        || scope.record_id != stored.record_id
    {
        return Err(conflict());
    }
    let text = raw.ok_or_else(unavailable)?;
    serde_json::from_str(&text).map_err(|_| unavailable())
}

/// One Pg store implementing the lifecycle reads and write units.
pub struct PgLifecycleWrites {
    pool: DatabasePool,
}

impl PgLifecycleWrites {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

impl LifecycleReads for PgLifecycleWrites {
    fn old_engagement<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        person_id: &'a str,
    ) -> LifecycleFuture<'a, Option<OldEngagementRow>> {
        let company_id = company_id.to_owned();
        let engagement_id = engagement_id.to_owned();
        let person_id = person_id.to_owned();
        Box::pin(async move {
            if !valid_id(&company_id) || !valid_id(&engagement_id) || !valid_id(&person_id) {
                return Err(invalid("VALIDATION_FAILED", "Use bounded identities."));
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_OLD))
                .bind(&company_id)
                .bind(&engagement_id)
                .bind(&person_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(old_row).transpose()
        })
    }

    fn rehire_position<'a>(
        &'a self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> LifecycleFuture<'a, Option<PositionRow>> {
        let company_id = company_id.to_owned();
        let position_id = position_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_POSITION))
                .bind(&company_id)
                .bind(&position_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(position_row).transpose()
        })
    }

    fn case_row<'a>(
        &'a self,
        company_id: &'a str,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, Option<CaseRow>> {
        let company_id = company_id.to_owned();
        let case_id = case_id.to_owned();
        Box::pin(async move {
            if !valid_id(&case_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_CASE))
                .bind(&company_id)
                .bind(&case_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(CaseRow {
                    status: text(row, "status")?,
                    effective_at: integer(row, "effective_at")?,
                    definition: text(row, "definition")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn engagement_scope<'a>(
        &'a self,
        engagement_id: &'a str,
        person_id: &'a str,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Option<(Option<String>, Option<String>)>> {
        let engagement_id = engagement_id.to_owned();
        let person_id = person_id.to_owned();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_ENGAGEMENT_SCOPE))
                .bind(&engagement_id)
                .bind(&person_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some((
                    optional_text(row, "branch_id")?,
                    optional_text(row, "department_id")?,
                ))),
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
        return Err(err(
            FailureKind::InvalidInput,
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        ));
    }
    Ok(())
}

async fn replay_in_tx<T: serde::de::DeserializeOwned>(
    connection: &mut sqlx::PgConnection,
    key: &str,
    hash: &str,
    scope: &ReceiptScope<'_>,
) -> Result<Option<T>, TxError> {
    let prior = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    match &prior {
        Some(row) => {
            let (stored, raw) = stored_receipt(row).map_err(biz)?;
            Ok(Some(prior_result(&stored, raw, hash, scope).map_err(biz)?))
        }
        None => Ok(None),
    }
}

async fn replay_row<T: serde::de::DeserializeOwned>(
    pool: &DatabasePool,
    key: &str,
    hash: &str,
    scope: &ReceiptScope<'_>,
) -> Result<Option<T>, BusinessError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    match &row {
        Some(row) => {
            let (stored, raw) = stored_receipt(row)?;
            Ok(Some(prior_result(&stored, raw, hash, scope)?))
        }
        None => Ok(None),
    }
}

fn settings_hash(actor: &LifecycleActor, input: &SettingsInput) -> String {
    request_hash(
        actor,
        OP_SETTINGS,
        &actor.company_id,
        &settings_input_json(input),
    )
}

fn rehire_hash(actor: &LifecycleActor, input: &RehireInput, record_id: &str) -> String {
    request_hash(actor, OP_REHIRE, record_id, &rehire_input_json(input))
}

fn cancel_hash(actor: &LifecycleActor, case_id: &str, expected_version: i64) -> String {
    let id = serde_json::to_string(case_id).unwrap_or_else(|_| "\"\"".to_owned());
    let input_json = format!("{{\"id\":{id},\"expectedVersion\":{expected_version}}}");
    request_hash(actor, OP_CANCEL, case_id, &input_json)
}

impl LifecycleUnit for PgLifecycleWrites {
    fn replay_settings<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        record_id: &'a str,
        key: &'a str,
        hash: &str,
    ) -> LifecycleFuture<'a, Option<SettingsResult>> {
        let actor = actor.clone();
        let record_id = record_id.to_owned();
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            let scope = ReceiptScope {
                operation: OP_SETTINGS,
                actor_id: &actor.user_id,
                company_id: &actor.company_id,
                record_id: &record_id,
            };
            replay_row(&self.pool, &key, &hash, &scope).await
        })
    }

    fn replay_rehire<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        record_id: &'a str,
        key: &'a str,
        hash: &str,
    ) -> LifecycleFuture<'a, Option<RehireResult>> {
        let actor = actor.clone();
        let record_id = record_id.to_owned();
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            let scope = ReceiptScope {
                operation: OP_REHIRE,
                actor_id: &actor.user_id,
                company_id: &actor.company_id,
                record_id: &record_id,
            };
            replay_row(&self.pool, &key, &hash, &scope).await
        })
    }

    fn replay_cancel<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        record_id: &'a str,
        key: &'a str,
        hash: &str,
    ) -> LifecycleFuture<'a, Option<CancelResult>> {
        let actor = actor.clone();
        let record_id = record_id.to_owned();
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            let scope = ReceiptScope {
                operation: OP_CANCEL,
                actor_id: &actor.user_id,
                company_id: &actor.company_id,
                record_id: &record_id,
            };
            replay_row(&self.pool, &key, &hash, &scope).await
        })
    }

    fn commit_settings<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        input: &'a SettingsInput,
        key: &'a str,
        now_ms: i64,
    ) -> LifecycleFuture<'a, SettingsResult> {
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = settings_hash(&actor, &input);
            let result = SettingsResult {
                version: input.expected_version + 1,
            };
            let company = actor.company_id.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                let company = company.clone();
                Box::pin(async move {
                    let scope = ReceiptScope {
                        operation: OP_SETTINGS,
                        actor_id: &actor.user_id,
                        company_id: &actor.company_id,
                        record_id: &company,
                    };
                    if let Some(prior) =
                        replay_in_tx::<SettingsResult>(&mut *connection, &key, &hash, &scope)
                            .await?
                    {
                        return Ok(prior);
                    }
                    let version_ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_SETTINGS_VERSION})"
                    )))
                    .bind(&company)
                    .bind(input.expected_version)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !version_ok {
                        return Err(biz(people_changed(
                            "Refresh the lifecycle settings before saving.",
                        )));
                    }
                    let assignee_ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_IT_ASSIGNEE})"
                    )))
                    .bind(&input.it_assignee_id)
                    .bind(&company)
                    .bind(&input.it_assignee_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !assignee_ok {
                        return Err(biz(people_changed(
                            "Choose an active Company directory administrator as the IT assignee.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_SETTINGS_UPSERT))
                        .bind(&company)
                        .bind(result.version)
                        .bind(settings_input_json(&input))
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_SETTINGS_REASSIGN))
                        .bind(&input.it_assignee_id)
                        .bind(&company)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &key,
                        OP_SETTINGS,
                        "people_lifecycle_settings",
                        "people-lifecycle-settings",
                        &company,
                        result.version,
                        &result,
                        "saved",
                        &hash,
                        now_ms,
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_rehire<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        input: &'a RehireInput,
        key: &'a str,
        plan: &'a RehirePlan,
        org_snapshot: &'a str,
        now_ms: i64,
    ) -> LifecycleFuture<'a, RehireResult> {
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        let plan = plan.clone();
        let snapshot = org_snapshot.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = rehire_hash(&actor, &input, &plan.result.id);
            let company = actor.company_id.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let plan = plan.clone();
                let snapshot = snapshot.clone();
                let hash = hash.clone();
                let company = company.clone();
                Box::pin(async move {
                    let scope = ReceiptScope {
                        operation: OP_REHIRE,
                        actor_id: &actor.user_id,
                        company_id: &actor.company_id,
                        record_id: &plan.result.id,
                    };
                    if let Some(prior) =
                        replay_in_tx::<RehireResult>(&mut *connection, &key, &hash, &scope).await?
                    {
                        return Ok(prior);
                    }
                    let graph_ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_ORG_GRAPH})"
                    )))
                    .bind(&company)
                    .bind(&company)
                    .bind(&company)
                    .bind(&company)
                    .bind(&company)
                    .bind(&snapshot)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !graph_ok {
                        return Err(biz(people_changed(
                            "The Company organization changed. Refresh before rehiring.",
                        )));
                    }
                    let new_ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_NEW_ENGAGEMENT})"
                    )))
                    .bind(&company)
                    .bind(&input.person_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !new_ok {
                        return Err(biz(people_changed(
                            "This person already has a current engagement.",
                        )));
                    }
                    let branch = plan
                        .position
                        .branch_id
                        .as_deref()
                        .or(plan.old.branch_id.as_deref());
                    let department = plan
                        .position
                        .department_id
                        .as_deref()
                        .or(plan.old.department_id.as_deref());
                    sqlx::query(sqlx::AssertSqlSafe(SQL_REHIRE_INSERT))
                        .bind(&plan.result.id)
                        .bind(&input.person_id)
                        .bind(&company)
                        .bind(branch)
                        .bind(department)
                        .bind(&input.position_id)
                        .bind(&plan.position.level_id)
                        .bind(&plan.old.worker_type)
                        .bind(&plan.old.employment_type)
                        .bind(&input.start_date)
                        .bind(&plan.position.title)
                        .bind(&plan.old.currency)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_REHIRE_PERSON))
                        .bind(now_ms)
                        .bind(&company)
                        .bind(&input.person_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &key,
                        OP_REHIRE,
                        "people_lifecycle_rehire",
                        "people-lifecycle-rehire",
                        &plan.result.id,
                        1,
                        &plan.result,
                        "onboarding",
                        &hash,
                        now_ms,
                    )
                    .await?;
                    Ok(plan.result.clone())
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_cancel<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        case_id: &'a str,
        expected_version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> LifecycleFuture<'a, CancelResult> {
        let actor = actor.clone();
        let case_id = case_id.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = cancel_hash(&actor, &case_id, expected_version);
            let result = CancelResult {
                id: case_id.clone(),
                status: "cancelled".to_owned(),
            };
            let company = actor.company_id.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let case_id = case_id.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                let company = company.clone();
                Box::pin(async move {
                    let scope = ReceiptScope {
                        operation: OP_CANCEL,
                        actor_id: &actor.user_id,
                        company_id: &actor.company_id,
                        record_id: &case_id,
                    };
                    if let Some(prior) =
                        replay_in_tx::<CancelResult>(&mut *connection, &key, &hash, &scope).await?
                    {
                        return Ok(prior);
                    }
                    let open_ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_OPEN_CASE})"
                    )))
                    .bind(&case_id)
                    .bind(&company)
                    .bind(expected_version)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !open_ok {
                        return Err(biz(err(
                            FailureKind::Conflict,
                            "ALREADY_EFFECTIVE",
                            "This change has taken effect. Request new access to restore it.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_CANCEL_CASE))
                        .bind(now_ms)
                        .bind(&case_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_CANCEL_CUTOFF))
                        .bind(now_ms)
                        .bind(&case_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_CANCEL_REVOKE))
                        .bind(now_ms)
                        .bind(&case_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_CANCEL_FAIL_REVIEW))
                        .bind(&case_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_CANCEL_TASKS))
                        .bind(&case_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &key,
                        OP_CANCEL,
                        "people_lifecycle_case",
                        "people-lifecycle-cancel",
                        &case_id,
                        expected_version + 1,
                        &result,
                        "cancelled",
                        &hash,
                        now_ms,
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

#[allow(clippy::too_many_arguments)]
async fn insert_ledger<T: serde::Serialize>(
    connection: &mut sqlx::PgConnection,
    actor: &LifecycleActor,
    key: &str,
    operation: &str,
    record_type: &str,
    audit_stem: &str,
    record_id: &str,
    version: i64,
    result: &T,
    state: &str,
    hash: &str,
    now_ms: i64,
) -> Result<(), TxError> {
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
    use sha2::{Digest, Sha256};

    #[test]
    fn statements_keep_retained_shape() {
        assert!(SQL_OLD.ends_with("p.merged_into_id IS NULL"));
        assert!(SQL_POSITION.contains("active=1"));
        assert!(SQL_SETTINGS_UPSERT.contains("ON CONFLICT(company_id)"));
        assert!(SQL_REHIRE_INSERT.contains("'onboarding'"));
        assert!(SQL_REHIRE_INSERT.ends_with("$15)"));
        assert!(GUARD_OPEN_CASE.contains("status NOT IN ('completed','cancelled')"));
        assert!(GUARD_ORG_GRAPH.contains("jsonb_build_object"));
        assert!(SQL_CANCEL_REVOKE.contains("revoked_at=$1"));
        assert_eq!(ALL_STATEMENTS.len(), 19);
        assert!(ALL_STATEMENTS.iter().all(|sql| !sql.contains('?')));
    }

    #[test]
    fn statement_digests_are_pinned() {
        let digest = |sql: &str| {
            Sha256::digest(sql.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(
            digest(SQL_SETTINGS_UPSERT),
            "f07026d90fd4988072533113b398724439271f34cc1c08f34a7c9ec919fe240b"
        );
        assert_eq!(
            digest(SQL_REHIRE_INSERT),
            "36e9a7559ed8d707a33004c590979e6ac75516fc1cf6b4d6bdc9b2c672fe7513"
        );
        assert_eq!(
            digest(SQL_CANCEL_REVOKE),
            "7fa9dee4c96bc76347c86795fe5c5f1f12054667f14bf45e856a6789946f597a"
        );
        assert_eq!(
            digest(SQL_OLD),
            "7ce0d8ce93e8b26c1882cf49b50053925497fd4a9526e9571505185a791511c4"
        );
    }

    fn stored(op: &str, actor: &str, record: &str, company: Option<&str>) -> StoredReceipt {
        StoredReceipt {
            hash: "h".to_owned(),
            operation: op.to_owned(),
            actor_id: actor.to_owned(),
            record_id: record.to_owned(),
            company_id: company.map(ToOwned::to_owned),
        }
    }

    fn full_scope<'a>(actor: &'a LifecycleActor, record: &'a str, op: &'a str) -> ReceiptScope<'a> {
        ReceiptScope {
            operation: op,
            actor_id: &actor.user_id,
            company_id: &actor.company_id,
            record_id: record,
        }
    }

    #[test]
    fn replay_result_round_trips() {
        let raw = serde_json::to_string(&SettingsResult { version: 3 }).unwrap();
        let actor = LifecycleActor {
            company_id: "acme-co".to_owned(),
            user_id: "user-1".to_owned(),
            assignment_id: "asg-1".to_owned(),
            ..LifecycleActor::default()
        };
        let mine = stored(OP_SETTINGS, "user-1", "acme-co", Some("acme-co"));
        let scope = full_scope(&actor, "acme-co", OP_SETTINGS);
        let back: SettingsResult =
            prior_result(&mine, Some(raw.clone()), "h", &scope).unwrap();
        assert_eq!(back.version, 3);
        let mut other_hash = stored(OP_SETTINGS, "user-1", "acme-co", Some("acme-co"));
        other_hash.hash = "x".to_owned();
        assert_eq!(
            prior_result::<SettingsResult>(&other_hash, Some(raw), "h", &scope)
                .unwrap_err()
                .code,
            "IDEMPOTENCY_CONFLICT"
        );
    }

    #[test]
    fn replay_context_mismatch_conflicts_even_when_hash_matches() {
        let raw = serde_json::to_string(&SettingsResult { version: 3 }).unwrap();
        let actor = LifecycleActor {
            company_id: "acme-co".to_owned(),
            user_id: "user-1".to_owned(),
            assignment_id: "asg-1".to_owned(),
            ..LifecycleActor::default()
        };
        let scope = full_scope(&actor, "acme-co", OP_SETTINGS);
        for prior in [
            stored(OP_SETTINGS, "user-2", "acme-co", Some("acme-co")),
            stored(OP_SETTINGS, "user-1", "acme-co", Some("other-co")),
            stored(OP_SETTINGS, "user-1", "other-rec", Some("acme-co")),
            stored(OP_CANCEL, "user-1", "acme-co", Some("acme-co")),
            stored(OP_SETTINGS, "user-1", "acme-co", None),
        ] {
            assert_eq!(
                prior_result::<SettingsResult>(&prior, Some(raw.clone()), "h", &scope)
                    .unwrap_err()
                    .code,
                "IDEMPOTENCY_CONFLICT"
            );
        }
        assert_eq!(
            receipt_company(Some("{\"companyId\":\"acme-co\"}")).as_deref(),
            Some("acme-co")
        );
        assert_eq!(receipt_company(Some("not-json")), None);
        assert_eq!(receipt_company(None), None);
    }

    #[test]
    fn scoped_replay_exact_retry_and_wrong_or_missing_scope() {
        let actor = LifecycleActor {
            company_id: "acme-co".to_owned(),
            user_id: "user-1".to_owned(),
            assignment_id: "asg-1".to_owned(),
            ..LifecycleActor::default()
        };
        let cancel_raw = serde_json::to_string(&CancelResult {
            id: "case-1".to_owned(),
            status: "cancelled".to_owned(),
        })
        .unwrap();
        let cancel = stored(OP_CANCEL, "user-1", "case-1", Some("acme-co"));
        let cancel_scope = full_scope(&actor, "case-1", OP_CANCEL);
        assert_eq!(
            prior_result::<CancelResult>(&cancel, Some(cancel_raw.clone()), "h", &cancel_scope)
                .unwrap()
                .id,
            "case-1"
        );
        let wrong_record = full_scope(&actor, "case-2", OP_CANCEL);
        assert_eq!(
            prior_result::<CancelResult>(&cancel, Some(cancel_raw), "h", &wrong_record)
                .unwrap_err()
                .code,
            "IDEMPOTENCY_CONFLICT"
        );
        let rehire_raw = serde_json::to_string(&RehireResult {
            id: "eng-rehire-k1".to_owned(),
            person_id: "person-1".to_owned(),
            status: "onboarding".to_owned(),
        })
        .unwrap();
        let rehire = stored(OP_REHIRE, "user-1", "eng-rehire-k1", Some("acme-co"));
        let rehire_scope = full_scope(&actor, "eng-rehire-k1", OP_REHIRE);
        assert_eq!(
            prior_result::<RehireResult>(&rehire, Some(rehire_raw.clone()), "h", &rehire_scope)
                .unwrap()
                .id,
            "eng-rehire-k1"
        );
        let missing_company = stored(OP_REHIRE, "user-1", "eng-rehire-k1", None);
        assert_eq!(
            prior_result::<RehireResult>(&missing_company, Some(rehire_raw), "h", &rehire_scope)
                .unwrap_err()
                .code,
            "IDEMPOTENCY_CONFLICT"
        );
        let wrong_actor = LifecycleActor {
            user_id: "user-2".to_owned(),
            ..actor.clone()
        };
        let wrong_scope = full_scope(&wrong_actor, "eng-rehire-k1", OP_REHIRE);
        let rehire_retry = serde_json::to_string(&RehireResult {
            id: "eng-rehire-k1".to_owned(),
            person_id: "person-1".to_owned(),
            status: "onboarding".to_owned(),
        })
        .unwrap();
        assert_eq!(
            prior_result::<RehireResult>(&rehire, Some(rehire_retry), "h", &wrong_scope)
                .unwrap_err()
                .code,
            "IDEMPOTENCY_CONFLICT"
        );
    }
}
