//! sqlx execution for the account-mapping / cost-assignment
//! writes: owner reads (active pay group, chart currency, mapping
//! accounts, mapping/cost-assignment rows, `?` renumbered to `$n`)
//! and one-transaction staged commits (cost-assignment version
//! guard + verify stmts incl. the cost-repair `set_config`;
//! mapping-review guard + supersede/approve stmts), each closing
//! with the workflow ledger like the landed lifecycle slice.

use super::application::{MappingFuture, MappingReads, MappingUnit, key_invalid};
use super::domain::{
    AccountRow, ApproveResult, AssignmentRow, ChartRow, GroupRow, MappingActor, MappingRow,
    OP_APPROVE, OP_SAVE, OP_VERIFY, SaveInput, SaveResult, VerifyInput, VerifyResult,
    expected_version_json, save_input_json, unavailable, valid_id, verify_input_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

/// `people_payroll_rd_payroll_active_pay_group`.
pub const SQL_GROUP: &str =
    "SELECT id,currency FROM hr_pay_groups WHERE id=$1 AND company_id=$2 AND status='active'";
/// `finance_rd_payroll_chart_base_currency`.
pub const SQL_CHART: &str =
    "SELECT id,base_currency FROM finance_charts WHERE id=$1 AND company_id=$2 AND status='active'";
/// `finance_rd_payroll_mapping_accounts` (ids bound as JSON text).
pub const SQL_ACCOUNTS: &str = "SELECT id,currency,category FROM finance_accounts WHERE company_id=$1 AND chart_id=$2 AND status='active' AND id IN (SELECT jsonb_array_elements_text($3::jsonb))";
/// `people_payroll_rd_payroll_account_mapping_row`.
pub const SQL_MAPPING_ROW: &str = "SELECT id,pay_group_id,created_by,status,version FROM hr_payroll_account_mappings WHERE id=$1 AND company_id=$2";
/// `people_payroll_rd_payroll_cost_assignment_detail`.
pub const SQL_ASSIGNMENT: &str = "SELECT a.id,a.engagement_id,a.effective_from,a.effective_to,a.branch_id,a.department_id,a.evidence_status,a.source,a.version,e.start_date,e.branch_id current_branch_id,e.department_id current_department_id FROM hr_payroll_cost_assignments a JOIN hr_engagements e ON e.id=a.engagement_id AND e.company_id=a.company_id WHERE a.id=$1 AND a.company_id=$2 AND a.status='active'";
/// `people_payroll_rd_payroll_cost_history`.
pub const SQL_HISTORY: &str =
    "SELECT 1 FROM staff_organization_history WHERE engagement_id=$1 AND company_id=$2 LIMIT 1";
/// Workflow replay read.
pub const SQL_REPLAY: &str = "SELECT request_hash,result_json,operation,actor_id,authority_json::text AS authority_json FROM command_receipts WHERE command_id=$1";
/// Guard `pp_guard_cost_assignment_version`.
pub const GUARD_COST_VERSION: &str = "EXISTS(SELECT 1 FROM hr_payroll_cost_assignments a JOIN hr_engagements e ON e.id=a.engagement_id AND e.company_id=a.company_id WHERE a.id=$1 AND a.company_id=$2 AND a.status='active' AND a.evidence_status='legacy_unverified' AND a.source='migration' AND a.version=$3 AND a.branch_id IS NOT DISTINCT FROM e.branch_id AND a.department_id IS NOT DISTINCT FROM e.department_id AND NOT EXISTS(SELECT 1 FROM staff_organization_history h WHERE h.engagement_id=a.engagement_id AND h.company_id=a.company_id))";
/// Guard `pc_payroll_mapping_review` (identity-access control read).
pub const GUARD_MAPPING_REVIEW: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\", \"company_id\", \"pay_group_id\", \"chart_id\", \"accounts_json\", \"status\", \"version\", \"created_by\", \"approved_by\", \"created_at\", \"updated_at\" FROM hr_payroll_account_mappings) hr_payroll_account_mappings WHERE id=$1 AND company_id=$2 AND status='draft' AND version=$3 AND NOT iam_same_person(created_by,$4,company_id))";
/// `people_payroll_stmt_1` cost-assignment verify update.
pub const SQL_VERIFY_ASSIGN: &str = "UPDATE hr_payroll_cost_assignments SET evidence_status='verified',source='hr_attestation',version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4";
/// `people_payroll_stmt_2` verification insert.
pub const SQL_VERIFY_INSERT: &str = "INSERT INTO hr_payroll_cost_assignment_verifications(id,company_id,assignment_id,verified_by,evidence_ref,previous_version,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)";
/// `people_payroll_stmt_46` cost-repair session flag.
pub const SQL_COST_REPAIR: &str = "SELECT set_config('erpx.payroll_cost_repair',$1,true)";
/// `people_payroll_stmt_3` approved-time cost backfill.
pub const SQL_REPAIR_TIME: &str = "UPDATE hr_time_entries t SET cost_assignment_id=a.id,cost_branch_id=a.branch_id,cost_department_id=a.department_id,version=t.version+1,updated_at=$1 FROM hr_payroll_cost_assignments a WHERE a.id=$2 AND a.company_id=$3 AND t.engagement_id=a.engagement_id AND t.status='approved' AND t.work_date>=a.effective_from AND (a.effective_to IS NULL OR t.work_date<=a.effective_to) AND t.cost_assignment_id IS NULL";
/// `people_payroll_stmt_27` mapping draft insert.
pub const SQL_SAVE: &str = "INSERT INTO hr_payroll_account_mappings(id,company_id,pay_group_id,chart_id,accounts_json,status,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,'draft',$6,$7,$8)";
/// `people_payroll_stmt_28` approved-mapping supersede.
pub const SQL_SUPERSEDE: &str = "UPDATE hr_payroll_account_mappings SET status='superseded',version=version+1,updated_at=$1 WHERE company_id=$2 AND pay_group_id=$3 AND status='approved'";
/// `people_payroll_stmt_29` mapping approve.
pub const SQL_APPROVE: &str = "UPDATE hr_payroll_account_mappings SET status='approved',approved_by=$1,version=version+1,updated_at=$2 WHERE id=$3";

pub const ALL_STATEMENTS: [&str; 15] = [
    SQL_GROUP,
    SQL_CHART,
    SQL_ACCOUNTS,
    SQL_MAPPING_ROW,
    SQL_ASSIGNMENT,
    SQL_HISTORY,
    SQL_REPLAY,
    GUARD_COST_VERSION,
    GUARD_MAPPING_REVIEW,
    SQL_VERIFY_ASSIGN,
    SQL_VERIFY_INSERT,
    SQL_COST_REPAIR,
    SQL_SAVE,
    SQL_SUPERSEDE,
    SQL_APPROVE,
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

fn context_bound(
    operation: &str,
    actor_id: &str,
    authority_json: &str,
    expected_operation: &str,
    expected_actor: &str,
    expected_company: &str,
) -> bool {
    if operation != expected_operation || actor_id != expected_actor {
        return false;
    }
    serde_json::from_str::<serde_json::Value>(authority_json)
        .ok()
        .and_then(|value| {
            value
                .get("companyId")
                .and_then(serde_json::Value::as_str)
                .map(|company| company == expected_company)
        })
        .unwrap_or(false)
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

/// One Pg store implementing the mapping reads and write units.
pub struct PgAccountMappings {
    pool: DatabasePool,
}

impl PgAccountMappings {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

impl MappingReads for PgAccountMappings {
    fn active_pay_group<'a>(
        &'a self,
        company_id: &'a str,
        pay_group_id: &'a str,
    ) -> MappingFuture<'a, Option<GroupRow>> {
        let company_id = company_id.to_owned();
        let pay_group_id = pay_group_id.to_owned();
        Box::pin(async move {
            if !valid_id(&pay_group_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_GROUP))
                .bind(&pay_group_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(GroupRow {
                    id: text(row, "id")?,
                    currency: text(row, "currency")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn chart_base_currency<'a>(
        &'a self,
        company_id: &'a str,
        chart_id: &'a str,
    ) -> MappingFuture<'a, Option<ChartRow>> {
        let company_id = company_id.to_owned();
        let chart_id = chart_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_CHART))
                .bind(&chart_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(ChartRow {
                    base_currency: text(row, "base_currency")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn mapping_accounts<'a>(
        &'a self,
        company_id: &'a str,
        chart_id: &'a str,
        ids: &'a [String],
    ) -> MappingFuture<'a, Vec<AccountRow>> {
        let company_id = company_id.to_owned();
        let chart_id = chart_id.to_owned();
        let ids = ids.to_vec();
        Box::pin(async move {
            let packed = serde_json::to_string(&ids).map_err(|_| unavailable())?;
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_ACCOUNTS))
                .bind(&company_id)
                .bind(&chart_id)
                .bind(&packed)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(AccountRow {
                    id: text(row, "id")?,
                    currency: text(row, "currency")?,
                    category: text(row, "category")?,
                });
            }
            Ok(out)
        })
    }

    fn mapping_row<'a>(
        &'a self,
        company_id: &'a str,
        mapping_id: &'a str,
    ) -> MappingFuture<'a, Option<MappingRow>> {
        let company_id = company_id.to_owned();
        let mapping_id = mapping_id.to_owned();
        Box::pin(async move {
            if !valid_id(&mapping_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_MAPPING_ROW))
                .bind(&mapping_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(MappingRow {
                    pay_group_id: text(row, "pay_group_id")?,
                    created_by: text(row, "created_by")?,
                    status: text(row, "status")?,
                    version: integer(row, "version")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn cost_assignment<'a>(
        &'a self,
        company_id: &'a str,
        assignment_id: &'a str,
    ) -> MappingFuture<'a, Option<AssignmentRow>> {
        let company_id = company_id.to_owned();
        let assignment_id = assignment_id.to_owned();
        Box::pin(async move {
            if !valid_id(&assignment_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_ASSIGNMENT))
                .bind(&assignment_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(AssignmentRow {
                    engagement_id: text(row, "engagement_id")?,
                    branch_id: optional_text(row, "branch_id")?,
                    department_id: optional_text(row, "department_id")?,
                    evidence_status: text(row, "evidence_status")?,
                    source: text(row, "source")?,
                    version: integer(row, "version")?,
                    current_branch_id: optional_text(row, "current_branch_id")?,
                    current_department_id: optional_text(row, "current_department_id")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn cost_history_exists<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> MappingFuture<'a, bool> {
        let company_id = company_id.to_owned();
        let engagement_id = engagement_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_HISTORY))
                .bind(&engagement_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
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
    if !super::domain::valid_commit_key(key) {
        return Err(key_invalid());
    }
    Ok(())
}

async fn replay_in_tx<T: serde::de::DeserializeOwned>(
    connection: &mut sqlx::PgConnection,
    key: &str,
    hash: &str,
    operation: &str,
    actor_id: &str,
    company_id: &str,
) -> Result<Option<T>, TxError> {
    let prior = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    match &prior {
        Some(row) => {
            let stored_operation: String = row
                .try_get("operation")
                .map_err(|_| biz(unavailable()))?;
            let stored_actor: String = row
                .try_get("actor_id")
                .map_err(|_| biz(unavailable()))?;
            let authority: Option<String> = row
                .try_get("authority_json")
                .map_err(|_| biz(unavailable()))?;
            if !context_bound(
                &stored_operation,
                &stored_actor,
                authority.as_deref().unwrap_or_default(),
                operation,
                actor_id,
                company_id,
            ) {
                return Err(biz(conflict()));
            }
            let stored: String = row
                .try_get("request_hash")
                .map_err(|_| biz(unavailable()))?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| biz(unavailable()))?;
            Ok(Some(prior_result(&stored, raw, hash).map_err(biz)?))
        }
        None => Ok(None),
    }
}

async fn replay_pool<T: serde::de::DeserializeOwned>(
    pool: &DatabasePool,
    key: &str,
    hash: &str,
    operation: &str,
) -> Result<Option<T>, BusinessError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    match &row {
        Some(row) => {
            let stored_operation: String =
                row.try_get("operation").map_err(|_| unavailable())?;
            if stored_operation != operation {
                return Err(conflict());
            }
            let stored: String = row.try_get("request_hash").map_err(|_| unavailable())?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
            Ok(Some(prior_result(&stored, raw, hash)?))
        }
        None => Ok(None),
    }
}

impl MappingUnit for PgAccountMappings {
    fn replay_save<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> MappingFuture<'a, Option<SaveResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move { replay_pool(&self.pool, &key, &hash, OP_SAVE).await })
    }

    fn replay_verify<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> MappingFuture<'a, Option<VerifyResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move { replay_pool(&self.pool, &key, &hash, OP_VERIFY).await })
    }

    fn replay_approve<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> MappingFuture<'a, Option<ApproveResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move { replay_pool(&self.pool, &key, &hash, OP_APPROVE).await })
    }

    fn commit_save<'a>(
        &'a self,
        actor: &'a MappingActor,
        pay_group_id: &'a str,
        input: &'a SaveInput,
        key: &'a str,
        now_ms: i64,
    ) -> MappingFuture<'a, SaveResult> {
        let actor = actor.clone();
        let pay_group_id = pay_group_id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let id = format!("payroll-mapping-{key}");
            let hash = super::domain::request_hash(&actor, OP_SAVE, &id, &save_input_json(&input));
            let result = SaveResult {
                id: id.clone(),
                pay_group_id: pay_group_id.clone(),
                status: "draft".to_owned(),
                version: 1,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<SaveResult>(
                            &mut *connection,
                            &key,
                            &hash,
                            OP_SAVE,
                            &actor.user_id,
                            &actor.company_id,
                        )
                        .await?
                    {
                        return Ok(prior);
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_SAVE))
                        .bind(&result.id)
                        .bind(&actor.company_id)
                        .bind(&result.pay_group_id)
                        .bind(&input.chart_id)
                        .bind(save_input_json(&input))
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
                            operation: OP_SAVE,
                            record_type: "hr_payroll_account_mappings",
                            audit_stem: "people-payroll-mapping",
                            record_id: &result.id,
                            version: result.version,
                            result: &result,
                            state: "draft",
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

    fn commit_verify<'a>(
        &'a self,
        actor: &'a MappingActor,
        assignment_id: &'a str,
        input: &'a VerifyInput,
        key: &'a str,
        now_ms: i64,
    ) -> MappingFuture<'a, VerifyResult> {
        let actor = actor.clone();
        let assignment_id = assignment_id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = super::domain::request_hash(
                &actor,
                OP_VERIFY,
                &assignment_id,
                &verify_input_json(&input),
            );
            let result = VerifyResult {
                id: assignment_id.clone(),
                status: "verified".to_owned(),
                version: input.expected_version + 1,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let assignment_id = assignment_id.clone();
                let input = input.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<VerifyResult>(
                            &mut *connection,
                            &key,
                            &hash,
                            OP_VERIFY,
                            &actor.user_id,
                            &actor.company_id,
                        )
                        .await?
                    {
                        return Ok(prior);
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_COST_VERSION})"
                    )))
                    .bind(&assignment_id)
                    .bind(&actor.company_id)
                    .bind(input.expected_version)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(err(
                            FailureKind::Conflict,
                            "PAYROLL_COST_ASSIGNMENT_CHANGED",
                            "Only an unchanged imported interval can be verified here.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_VERIFY_ASSIGN))
                        .bind(now_ms)
                        .bind(&assignment_id)
                        .bind(&actor.company_id)
                        .bind(input.expected_version)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_VERIFY_INSERT))
                        .bind(format!("cost-verification-{key}"))
                        .bind(&actor.company_id)
                        .bind(&assignment_id)
                        .bind(&actor.user_id)
                        .bind(&input.evidence_ref)
                        .bind(input.expected_version)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let _: String = sqlx::query_scalar(sqlx::AssertSqlSafe(SQL_COST_REPAIR))
                        .bind(&assignment_id)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_REPAIR_TIME))
                        .bind(now_ms)
                        .bind(&assignment_id)
                        .bind(&actor.company_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        Ledger {
                            key: &key,
                            operation: OP_VERIFY,
                            record_type: "hr_payroll_cost_assignments",
                            audit_stem: "people-cost-assignment",
                            record_id: &result.id,
                            version: result.version,
                            result: &result,
                            state: "verified",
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
        actor: &'a MappingActor,
        mapping_id: &'a str,
        row: &'a MappingRow,
        expected_version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> MappingFuture<'a, ApproveResult> {
        let actor = actor.clone();
        let mapping_id = mapping_id.to_owned();
        let row = row.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = super::domain::request_hash(
                &actor,
                OP_APPROVE,
                &mapping_id,
                &expected_version_json(expected_version),
            );
            let result = ApproveResult {
                id: mapping_id.clone(),
                status: "approved".to_owned(),
                version: expected_version + 1,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let mapping_id = mapping_id.clone();
                let row = row.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<ApproveResult>(
                            &mut *connection,
                            &key,
                            &hash,
                            OP_APPROVE,
                            &actor.user_id,
                            &actor.company_id,
                        )
                        .await?
                    {
                        return Ok(prior);
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_MAPPING_REVIEW})"
                    )))
                    .bind(&mapping_id)
                    .bind(&actor.company_id)
                    .bind(expected_version)
                    .bind(&actor.user_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(err(
                            FailureKind::Conflict,
                            "PAYROLL_MAPPING_CHANGED",
                            "Refresh this mapping before approval.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_SUPERSEDE))
                        .bind(now_ms)
                        .bind(&actor.company_id)
                        .bind(&row.pay_group_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_APPROVE))
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(&mapping_id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        Ledger {
                            key: &key,
                            operation: OP_APPROVE,
                            record_type: "hr_payroll_account_mappings",
                            audit_stem: "people-payroll-mapping",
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
    actor: &MappingActor,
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
        "role": actor.role,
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
        assert!(SQL_SAVE.contains("'draft'"));
        assert!(SQL_SUPERSEDE.contains("status='superseded'"));
        assert!(GUARD_MAPPING_REVIEW.contains("iam_same_person"));
        assert!(SQL_COST_REPAIR.contains("set_config"));
        assert_eq!(ALL_STATEMENTS.len(), 15);
    }

    #[test]
    fn replay_context_binds_persisted_owner_before_decode() {
        let authority = r#"{"role":"finance","assignmentId":"asg-1","companyId":"co-1","branchId":null,"departmentId":null,"userId":"user-1"}"#;
        assert!(context_bound(
            OP_SAVE,
            "user-1",
            authority,
            OP_SAVE,
            "user-1",
            "co-1"
        ));
        assert!(!context_bound(
            OP_SAVE,
            "user-2",
            authority,
            OP_SAVE,
            "user-1",
            "co-1"
        ));
        assert!(!context_bound(
            OP_SAVE,
            "user-1",
            authority,
            OP_SAVE,
            "user-1",
            "co-2"
        ));
        assert!(!context_bound(
            OP_VERIFY,
            "user-1",
            authority,
            OP_SAVE,
            "user-1",
            "co-1"
        ));
        assert!(!context_bound(
            OP_SAVE, "user-1", "not-json", OP_SAVE, "user-1", "co-1"
        ));
        assert!(!context_bound(
            OP_SAVE, "user-1", "", OP_SAVE, "user-1", "co-1"
        ));
        assert!(SQL_REPLAY.contains("operation,actor_id,authority_json"));
        let prior: SaveResult = prior_result(
            "hash-1",
            Some(
                r#"{"id":"payroll-mapping-key-1","payGroupId":"group-1","status":"draft","version":1}"#
                    .to_owned(),
            ),
            "hash-1",
        )
        .unwrap();
        assert_eq!(prior.id, "payroll-mapping-key-1");
        assert!(prior_result::<SaveResult>("hash-0", Some("{}".to_owned()), "hash-1").is_err());
    }
}
