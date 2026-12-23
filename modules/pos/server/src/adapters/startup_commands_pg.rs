//! Production Pg [`StartupCommandPort`] for the seven POS startup
//! writes behind `POST .../pos/startup/{action}`.
//!
//! Owner-local mirrors of the retained TS wrappers on one
//! serializable Holding unit each, in TS order: write leases
//! (package settlement, receipt/writer SHARE ROW EXCLUSIVE fences,
//! Commerce/POS/Inventory/Finance read-share group, queued +
//! scheduled locks, purchase fence tail), Finance queued authority
//! (or Stock authority for masters), receipt probe, enforced
//! purchase checks, `contextKey` verification against the same
//! derivations as [`super::startup_reads_pg`], owner INSERT +
//! workflow receipt (fingerprint over the whole parsed request, as
//! `replayCommand` recomputes), created-reference and unchanged
//! readbacks, deferred-constraint flush (`SET CONSTRAINTS`
//! immediate/deferred/immediate), final authority/source drift
//! rechecks, final purchase checks.
//!
//! Recorded divergences from the TS wrappers (sibling Rust writer
//! precedent): the Commercial purchase-boundary assertion rows
//! (`primePurchaseBoundary` before/after guards) are not written —
//! capability verdicts are enforced by the same read/check
//! predicates the migrated Finance/Commerce writers use.
//! `products` creation fails closed before its INSERT: it needs
//! the Finance product-money snapshot quote (FX conversion) which
//! has no POS-local mirror yet. See the lane report.
use crate::adapters::native_pos_lock_sql::{STARTUP_SOURCES, lock_plan};
use crate::adapters::startup_backend::{StartupCommandPort, StartupPortFuture};
use crate::adapters::startup_port_facts::{
    COMMERCE_POSTING_SHARE_SQL, FINANCE_POSTING_READ_SQL, FinanceFactsMode, FinanceStartupFacts,
    FinanceStartupFactsPort,
    INVENTORY_POSTING_SHARE_SQL, QUEUED_IDENTITY_SHARE_SQL, QUEUED_ORG_SHARE_SQL,
    QUEUED_PEOPLE_SHARE_SQL, SCHEDULED_RELEASE_SQL, SCHEDULED_ROLLOUT_SQL,
    check_purchased_capability, commerce_sources, document_state, finance_commerce_mapping,
    finance_facts_mode, finance_retained, inventory_stock_state, pos_source_state,
    require_queued_permission,
};
use crate::adapters::startup_reads_pg::{
    PrereqContext, References, commerce_authority_image, current_configuration,
    finance_authority_image, json_authority, load_references, prereq_context_key,
    require_finance_authority,
};
use crate::adapters::startup_workspace_facts::{
    EFFECTIVE_SALES_DEFAULTS_SQL, EFFECTIVE_SETTINGS_IMAGE_SQL, finance_master_source,
    organization_nodes,
};
use crate::application::startup_workspace::{CAPABILITIES, StartupWorkspaceActor};
use crate::domain::startup::PostingConfiguration;
use crate::domain::startup_commands::{
    AccountCategory, AccountInput, AccountResult, ChartInput, ChartResult, ControlKind,
    MappingInput, PeriodInput, PeriodResult, ProductInput, RateInput, RateResult, StartupAction,
    StartupCommand, StartupCommandResult, WarehouseInput,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

pub const SETTLEMENT_SQL: &str = "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE";
pub const RECEIPTS_SRE_SQL: &str = "LOCK TABLE command_receipts IN SHARE ROW EXCLUSIVE MODE";
pub const CHART_WRITER_SQL: &str = "LOCK TABLE finance_charts IN SHARE ROW EXCLUSIVE MODE";
pub const ACCOUNT_WRITER_SQL: &str = "LOCK TABLE finance_accounts IN SHARE ROW EXCLUSIVE MODE";
pub const PERIOD_WRITER_SQL: &str = "LOCK TABLE finance_periods IN SHARE ROW EXCLUSIVE MODE";
pub const RATE_WRITER_SQL: &str = "LOCK TABLE company_fx_rates IN SHARE ROW EXCLUSIVE MODE";
pub const SETTINGS_WRITER_SQL: &str = "LOCK TABLE commerce_settings IN SHARE ROW EXCLUSIVE MODE";
pub const SETTINGS_SHARE_SQL: &str = "LOCK TABLE commerce_settings IN SHARE MODE";
pub const PRODUCT_WAREHOUSE_WRITER_SQL: &str =
    "LOCK TABLE commerce_products,commerce_warehouses IN SHARE ROW EXCLUSIVE MODE";
pub const PRODUCT_DEFAULTS_SHARE_SQL: &str = "LOCK TABLE finance_charts,finance_accounts,finance_sales_defaults,company_money_settings,company_currency_scales,company_fx_rates IN SHARE MODE";
pub const PRODUCT_MONEY_SRE_SQL: &str =
    "LOCK TABLE money_transaction_snapshots IN SHARE ROW EXCLUSIVE MODE";
pub const PURCHASE_FENCE_SQL: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";
pub const PURCHASE_GRANT_IDS_SQL: &str = "SELECT package_id FROM company_package_grants WHERE company_id=$1 ORDER BY package_id FOR SHARE";
pub const BOOK_PROJECTION_IMMEDIATE_SQL: &str = "SET CONSTRAINTS finance_book_projection IMMEDIATE";
pub const BOOK_PROJECTION_DEFERRED_SQL: &str = "SET CONSTRAINTS finance_book_projection DEFERRED";
pub const ALL_CONSTRAINTS_IMMEDIATE_SQL: &str = "SET CONSTRAINTS ALL IMMEDIATE";
/// `commerce_rd_posting_receipt_record` binds `[key, operation, record, actor, company]`.
pub const COMMERCE_RECEIPT_RECORD_SQL: &str = "SELECT 1 FROM command_receipts WHERE command_id=$1 AND operation=$2 AND record_id=$3 AND actor_id=$4 AND authority_json::jsonb->>'companyId'=$5";
/// `commerce_rd_posting_receipt` binds `[key, operation, actor, company]`.
pub const COMMERCE_RECEIPT_SQL: &str = "SELECT 1 FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4";
/// `commerce_rd_master_product_source` binds `[id, company]`.
pub const PRODUCT_SOURCE_SQL: &str = "SELECT to_jsonb(master)::text source FROM commerce_products master WHERE id=$1 AND company_id=$2";
/// `commerce_rd_master_warehouse_source` binds `[id, company, branch, branch]`.
pub const WAREHOUSE_SOURCE_SQL: &str = "SELECT to_jsonb(master)::text source FROM commerce_warehouses master WHERE id=$1 AND company_id=$2 AND ($3::text IS NULL OR branch_id=$4)";
/// `commerce_rd_expense_receipt_image` binds `[key, operation, actor, record, company]`.
pub const RECEIPT_IMAGE_SQL: &str = "SELECT to_jsonb(r)::text image FROM command_receipts r WHERE r.command_id=$1 AND r.operation=$2 AND r.actor_id=$3 AND r.record_id=$4 AND r.authority_json::jsonb->>'companyId'=$5";
pub const REPLAY_RECEIPT_SQL: &str = "SELECT operation,actor_id,record_id,request_hash,result_json,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE command_id=$1 FOR UPDATE";
/// Company currency scale row (`finance_rd_money_scale` twin).
pub const CURRENCY_SCALE_SQL: &str =
    "SELECT scale::bigint FROM company_currency_scales WHERE company_id=$1 AND currency=$2";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STARTUP_UNAVAILABLE",
        "The native POS startup service is unavailable.",
    )
}

fn finance_write_unsupplied() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_FINANCE_WRITE_UNSUPPLIED",
        "The native POS startup service is unavailable.",
    )
}

fn finance_write_gate(mode: FinanceFactsMode) -> Result<(), BusinessError> {
    match mode {
        FinanceFactsMode::LegacySharedDb => Ok(()),
        FinanceFactsMode::Isolated => Err(finance_write_unsupplied()),
    }
}

fn require_legacy_finance_write() -> Result<(), BusinessError> {
    finance_write_gate(finance_facts_mode()?)
}

fn legacy_finance_lock(mode: FinanceFactsMode, sql: &'static str) -> Option<&'static str> {
    match mode {
        FinanceFactsMode::LegacySharedDb => Some(sql),
        FinanceFactsMode::Isolated => None,
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn changed() -> BusinessError {
    conflict(
        "POS_STARTUP_SOURCE_CHANGED",
        "The original POS mapping, master or price source changed before completion.",
    )
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn opt_str(value: &Option<String>) -> String {
    match value {
        Some(value) => json_str(value),
        None => "null".to_owned(),
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

fn sha256_hex(preimage: &str) -> String {
    let digest = Sha256::digest(preimage.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn in_production() -> bool {
    std::env::var("NODE_ENV").ok().as_deref() == Some("production")
}

async fn lock_all(c: &mut PgConnection, statements: &[&str]) -> Result<(), BusinessError> {
    for statement in statements {
        sqlx::query(sqlx::AssertSqlSafe(*statement))
            .execute(&mut *c)
            .await
            .map_err(|_| unavailable())?;
    }
    Ok(())
}

/// Read-share group + queued/scheduled locks (shared write/read tail).
async fn read_lock_group(c: &mut PgConnection) -> Result<(), BusinessError> {
    let pos = lock_plan(STARTUP_SOURCES).ok_or_else(unavailable)?;
    let mut statements = vec![
        COMMERCE_POSTING_SHARE_SQL,
        pos,
        INVENTORY_POSTING_SHARE_SQL,
    ];
    if let Some(finance) =
        legacy_finance_lock(finance_facts_mode()?, FINANCE_POSTING_READ_SQL)
    {
        statements.push(finance);
    }
    statements.extend([
        QUEUED_IDENTITY_SHARE_SQL,
        QUEUED_ORG_SHARE_SQL,
        QUEUED_PEOPLE_SHARE_SQL,
    ]);
    lock_all(c, &statements).await?;
    if in_production() {
        lock_all(c, &[SCHEDULED_ROLLOUT_SQL, SCHEDULED_RELEASE_SQL]).await?;
    }
    Ok(())
}

async fn purchase_tail(c: &mut PgConnection, company: &str) -> Result<(), BusinessError> {
    sqlx::query(PURCHASE_FENCE_SQL)
        .bind(format!("commercial.package:company:{company}"))
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    sqlx::query(PURCHASE_GRANT_IDS_SQL)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

/// Finance prerequisite write leases (`leases(db, company, kind)`).
async fn finance_write_leases(
    c: &mut PgConnection,
    company: &str,
    writer_sql: &str,
) -> Result<(), BusinessError> {
    lock_all(c, &[SETTLEMENT_SQL, RECEIPTS_SRE_SQL, writer_sql]).await?;
    read_lock_group(c).await?;
    purchase_tail(c, company).await
}

/// Commerce mapping write leases (`leases(db, company, true)`).
async fn mapping_write_leases(c: &mut PgConnection, company: &str) -> Result<(), BusinessError> {
    lock_all(c, &[SETTLEMENT_SQL, RECEIPTS_SRE_SQL, SETTINGS_WRITER_SQL]).await?;
    read_lock_group(c).await?;
    purchase_tail(c, company).await
}

/// Commerce master write leases (products/warehouses).
async fn master_write_leases(c: &mut PgConnection, company: &str) -> Result<(), BusinessError> {
    let mut statements = vec![
        SETTLEMENT_SQL,
        RECEIPTS_SRE_SQL,
        PRODUCT_WAREHOUSE_WRITER_SQL,
        SETTINGS_SHARE_SQL,
    ];
    if let Some(finance) =
        legacy_finance_lock(finance_facts_mode()?, PRODUCT_DEFAULTS_SHARE_SQL)
    {
        statements.push(finance);
    }
    statements.extend([
        PRODUCT_MONEY_SRE_SQL,
        QUEUED_IDENTITY_SHARE_SQL,
        QUEUED_ORG_SHARE_SQL,
        QUEUED_PEOPLE_SHARE_SQL,
    ]);
    lock_all(c, &statements).await?;
    if in_production() {
        lock_all(c, &[SCHEDULED_ROLLOUT_SQL, SCHEDULED_RELEASE_SQL]).await?;
    }
    purchase_tail(c, company).await
}

async fn flush_deferred(c: &mut PgConnection) -> Result<(), BusinessError> {
    lock_all(
        c,
        &[
            BOOK_PROJECTION_IMMEDIATE_SQL,
            BOOK_PROJECTION_DEFERRED_SQL,
            ALL_CONSTRAINTS_IMMEDIATE_SQL,
        ],
    )
    .await
}

async fn check_all_purchases(
    c: &mut PgConnection,
    company: &str,
    purpose: &str,
) -> Result<(), BusinessError> {
    for capability in CAPABILITIES {
        check_purchased_capability(c, company, capability, purpose).await?;
    }
    Ok(())
}

/// Workflow `fingerprint` over the whole parsed request (TS
/// `replayCommand` recomputes it from the wrapper request).
fn request_fingerprint(
    actor: &StartupWorkspaceActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    let preimage = format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{},\"authority\":{},\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        json_authority(&actor.authority),
        json_str(&actor.company_id),
        opt_str(&actor.branch_id),
        opt_str(&actor.department_id),
        json_str(operation),
        json_str(record_id),
        input_json,
    );
    sha256_hex(&preimage)
}

fn chart_request_json(context_key: &str, input: &ChartInput) -> String {
    format!(
        "{{\"expectedVersion\":0,\"contextKey\":{},\"input\":{{\"name\":{},\"baseCurrency\":{},\"accountingBasis\":{}}}}}",
        json_str(context_key),
        json_str(&input.name),
        json_str(&input.base_currency),
        json_str(&input.accounting_basis),
    )
}

fn account_request_json(context_key: &str, input: &AccountInput) -> String {
    let parent = match &input.parent_id {
        None => String::new(),
        Some(Some(value)) => format!(",\"parentId\":{}", json_str(value)),
        Some(None) => ",\"parentId\":null".to_owned(),
    };
    let currency = match &input.currency {
        None => String::new(),
        Some(value) => format!(",\"currency\":{}", json_str(value)),
    };
    format!(
        "{{\"expectedVersion\":0,\"contextKey\":{},\"input\":{{\"chartId\":{},\"code\":{},\"name\":{},\"category\":{}{}{},\"isControl\":{},\"controlKind\":{}}}}}",
        json_str(context_key),
        json_str(&input.chart_id),
        json_str(&input.code),
        json_str(&input.name),
        json_str(input.category.as_str()),
        parent,
        currency,
        input.is_control,
        json_str(input.control_kind.as_str()),
    )
}

fn period_request_json(context_key: &str, input: &PeriodInput) -> String {
    format!(
        "{{\"expectedVersion\":0,\"contextKey\":{},\"input\":{{\"name\":{},\"startDate\":{},\"endDate\":{}}}}}",
        json_str(context_key),
        json_str(&input.name),
        json_str(&input.start_date),
        json_str(&input.end_date),
    )
}

fn rate_request_json(context_key: &str, input: &RateInput) -> String {
    format!(
        "{{\"expectedVersion\":0,\"contextKey\":{},\"input\":{{\"currency\":{},\"effectiveDate\":{},\"currencyPerUsd\":{},\"note\":{}}}}}",
        json_str(context_key),
        json_str(&input.currency),
        json_str(&input.effective_date),
        json_str(&input.currency_per_usd),
        json_str(&input.note),
    )
}

/// TS `decimalUnits(value, 18)` equality form (BigInt at scale 18).
fn decimal_units_18(value: &str) -> Option<i128> {
    let text = value.trim();
    let (negative, rest) = match text.strip_prefix('-') {
        Some(stripped) => (true, stripped),
        None => (false, text),
    };
    let (whole, fraction) = match rest.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (rest, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.chars().count() > 18
    {
        return None;
    }
    let whole_units: i128 = whole.parse().ok()?;
    let mut padded = fraction.to_owned();
    while padded.chars().count() < 18 {
        padded.push('0');
    }
    let fraction_units: i128 = if padded.is_empty() {
        0
    } else {
        padded.parse().ok()?
    };
    let units = whole_units
        .checked_mul(10_i128.pow(18))?
        .checked_add(fraction_units)?;
    Some(if negative { -units } else { units })
}

/// Finance receipt probe (`finance_rd_posting_receipt_record`).
async fn finance_receipt_probe(
    c: &mut PgConnection,
    key: &str,
    operation: &str,
    actor: &StartupWorkspaceActor,
) -> Result<Option<String>, BusinessError> {
    let row = sqlx::query_scalar::<_, Option<String>>(
        "SELECT record_id FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4",
    )
    .bind(key)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    Ok(row.flatten())
}

struct ReceiptRow {
    operation: String,
    actor_id: String,
    record_id: String,
    company_id: Option<String>,
    request_hash: String,
    result_json: String,
}

async fn load_receipt(
    c: &mut PgConnection,
    key: &str,
) -> Result<Option<ReceiptRow>, BusinessError> {
    let row = sqlx::query(REPLAY_RECEIPT_SQL)
        .bind(key)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    row.map(|row| {
        Ok(ReceiptRow {
            operation: text(&row, "operation")?,
            actor_id: text(&row, "actor_id")?,
            record_id: text(&row, "record_id")?,
            company_id: row
                .try_get::<Option<String>, _>("company_id")
                .map_err(|_| unavailable())?,
            request_hash: text(&row, "request_hash")?,
            result_json: text(&row, "result_json")?,
        })
    })
    .transpose()
}

fn receipt_bound(
    row: &ReceiptRow,
    actor: &StartupWorkspaceActor,
    operation: &str,
    record_id: &str,
    expected_hash: &str,
) -> bool {
    row.operation == operation
        && row.actor_id == actor.user_id
        && row.record_id == record_id
        && row.company_id.as_deref() == Some(actor.company_id.as_str())
        && row.request_hash == expected_hash
}

/// Workflow replay: hash mismatch is a 409 conflict; no row is `None`.
async fn replay_result(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    key: &str,
    operation: &str,
    record_id: &str,
    request_json: &str,
) -> Result<Option<serde_json::Value>, BusinessError> {
    let Some(row) = load_receipt(c, key).await? else {
        return Ok(None);
    };
    let expected = request_fingerprint(actor, operation, record_id, request_json);
    if !receipt_bound(&row, actor, operation, record_id, &expected) {
        return Err(conflict(
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        ));
    }
    let value: serde_json::Value =
        serde_json::from_str(&row.result_json).map_err(|_| unavailable())?;
    Ok(Some(value))
}

fn authority_field(actor: &StartupWorkspaceActor, key: &str) -> serde_json::Value {
    actor
        .authority
        .as_ref()
        .and_then(|authority| authority.get(key))
        .cloned()
        .unwrap_or(serde_json::Value::Null)
}

struct FinanceReceipt<'a> {
    actor: &'a StartupWorkspaceActor,
    key: &'a str,
    operation: &'a str,
    request_hash: &'a str,
    record: &'a str,
    result: &'a serde_json::Value,
    version: i64,
    now: i64,
}

/// Finance receipt + audit + outbox rows (mirrors the migrated
/// `receipt()` writer in Finance `sales_invoice_create`).
async fn write_finance_receipt(
    c: &mut PgConnection,
    r: &FinanceReceipt<'_>,
) -> Result<(), BusinessError> {
    let FinanceReceipt {
        actor,
        key,
        operation,
        request_hash,
        record,
        result,
        version,
        now,
    } = *r;
    let iam = actor.iam.clone().unwrap_or(serde_json::Value::Null);
    let authority = serde_json::json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "iam": iam,
        "sessionId": authority_field(actor, "sessionId"),
        "revision": authority_field(actor, "revision"),
        "assignmentVersion": authority_field(actor, "assignmentVersion"),
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "scopeKind": "holding",
        "scopeNodeId": serde_json::Value::Null,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(key)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(request_hash)
    .bind(record)
    .bind(result.to_string())
    .bind(now)
    .bind(&authority)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    let record_type = operation.split('.').take(2).collect::<Vec<_>>().join("_");
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$9,$4,$7,$8)",
    )
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(operation)
    .bind(&record_type)
    .bind(record)
    .bind(now)
    .bind(&authority)
    .bind(version)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    let payload = serde_json::json!({
        "authority": serde_json::from_str::<serde_json::Value>(&authority)
            .unwrap_or(serde_json::Value::Null),
        "id": record,
        "state": result.get("status").or_else(|| result.get("state")).cloned().unwrap_or(serde_json::Value::Null),
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "version": version,
    });
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$7,$5,$6)",
    )
    .bind(key)
    .bind(operation)
    .bind(&record_type)
    .bind(record)
    .bind(payload.to_string())
    .bind(now)
    .bind(version)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

struct CommerceReceipt<'a> {
    key: &'a str,
    operation: &'a str,
    actor_id: &'a str,
    company: &'a str,
    request_hash: &'a str,
    record: &'a str,
    result: &'a serde_json::Value,
    now: i64,
}

/// Commerce receipt row (mirrors the Commerce Rust writers).
async fn write_commerce_receipt(
    c: &mut PgConnection,
    r: &CommerceReceipt<'_>,
) -> Result<(), BusinessError> {
    let CommerceReceipt {
        key,
        operation,
        actor_id,
        company,
        request_hash,
        record,
        result,
        now,
    } = *r;
    let authority = serde_json::json!({"companyId": company});
    let rows = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(actor_id)
    .bind(request_hash)
    .bind(record)
    .bind(result.to_string())
    .bind(authority)
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if rows != 1 {
        return Err(changed());
    }
    Ok(())
}

struct PrereqState {
    configured: bool,
    history: bool,
    chart_id: Option<String>,
    inventory_account_id: Option<String>,
    mapping_image: String,
    financial_image: String,
    document_image: String,
    stock_image: String,
    production_image: String,
    combined_image: String,
    unsupported: bool,
    state_json: String,
}

async fn compute_state(
    c: &mut PgConnection,
    company: &str,
    refs: &References,
) -> Result<PrereqState, BusinessError> {
    let mapping = finance_commerce_mapping(c, company).await?;
    let documents = document_state(c, company).await?;
    let production = pos_source_state(c, company).await?;
    let stock = inventory_stock_state(c, company).await?;
    let finance = finance_retained(c, company).await?;
    let configured = mapping.is_some();
    let history =
        documents.goods || production.economics || stock.economics || finance.history_invalid;
    let unsupported = mapping.as_ref().is_some_and(|row| {
        refs.charts
            .iter()
            .find(|chart| chart.id == row.chart_id)
            .map(|chart| chart.base_currency.clone())
            != Some(row.currency.clone())
    });
    let mapping_image = mapping
        .as_ref()
        .map(|row| row.image.clone())
        .unwrap_or_else(|| "null".to_owned());
    let combined_image = format!(
        "[{},{},{},{},{},{},{},{}]",
        mapping_image,
        json_str(&documents.image),
        json_str(&production.image),
        json_str(&stock.image),
        finance.expected_sales_defaults_json,
        finance.service_json,
        finance.history_invalid,
        json_str(&finance.retained_financial_image),
    );
    let chart_id = mapping.as_ref().map(|row| row.chart_id.clone());
    let inventory_account_id = mapping.as_ref().map(|row| row.inventory_account_id.clone());
    let state_json = format!(
        "{{\"configured\":{},\"history\":{},\"chartId\":{},\"inventoryAccountId\":{},\"mappingImage\":{},\"financialImage\":{},\"documentImage\":{},\"stockImage\":{},\"productionImage\":{},\"unsupportedExistingMapping\":{},\"image\":{}}}",
        configured,
        history,
        opt_str(&chart_id),
        opt_str(&inventory_account_id),
        json_str(&mapping_image),
        json_str(&finance.retained_financial_image),
        json_str(&documents.image),
        json_str(&stock.image),
        json_str(&production.image),
        unsupported,
        json_str(&combined_image),
    );
    Ok(PrereqState {
        configured,
        history,
        chart_id,
        inventory_account_id,
        mapping_image,
        financial_image: finance.retained_financial_image,
        document_image: documents.image,
        stock_image: stock.image,
        production_image: production.image,
        combined_image,
        unsupported,
        state_json,
    })
}

fn context_key_for(
    holding_id: &str,
    current: &StartupWorkspaceActor,
    refs: &References,
    state: &PrereqState,
) -> String {
    prereq_context_key(
        holding_id,
        current,
        &PrereqContext {
            refs_image: &refs.image,
            configured: state.configured,
            history: state.history,
            chart_id: state.chart_id.as_deref(),
            inventory_account_id: state.inventory_account_id.as_deref(),
            mapping_image: &state.mapping_image,
            financial_image: &state.financial_image,
            document_image: &state.document_image,
            stock_image: &state.stock_image,
            production_image: &state.production_image,
            combined_image: &state.combined_image,
            unsupported: state.unsupported,
        },
    )
}

fn v_str(value: &serde_json::Value, key: &str) -> Result<String, BusinessError> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

fn v_i64(value: &serde_json::Value, key: &str) -> Result<i64, BusinessError> {
    value
        .get(key)
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(unavailable)
}

fn source_of(row_source: &str) -> Result<serde_json::Value, BusinessError> {
    serde_json::from_str(row_source).map_err(|_| unavailable())
}

fn unchanged(before: &References, after: &References, kind: &str, created_id: &str) -> bool {
    let chart_sources = |refs: &References, skip: bool| -> Vec<String> {
        refs.charts
            .iter()
            .filter(|row| !(skip && row.id == created_id))
            .map(|row| row.source.clone())
            .collect()
    };
    let account_sources = |refs: &References, skip: bool| -> Vec<String> {
        refs.accounts
            .iter()
            .filter(|row| !(skip && row.id == created_id))
            .map(|row| row.source.clone())
            .collect()
    };
    let period_sources = |refs: &References, skip: bool| -> Vec<String> {
        refs.periods
            .iter()
            .filter(|row| !(skip && row.id == created_id))
            .map(|row| row.source.clone())
            .collect()
    };
    let rate_sources = |refs: &References, skip: bool| -> Vec<String> {
        refs.rates
            .iter()
            .filter(|row| !(skip && row.id == created_id))
            .map(|row| row.source.clone())
            .collect()
    };
    let money = |refs: &References| refs.money.clone();
    match kind {
        "chart" => {
            chart_sources(after, true) == chart_sources(before, false)
                && account_sources(after, false) == account_sources(before, false)
                && period_sources(after, false) == period_sources(before, false)
                && rate_sources(after, false) == rate_sources(before, false)
                && money(after) == money(before)
        }
        "account" => {
            chart_sources(after, false) == chart_sources(before, false)
                && account_sources(after, true) == account_sources(before, false)
                && period_sources(after, false) == period_sources(before, false)
                && rate_sources(after, false) == rate_sources(before, false)
                && money(after) == money(before)
        }
        "period" => {
            chart_sources(after, false) == chart_sources(before, false)
                && account_sources(after, false) == account_sources(before, false)
                && period_sources(after, true) == period_sources(before, false)
                && rate_sources(after, false) == rate_sources(before, false)
                && money(after) == money(before)
        }
        _ => {
            chart_sources(after, false) == chart_sources(before, false)
                && account_sources(after, false) == account_sources(before, false)
                && period_sources(after, false) == period_sources(before, false)
                && rate_sources(after, true) == rate_sources(before, false)
                && money(after) == money(before)
        }
    }
}

enum FinInput<'a> {
    Chart(&'a ChartInput),
    Account(&'a AccountInput),
    Period(&'a PeriodInput),
    Rate(&'a RateInput),
}

impl<'a> FinInput<'a> {
    fn kind(&self) -> &'static str {
        match self {
            Self::Chart(_) => "chart",
            Self::Account(_) => "account",
            Self::Period(_) => "period",
            Self::Rate(_) => "rate",
        }
    }

    fn result_id(&self, result: &StartupCommandResult) -> String {
        match result {
            StartupCommandResult::Chart(row) => row.id.clone(),
            StartupCommandResult::Account(row) => row.id.clone(),
            StartupCommandResult::Period(row) => row.id.clone(),
            StartupCommandResult::Rate(row) => row.id.clone(),
            _ => String::new(),
        }
    }
}

fn category_from(text: &str) -> Result<AccountCategory, BusinessError> {
    Ok(match text {
        "asset" => AccountCategory::Asset,
        "liability" => AccountCategory::Liability,
        "equity" => AccountCategory::Equity,
        "revenue" => AccountCategory::Revenue,
        "expense" => AccountCategory::Expense,
        "other_income" => AccountCategory::OtherIncome,
        "other_expense" => AccountCategory::OtherExpense,
        _ => return Err(unavailable()),
    })
}

fn control_from(text: &str) -> Result<ControlKind, BusinessError> {
    Ok(match text {
        "none" => ControlKind::None,
        "receivable" => ControlKind::Receivable,
        "payable" => ControlKind::Payable,
        "bank" => ControlKind::Bank,
        _ => return Err(unavailable()),
    })
}

fn parse_replay(
    kind: &str,
    value: &serde_json::Value,
) -> Result<StartupCommandResult, BusinessError> {
    Ok(match kind {
        "chart" => StartupCommandResult::Chart(ChartResult {
            id: v_str(value, "id")?,
            name: v_str(value, "name")?,
            base_currency: v_str(value, "baseCurrency")?,
            accounting_basis: v_str(value, "accountingBasis")?,
            company_id: v_str(value, "companyId")?,
            version: v_i64(value, "version")?,
        }),
        "account" => {
            let parent_id = match value.get("parentId") {
                None => None,
                Some(serde_json::Value::Null) => Some(None),
                Some(serde_json::Value::String(text)) => Some(Some(text.clone())),
                Some(_) => return Err(unavailable()),
            };
            StartupCommandResult::Account(AccountResult {
                id: v_str(value, "id")?,
                chart_id: v_str(value, "chartId")?,
                code: v_str(value, "code")?,
                name: v_str(value, "name")?,
                category: category_from(&v_str(value, "category")?)?,
                parent_id,
                currency: v_str(value, "currency")?,
                is_control: value
                    .get("isControl")
                    .and_then(serde_json::Value::as_bool)
                    .ok_or_else(unavailable)?,
                control_kind: control_from(&v_str(value, "controlKind")?)?,
                company_id: v_str(value, "companyId")?,
                version: v_i64(value, "version")?,
            })
        }
        "period" => StartupCommandResult::Period(PeriodResult {
            id: v_str(value, "id")?,
            name: v_str(value, "name")?,
            start_date: v_str(value, "startDate")?,
            end_date: v_str(value, "endDate")?,
            state: v_str(value, "state")?,
            company_id: v_str(value, "companyId")?,
            version: v_i64(value, "version")?,
        }),
        _ => StartupCommandResult::Rate(RateResult {
            id: v_str(value, "id")?,
            currency: v_str(value, "currency")?,
            effective_date: v_str(value, "effectiveDate")?,
            currency_per_usd: v_str(value, "currencyPerUsd")?,
            confirmed_at: v_i64(value, "confirmedAt")?,
        }),
    })
}

fn created_matches(
    refs: &References,
    input: &FinInput<'_>,
    id: &str,
    actor: &StartupWorkspaceActor,
) -> bool {
    let source = match input {
        FinInput::Chart(_) => refs
            .charts
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.source.as_str()),
        FinInput::Account(_) => refs
            .accounts
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.source.as_str()),
        FinInput::Period(_) => refs
            .periods
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.source.as_str()),
        FinInput::Rate(_) => refs
            .rates
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.source.as_str()),
    };
    let Some(source) = source.and_then(|text| source_of(text).ok()) else {
        return false;
    };
    let company_ok = source.get("company_id").and_then(serde_json::Value::as_str)
        == Some(actor.company_id.as_str());
    match input {
        FinInput::Chart(want) => {
            company_ok
                && source.get("created_by").and_then(serde_json::Value::as_str)
                    == Some(actor.user_id.as_str())
                && source.get("name").and_then(serde_json::Value::as_str)
                    == Some(want.name.as_str())
                && source
                    .get("base_currency")
                    .and_then(serde_json::Value::as_str)
                    == Some(want.base_currency.as_str())
                && source
                    .get("accounting_basis")
                    .and_then(serde_json::Value::as_str)
                    == Some(want.accounting_basis.as_str())
                && source.get("status").and_then(serde_json::Value::as_str) == Some("active")
                && source.get("version").and_then(serde_json::Value::as_i64) == Some(1)
        }
        FinInput::Account(want) => {
            let chart = refs.charts.iter().find(|row| row.id == want.chart_id);
            let Some(chart) = chart else { return false };
            let currency = want
                .currency
                .as_deref()
                .unwrap_or(chart.base_currency.as_str());
            let parent: Option<&str> = match &want.parent_id {
                None | Some(None) => None,
                Some(Some(value)) => Some(value.as_str()),
            };
            let is_control = i64::from(want.is_control || want.control_kind != ControlKind::None);
            company_ok
                && source.get("chart_id").and_then(serde_json::Value::as_str)
                    == Some(want.chart_id.as_str())
                && source.get("code").and_then(serde_json::Value::as_str)
                    == Some(want.code.as_str())
                && source.get("name").and_then(serde_json::Value::as_str)
                    == Some(want.name.as_str())
                && source.get("category").and_then(serde_json::Value::as_str)
                    == Some(want.category.as_str())
                && source.get("parent_id").and_then(serde_json::Value::as_str) == parent
                && source.get("currency").and_then(serde_json::Value::as_str) == Some(currency)
                && source
                    .get("control_kind")
                    .and_then(serde_json::Value::as_str)
                    == Some(want.control_kind.as_str())
                && source.get("is_control").and_then(serde_json::Value::as_i64) == Some(is_control)
                && source.get("status").and_then(serde_json::Value::as_str) == Some("active")
                && source.get("version").and_then(serde_json::Value::as_i64) == Some(1)
        }
        FinInput::Period(want) => {
            company_ok
                && source.get("name").and_then(serde_json::Value::as_str)
                    == Some(want.name.as_str())
                && source.get("start_date").and_then(serde_json::Value::as_str)
                    == Some(want.start_date.as_str())
                && source.get("end_date").and_then(serde_json::Value::as_str)
                    == Some(want.end_date.as_str())
                && source.get("state").and_then(serde_json::Value::as_str) == Some("open")
                && source
                    .get("close_version")
                    .and_then(serde_json::Value::as_i64)
                    == Some(0)
        }
        FinInput::Rate(want) => {
            let row = refs.rates.iter().find(|row| row.id == id);
            let Some(row) = row else { return false };
            company_ok
                && source
                    .get("confirmed_by")
                    .and_then(serde_json::Value::as_str)
                    == Some(actor.user_id.as_str())
                && source.get("currency").and_then(serde_json::Value::as_str)
                    == Some(want.currency.as_str())
                && source
                    .get("effective_date")
                    .and_then(serde_json::Value::as_str)
                    == Some(want.effective_date.as_str())
                && source.get("note").and_then(serde_json::Value::as_str)
                    == Some(want.note.as_str())
                && decimal_units_18(&row.currency_per_usd)
                    == decimal_units_18(&want.currency_per_usd)
        }
    }
}

async fn insert_chart(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    key: &str,
    input: &ChartInput,
    operation: &str,
    request_json: &str,
) -> Result<ChartResult, BusinessError> {
    require_legacy_finance_write()?;
    let now = now_ms();
    let id = format!("chart-{key}");
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_charts WHERE company_id=$1 AND name=$2)",
    )
    .bind(&actor.company_id)
    .bind(&input.name)
    .fetch_one(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    if exists {
        return Err(conflict(
            "CHART_EXISTS",
            "A chart with this name already exists in the Company.",
        ));
    }
    sqlx::query(
        "INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$7)",
    )
    .bind(&id)
    .bind(&actor.company_id)
    .bind(&input.name)
    .bind(&input.base_currency)
    .bind(&input.accounting_basis)
    .bind(&actor.user_id)
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    let result = ChartResult {
        id: id.clone(),
        name: input.name.clone(),
        base_currency: input.base_currency.clone(),
        accounting_basis: input.accounting_basis.clone(),
        company_id: actor.company_id.clone(),
        version: 1,
    };
    let hash = request_fingerprint(actor, operation, &id, request_json);
    write_finance_receipt(c, &FinanceReceipt {
        actor,
        key,
        operation,
        request_hash: &hash,
        record: &id,
        result: &result.value(),
        version: 1,
        now,
    })
    .await?;
    Ok(result)
}

async fn insert_account(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    key: &str,
    input: &AccountInput,
    operation: &str,
    request_json: &str,
) -> Result<AccountResult, BusinessError> {
    require_legacy_finance_write()?;
    let now = now_ms();
    let chart_row = sqlx::query(
        "SELECT id,base_currency FROM finance_charts WHERE id=$1 AND company_id=$2 FOR SHARE",
    )
    .bind(&input.chart_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    let Some(chart_row) = chart_row else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "CHART_NOT_FOUND",
            "Ledger not found in this Company.",
        ));
    };
    let chart_id: String = text(&chart_row, "id")?;
    let base_currency: String = text(&chart_row, "base_currency")?;
    let id = format!("acct-{key}");
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_accounts WHERE chart_id=$1 AND code=$2)",
    )
    .bind(&chart_id)
    .bind(&input.code)
    .fetch_one(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    if exists {
        return Err(conflict(
            "ACCOUNT_CODE_EXISTS",
            "This account code already exists in the chart.",
        ));
    }
    let currency = input
        .currency
        .clone()
        .unwrap_or_else(|| base_currency.clone());
    let is_control_effective = input.is_control || input.control_kind != ControlKind::None;
    let parent_id: Option<String> = match &input.parent_id {
        None | Some(None) => None,
        Some(Some(value)) => Some(value.clone()),
    };
    sqlx::query(
        "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,is_control,control_kind,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$11)",
    )
    .bind(&id)
    .bind(&chart_id)
    .bind(&actor.company_id)
    .bind(&input.code)
    .bind(&input.name)
    .bind(input.category.as_str())
    .bind(parent_id.as_deref())
    .bind(&currency)
    .bind(i64::from(is_control_effective))
    .bind(input.control_kind.as_str())
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    let result = AccountResult {
        id: id.clone(),
        chart_id: chart_id.clone(),
        code: input.code.clone(),
        name: input.name.clone(),
        category: input.category,
        parent_id: input.parent_id.clone(),
        currency,
        is_control: input.is_control,
        control_kind: input.control_kind,
        company_id: actor.company_id.clone(),
        version: 1,
    };
    let hash = request_fingerprint(actor, operation, &id, request_json);
    write_finance_receipt(c, &FinanceReceipt {
        actor,
        key,
        operation,
        request_hash: &hash,
        record: &id,
        result: &result.value(),
        version: 1,
        now,
    })
    .await?;
    Ok(result)
}

async fn insert_period(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    key: &str,
    input: &PeriodInput,
    operation: &str,
    request_json: &str,
) -> Result<PeriodResult, BusinessError> {
    require_legacy_finance_write()?;
    let now = now_ms();
    let id = format!("period-{key}");
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_periods WHERE company_id=$1 AND start_date=$2 AND end_date=$3)",
    )
    .bind(&actor.company_id)
    .bind(&input.start_date)
    .bind(&input.end_date)
    .fetch_one(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    if exists {
        return Err(conflict(
            "PERIOD_EXISTS",
            "A period with this date range already exists.",
        ));
    }
    sqlx::query(
        "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES($1,$2,$3,$4,$5,$6)",
    )
    .bind(&id)
    .bind(&actor.company_id)
    .bind(&input.name)
    .bind(&input.start_date)
    .bind(&input.end_date)
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    let result = PeriodResult {
        id: id.clone(),
        name: input.name.clone(),
        start_date: input.start_date.clone(),
        end_date: input.end_date.clone(),
        state: "open".to_owned(),
        company_id: actor.company_id.clone(),
        version: 0,
    };
    let hash = request_fingerprint(actor, operation, &id, request_json);
    write_finance_receipt(c, &FinanceReceipt {
        actor,
        key,
        operation,
        request_hash: &hash,
        record: &id,
        result: &result.value(),
        version: 0,
        now,
    })
    .await?;
    Ok(result)
}

async fn insert_rate(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    key: &str,
    input: &RateInput,
    operation: &str,
    request_json: &str,
) -> Result<RateResult, BusinessError> {
    if decimal_units_18(&input.currency_per_usd).is_some_and(|units| units <= 0) {
        return Err(BusinessError::invalid(
            "INVALID_FX_RATE",
            "The manual rate must be positive.",
        ));
    }
    let now = now_ms();
    let id = format!("fx-{key}");
    sqlx::query(
        "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES($1,$2,$3,$4::date,$5::numeric,$6,$7,$8)",
    )
    .bind(&id)
    .bind(&actor.company_id)
    .bind(&input.currency)
    .bind(&input.effective_date)
    .bind(&input.currency_per_usd)
    .bind(&actor.user_id)
    .bind(now)
    .bind(&input.note)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    let result = RateResult {
        id: id.clone(),
        currency: input.currency.clone(),
        effective_date: input.effective_date.clone(),
        currency_per_usd: input.currency_per_usd.clone(),
        confirmed_at: now,
    };
    let hash = request_fingerprint(actor, operation, &id, request_json);
    write_finance_receipt(c, &FinanceReceipt {
        actor,
        key,
        operation,
        request_hash: &hash,
        record: &id,
        result: &result.value(),
        version: 1,
        now,
    })
    .await?;
    Ok(result)
}

struct FinanceCommand<'a> {
    holding_id: &'a str,
    actor: &'a StartupWorkspaceActor,
    input: &'a FinInput<'a>,
    key: &'a str,
    context_key: &'a str,
    request_json: &'a str,
    operation: &'a str,
    permission: &'a str,
    writer_sql: &'a str,
}

/// TS `withPosStartupPrerequisiteCommand` for one Finance kind.
async fn finance_command(
    c: &mut PgConnection,
    cmd: &FinanceCommand<'_>,
) -> Result<StartupCommandResult, BusinessError> {
    let FinanceCommand {
        holding_id,
        actor,
        input,
        key,
        context_key,
        request_json,
        operation,
        permission,
        writer_sql,
    } = *cmd;
    let company = actor.company_id.clone();
    if !matches!(input, FinInput::Rate(_)) {
        require_legacy_finance_write()?;
    }
    finance_write_leases(c, &company, writer_sql).await?;
    let current = require_finance_authority(c, actor, permission).await?;
    let probe = finance_receipt_probe(c, key, operation, actor).await?;
    let purpose = if probe.is_some() {
        "history"
    } else {
        "new-work"
    };
    check_all_purchases(c, &company, purpose).await?;
    let before_refs = load_references(c, &company).await?;
    let before_state = compute_state(c, &company, &before_refs).await?;
    let result: StartupCommandResult = if let Some(record_id) = &probe {
        let replayed = replay_result(c, actor, key, operation, record_id, request_json).await?;
        let Some(value) = replayed else {
            return Err(conflict(
                "IDEMPOTENCY_CONFLICT",
                "The original prerequisite receipt is unavailable.",
            ));
        };
        parse_replay(input.kind(), &value)?
    } else {
        match input {
            FinInput::Chart(_) => {
                if before_state.configured || before_state.history {
                    return Err(conflict(
                        "POS_POSTING_HISTORY_REQUIRES_REVIEW",
                        "Initial chart and account setup cannot replace an existing mapping or historical source.",
                    ));
                }
            }
            FinInput::Account(want) => {
                let chart = before_refs
                    .charts
                    .iter()
                    .find(|row| row.id == want.chart_id);
                let invalid = match chart {
                    None => true,
                    Some(row) => {
                        row.status != "active"
                            || (before_state.configured
                                && before_state.chart_id.as_deref() != Some(row.id.as_str()))
                    }
                };
                if invalid {
                    return Err(BusinessError::invalid(
                        "POS_CURRENCY_MISMATCH",
                        "Use the actual retained active POS chart.",
                    ));
                }
            }
            _ => {}
        }
        if context_key_for(holding_id, &current, &before_refs, &before_state) != context_key {
            return Err(conflict(
                "POS_POSTING_CONTEXT_CHANGED",
                "The selected work context or posting references changed. Keep the draft and review the current prerequisites.",
            ));
        }
        match input {
            FinInput::Chart(want) => StartupCommandResult::Chart(
                insert_chart(c, actor, key, want, operation, request_json).await?,
            ),
            FinInput::Account(want) => StartupCommandResult::Account(
                insert_account(c, actor, key, want, operation, request_json).await?,
            ),
            FinInput::Period(want) => StartupCommandResult::Period(
                insert_period(c, actor, key, want, operation, request_json).await?,
            ),
            FinInput::Rate(want) => StartupCommandResult::Rate(
                insert_rate(c, actor, key, want, operation, request_json).await?,
            ),
        }
    };
    let created_id = input.result_id(&result);
    let created_refs = load_references(c, &company).await?;
    if probe.is_none()
        && (!created_matches(&created_refs, input, &created_id, actor)
            || !unchanged(&before_refs, &created_refs, input.kind(), &created_id))
    {
        return Err(conflict(
            "POS_POSTING_SOURCE_CHANGED",
            "The original posting references changed while creating a prerequisite.",
        ));
    }
    flush_deferred(c).await?;
    let final_actor = require_finance_authority(c, actor, permission).await?;
    if finance_authority_image(&current) != finance_authority_image(&final_actor) {
        return Err(conflict(
            "POS_POSTING_CONTEXT_CHANGED",
            "The selected Finance authority changed before prerequisite completion.",
        ));
    }
    let after_refs = load_references(c, &company).await?;
    let after_state = compute_state(c, &company, &after_refs).await?;
    if created_refs.image != after_refs.image || before_state.state_json != after_state.state_json {
        return Err(conflict(
            "POS_POSTING_SOURCE_CHANGED",
            "The original posting references changed before prerequisite completion.",
        ));
    }
    check_all_purchases(c, &company, purpose).await?;
    Ok(result)
}

fn mapping_request_json(input: &MappingInput) -> String {
    let defaults = match &input.expected_sales_defaults {
        Some(row) => format!(
            "{{\"id\":{},\"version\":{}}}",
            json_str(&row.id),
            row.version
        ),
        None => "null".to_owned(),
    };
    format!(
        "{{\"expectedVersion\":0,\"contextKey\":{},\"chartId\":{},\"currency\":{},\"reason\":{},\"receivableAccountId\":{},\"payableAccountId\":{},\"revenueAccountId\":{},\"inventoryAccountId\":{},\"clearingAccountId\":{},\"cogsAccountId\":{},\"inputTaxAccountId\":{},\"outputTaxAccountId\":{},\"cashAccountId\":{},\"expectedSalesDefaults\":{}}}",
        json_str(&input.context_key),
        json_str(&input.chart_id),
        json_str(&input.currency),
        json_str(&input.reason),
        json_str(&input.receivable_account_id),
        json_str(&input.payable_account_id),
        json_str(&input.revenue_account_id),
        json_str(&input.inventory_account_id),
        json_str(&input.clearing_account_id),
        json_str(&input.cogs_account_id),
        json_str(&input.input_tax_account_id),
        json_str(&input.output_tax_account_id),
        json_str(&input.cash_account_id),
        defaults,
    )
}

fn mapping_configuration(input: &MappingInput) -> PostingConfiguration {
    PostingConfiguration {
        chart_id: input.chart_id.clone(),
        currency: input.currency.clone(),
        receivable_account_id: input.receivable_account_id.clone(),
        payable_account_id: input.payable_account_id.clone(),
        revenue_account_id: input.revenue_account_id.clone(),
        inventory_account_id: input.inventory_account_id.clone(),
        clearing_account_id: input.clearing_account_id.clone(),
        cogs_account_id: input.cogs_account_id.clone(),
        input_tax_account_id: input.input_tax_account_id.clone(),
        output_tax_account_id: input.output_tax_account_id.clone(),
        cash_account_id: input.cash_account_id.clone(),
    }
}

fn mapping_context_key(
    holding_id: &str,
    authority: &StartupWorkspaceActor,
    state_image: &str,
    expected: &Option<(String, i64)>,
    configuration: Option<&PostingConfiguration>,
) -> String {
    let expected_json = match expected {
        Some((id, version)) => format!("{{\"id\":{},\"version\":{version}}}", json_str(id)),
        None => "null".to_owned(),
    };
    let preimage = format!(
        "[{},{},{},{}]",
        json_str(&commerce_authority_image(holding_id, authority)),
        json_str(state_image),
        expected_json,
        configuration.map_or_else(
            || "null".to_owned(),
            crate::adapters::startup_reads_pg::configuration_json
        ),
    );
    sha256_hex(&preimage)
}

struct IsoCurrency {
    code: String,
    scale: Option<i64>,
}

fn iso_scale(currency: &str) -> Option<Option<i64>> {
    use std::sync::OnceLock;
    static CATALOGUE: OnceLock<Vec<IsoCurrency>> = OnceLock::new();
    let entries = CATALOGUE.get_or_init(|| {
        #[derive(serde::Deserialize)]
        struct Catalogue {
            currencies: Vec<Entry>,
        }
        #[derive(serde::Deserialize)]
        struct Entry {
            code: String,
            scale: Option<i64>,
        }
        let parsed: Catalogue = serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/iso-4217-current.json"
        ))
        .unwrap_or(Catalogue {
            currencies: Vec::new(),
        });
        parsed
            .currencies
            .into_iter()
            .map(|entry| IsoCurrency {
                code: entry.code,
                scale: entry.scale,
            })
            .collect()
    });
    entries
        .iter()
        .find(|entry| entry.code == currency)
        .map(|entry| entry.scale)
}

/// TS `requireFinanceMoneyScale` mirror (scale read + ISO catalogue).
async fn require_money_scale(
    c: &mut PgConnection,
    company: &str,
    currency: &str,
) -> Result<(), BusinessError> {
    let valid = currency.chars().count() == 3 && currency.bytes().all(|byte| byte.is_ascii_uppercase());
    if !valid {
        return Err(BusinessError::invalid(
            "NATIVE_FINANCE_COMPANY_MONEY_UNAVAILABLE",
            "The native Finance company-money service is unavailable.",
        ));
    }
    let configured: Option<i64> = sqlx::query_scalar(CURRENCY_SCALE_SQL)
        .bind(company)
        .bind(currency)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .flatten();
    let Some(catalogue_scale) = iso_scale(currency) else {
        return Err(BusinessError::invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Unknown ISO 4217 currency.",
        ));
    };
    let scale = catalogue_scale.or(configured);
    let Some(scale) = scale.filter(|value| (0..=12).contains(value)) else {
        return Err(BusinessError::invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Currency needs a company currency scale before transactions can be recorded.",
        ));
    };
    if scale != 2 {
        return Err(BusinessError::invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        ));
    }
    Ok(())
}

struct DefaultsRow {
    chart_id: String,
    currency: String,
    receivable_account_id: String,
    revenue_account_id: String,
    tax_account_id: Option<String>,
}

fn defaults_from_facts(
    facts: &FinanceStartupFacts,
    company: &str,
) -> Result<Option<DefaultsRow>, BusinessError> {
    if facts.company_id != company {
        return Err(unavailable());
    }
    let approved_id = facts
        .effective
        .get("approved_sales_defaults_id")
        .and_then(serde_json::Value::as_str);
    let Some(approved_id) = approved_id else {
        return Ok(None);
    };
    let Some(edition) = facts
        .editions
        .iter()
        .find(|row| row.id == approved_id && row.status == "approved")
    else {
        return Ok(None);
    };
    let source: serde_json::Value =
        serde_json::from_str(&edition.source).map_err(|_| unavailable())?;
    if let Some(source_company) = source.get("company_id").and_then(serde_json::Value::as_str) {
        if source_company != company {
            return Err(unavailable());
        }
    }
    let tax_account_id = match source.get("tax_account_id") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(value)) => Some(value.clone()),
        Some(_) => return Err(unavailable()),
    };
    Ok(Some(DefaultsRow {
        chart_id: v_str(&source, "chart_id")?,
        currency: v_str(&source, "currency")?,
        receivable_account_id: v_str(&source, "receivable_account_id")?,
        revenue_account_id: v_str(&source, "revenue_account_id")?,
        tax_account_id,
    }))
}

async fn approved_defaults_from_port<'p>(
    port: &'p mut (dyn FinanceStartupFactsPort + Send),
    company: &str,
) -> Result<Option<DefaultsRow>, BusinessError> {
    let facts = port.finance_startup_facts(company).await?;
    defaults_from_facts(&facts, company)
}

async fn approved_defaults_row<'c, 'p>(
    c: &'c mut PgConnection,
    company: &str,
    port: Option<&'p mut (dyn FinanceStartupFactsPort + Send)>,
) -> Result<Option<DefaultsRow>, BusinessError> {
    match finance_facts_mode()? {
        FinanceFactsMode::Isolated => {
            let Some(port) = port else {
                return Err(finance_write_unsupplied());
            };
            approved_defaults_from_port(port, company).await
        }
        FinanceFactsMode::LegacySharedDb => approved_defaults_row_sql(c, company).await,
    }
}

async fn approved_defaults_row_sql(
    c: &mut PgConnection,
    company: &str,
) -> Result<Option<DefaultsRow>, BusinessError> {
    let effective = sqlx::query(EFFECTIVE_SETTINGS_IMAGE_SQL)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let approved_id: Option<String> = match &effective {
        Some(row) => row
            .try_get::<Option<String>, _>("approved_sales_defaults_id")
            .map_err(|_| unavailable())?,
        None => {
            let fallback = sqlx::query(EFFECTIVE_SALES_DEFAULTS_SQL)
                .bind(company)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| unavailable())?;
            match &fallback {
                Some(row) => row
                    .try_get::<Option<String>, _>("approved_sales_defaults_id")
                    .map_err(|_| unavailable())?,
                None => None,
            }
        }
    };
    let Some(approved_id) = approved_id else {
        return Ok(None);
    };
    for row in sqlx::query(crate::adapters::startup_port_facts::FIN_APPROVED_DEFAULTS_SQL)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
    {
        let id: String = text(&row, "id")?;
        let status: String = text(&row, "status")?;
        if id == approved_id && status == "approved" {
            return Ok(Some(DefaultsRow {
                chart_id: text(&row, "chart_id")?,
                currency: text(&row, "currency")?,
                receivable_account_id: text(&row, "receivable_account_id")?,
                revenue_account_id: text(&row, "revenue_account_id")?,
                tax_account_id: row
                    .try_get::<Option<String>, _>("tax_account_id")
                    .map_err(|_| unavailable())?,
            }));
        }
    }
    Ok(None)
}

fn accounts_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("COMMERCE_POSTING_ACCOUNTS_INVALID", message)
}

/// TS `validatePosStartupFinanceState` on the caller unit.
async fn validate_mapping<'c, 'p>(
    c: &'c mut PgConnection,
    company: &str,
    input: &MappingInput,
    requires_approved_defaults: bool,
    port: Option<&'p mut (dyn FinanceStartupFactsPort + Send)>,
) -> Result<(), BusinessError> {
    let sources = commerce_sources(c, company).await?;
    let finance = &sources.finance;
    if finance.history_invalid {
        return Err(conflict(
            "SALES_GOODS_POSTING_HISTORY_REQUIRES_REVIEW",
            "The existing Sales financial source has a missing or foreign owner relationship. Reconcile the original source before initial goods setup.",
        ));
    }
    let chart = finance
        .charts
        .iter()
        .find(|row| row.id == input.chart_id && row.status == "active");
    let Some(chart) = chart else {
        return Err(accounts_invalid(
            "Choose an active chart belonging to this Company.",
        ));
    };
    let chart_id = chart.id.clone();
    let base_currency = chart.base_currency.clone();
    let rules: [(&str, &str, &str); 9] = [
        ("receivable", "asset", "receivable"),
        ("payable", "liability", "payable"),
        ("revenue", "revenue", "none"),
        ("inventory", "asset", "none"),
        ("clearing", "liability", "none"),
        ("cogs", "expense", "none"),
        ("input_tax", "asset", "none"),
        ("output_tax", "liability", "none"),
        ("cash", "asset", "bank"),
    ];
    let selected: [&str; 9] = [
        input.receivable_account_id.as_str(),
        input.payable_account_id.as_str(),
        input.revenue_account_id.as_str(),
        input.inventory_account_id.as_str(),
        input.clearing_account_id.as_str(),
        input.cogs_account_id.as_str(),
        input.input_tax_account_id.as_str(),
        input.output_tax_account_id.as_str(),
        input.cash_account_id.as_str(),
    ];
    for ((_, category, control), account_id) in rules.iter().zip(selected.iter()) {
        let account = finance.accounts.iter().find(|row| row.id == *account_id);
        let ok = account.is_some_and(|row| {
            row.status == "active"
                && row.chart_id == chart_id
                && row.category == *category
                && row.control_kind == *control
                && row
                    .currency
                    .as_deref()
                    .is_some_and(|currency| currency == input.currency || currency == base_currency)
        });
        if !ok {
            return Err(accounts_invalid(
                "Every selected posting role must use an active Company account in the selected chart with its original category, control and currency meaning.",
            ));
        }
    }
    require_money_scale(c, company, &input.currency).await?;
    require_money_scale(c, company, &base_currency).await?;
    if finance.defaults_blocked || (requires_approved_defaults && !finance.has_defaults) {
        return Err(conflict(
            "SALES_DEFAULTS_REQUIRED",
            "Restore or independently approve current Sales defaults before adding goods posting to existing documents.",
        ));
    }
    let expected: Option<(String, i64)> = input
        .expected_sales_defaults
        .as_ref()
        .map(|row| (row.id.clone(), row.version));
    if expected != finance.expected_sales_defaults {
        return Err(conflict(
            "SALES_GOODS_POSTING_DEFAULTS_CHANGED",
            "The reviewed Sales defaults edition changed. Keep the mapping draft and review the current edition.",
        ));
    }
    if let Some(defaults) = approved_defaults_row(c, company, port).await? {
        let matches = defaults.chart_id == input.chart_id
            && defaults.currency == input.currency
            && defaults.receivable_account_id == input.receivable_account_id
            && defaults.revenue_account_id == input.revenue_account_id
            && defaults
                .tax_account_id
                .as_deref()
                .is_none_or(|tax| tax == input.output_tax_account_id);
        if !matches {
            return Err(conflict(
                "SALES_GOODS_POSTING_DEFAULTS_CHANGED",
                "Retain the current independently approved Sales ledger, currency, receivable, revenue and VAT settings.",
            ));
        }
    }
    if base_currency != input.currency {
        return Err(BusinessError::invalid(
            "POS_CURRENCY_MISMATCH",
            "The original POS bootstrap requires document currency to equal the active chart functional currency.",
        ));
    }
    Ok(())
}

fn mapping_refusal(
    sources: &crate::adapters::startup_port_facts::CommerceSourcesMirror,
) -> Option<&'static str> {
    if sources.documents.goods
        || sources.production.economics
        || sources.stock.economics
        || sources.finance.history_invalid
    {
        Some("history")
    } else {
        None
    }
}

fn facts_port<'f>(
    facts: &'f mut Option<FactsHold>,
) -> Option<&'f mut (dyn FinanceStartupFactsPort + Send)> {
    match facts.as_mut() {
        Some(hold) => match hold.port.as_mut() {
            Some(port) => Some(&mut **port),
            None => None,
        },
        None => None,
    }
}

/// TS `initializePosPostingSetup` on the caller unit.
async fn mapping_command<'c, 'f>(
    c: &'c mut PgConnection,
    holding_id: &str,
    actor: &StartupWorkspaceActor,
    input: &MappingInput,
    key: &str,
    facts: &'f mut Option<FactsHold>,
) -> Result<crate::domain::startup_commands::MappingResult, BusinessError> {
    use crate::domain::startup_commands::MappingResult;
    let company = actor.company_id.clone();
    let operation = StartupAction::Mapping.operation();
    mapping_write_leases(c, &company).await?;
    let authority = require_finance_authority(c, actor, "finance.write").await?;
    let probe: Option<i32> = sqlx::query_scalar(COMMERCE_RECEIPT_RECORD_SQL)
        .bind(key)
        .bind(operation)
        .bind(&company)
        .bind(&actor.user_id)
        .bind(&company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let purpose = if probe.is_some() {
        "history"
    } else {
        "new-work"
    };
    check_all_purchases(c, &company, purpose).await?;
    let configuration = current_configuration(c, &company).await?;
    let before = commerce_sources(c, &company).await?;
    let before_service = finance_retained(c, &company).await?.service_json;
    let request_json = mapping_request_json(input);
    let mut applied = false;
    let result: MappingResult = if probe.is_some() {
        let replayed = replay_result(c, actor, key, operation, &company, &request_json).await?;
        let Some(value) = replayed else {
            return Err(conflict(
                "IDEMPOTENCY_CONFLICT",
                "The original prerequisite receipt is unavailable.",
            ));
        };
        MappingResult {
            id: v_str(&value, "id")?,
            status: v_str(&value, "status")?,
            version: v_i64(&value, "version")?,
        }
    } else {
        if configuration.is_some() {
            return Err(conflict(
                "COMMERCE_POSTING_ALREADY_CONFIGURED",
                "The existing Company posting mapping is retained. Initial setup cannot replace it.",
            ));
        }
        let expected_key = mapping_context_key(
            holding_id,
            &authority,
            &before.image(),
            &before.finance.expected_sales_defaults,
            None,
        );
        if expected_key != input.context_key {
            return Err(conflict(
                "POS_POSTING_CONTEXT_CHANGED",
                "The selected Company authority, reviewed defaults or original posting references changed. Keep the draft and review current setup.",
            ));
        }
        if mapping_refusal(&before).is_some() {
            return Err(conflict(
                "POS_POSTING_HISTORY_REQUIRES_REVIEW",
                "Original Stock/POS economics or invalid financial lineage require their original owner reconciliation. Initial setup cannot rebind them.",
            ));
        }
        {
            let before_port = facts_port(facts);
            validate_mapping(c, &company, input, before.documents.history, before_port).await?;
        }
        let now = now_ms();
        let inserted = sqlx::query(
            "INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT(company_id) DO NOTHING",
        )
        .bind(&company)
        .bind(&input.chart_id)
        .bind(&input.currency)
        .bind(&input.receivable_account_id)
        .bind(&input.payable_account_id)
        .bind(&input.revenue_account_id)
        .bind(&input.inventory_account_id)
        .bind(&input.clearing_account_id)
        .bind(&input.cogs_account_id)
        .bind(&input.input_tax_account_id)
        .bind(&input.output_tax_account_id)
        .bind(&input.cash_account_id)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .rows_affected();
        if inserted != 1 {
            return Err(conflict(
                "COMMERCE_POSTING_ALREADY_CONFIGURED",
                "The existing Company posting mapping is retained.",
            ));
        }
        let done = MappingResult {
            id: company.clone(),
            status: "configured".to_owned(),
            version: 1,
        };
        let hash = request_fingerprint(actor, operation, &company, &request_json);
        write_commerce_receipt(c, &CommerceReceipt {
            key,
            operation,
            actor_id: &actor.user_id,
            company: &company,
            request_hash: &hash,
            record: &company,
            result: &done.value(),
            now,
        })
        .await
        .map_err(|_| {
            conflict(
                "COMMERCE_POSTING_SOURCE_CHANGED",
                "The original Company posting mapping changed before completion.",
            )
        })?;
        applied = true;
        done
    };
    flush_deferred(c).await?;
    let final_actor = require_finance_authority(c, actor, "finance.write").await?;
    if commerce_authority_image(holding_id, &authority)
        != commerce_authority_image(holding_id, &final_actor)
    {
        return Err(conflict(
            "POS_POSTING_CONTEXT_CHANGED",
            "Current Company Finance authority changed before initial posting setup completed.",
        ));
    }
    let current_json = current_configuration(c, &company).await?.map_or_else(
        || "null".to_owned(),
        |row| crate::adapters::startup_reads_pg::configuration_json(&row),
    );
    if current_json
        != crate::adapters::startup_reads_pg::configuration_json(&mapping_configuration(input))
    {
        return Err(conflict(
            "POS_POSTING_SOURCE_CHANGED",
            "The original Company posting mapping changed before completion.",
        ));
    }
    if applied {
        let after = commerce_sources(c, &company).await?;
        if after.image() != before.image() || mapping_refusal(&after).is_some() {
            return Err(conflict(
                "POS_POSTING_SOURCE_CHANGED",
                "Original POS/Stock/Finance sources changed after initial setup effects.",
            ));
        }
        {
            let after_port = facts_port(facts);
            validate_mapping(c, &company, input, before.documents.history, after_port).await?;
        }
        let after_service = finance_retained(c, &company).await?.service_json;
        if before_service != "null" && after_service != before_service {
            return Err(conflict(
                "POS_POSTING_SOURCE_CHANGED",
                "Initial POS setup cannot alter the original reviewed service posting semantics.",
            ));
        }
    }
    check_all_purchases(c, &company, purpose).await?;
    Ok(result)
}

/// TS masters `authority()` (Stock queued authority + modules).
async fn stock_authority(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
) -> Result<StartupWorkspaceActor, BusinessError> {
    if actor
        .department_id
        .as_deref()
        .is_some_and(|value| !value.is_empty())
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "INVENTORY_SCOPE_REQUIRED",
            "Use a current Company or Branch Stock assignment.",
        ));
    }
    if !actor.has("inventory.read") || !actor.has("inventory.prepare") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ));
    }
    let current = require_queued_permission(c, actor, "inventory.prepare").await?;
    if !current.has("inventory.read") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ));
    }
    crate::adapters::startup_port_facts::assert_production_modules(c, &actor.company_id).await?;
    Ok(current)
}

async fn master_source(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    kind: &str,
    id: &str,
) -> Result<Option<String>, BusinessError> {
    let row = if kind == "products" {
        sqlx::query_scalar::<_, Option<String>>(PRODUCT_SOURCE_SQL)
            .bind(id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *c)
            .await
            .map_err(|_| unavailable())?
    } else {
        sqlx::query_scalar::<_, Option<String>>(WAREHOUSE_SOURCE_SQL)
            .bind(id)
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .fetch_optional(&mut *c)
            .await
            .map_err(|_| unavailable())?
    };
    Ok(row.flatten())
}

async fn money_source_rows(
    c: &mut PgConnection,
    company: &str,
    product_id: &str,
) -> Result<Vec<String>, BusinessError> {
    let rows = sqlx::query(
        "SELECT s.company_id,s.source_type,s.source_id,s.amount_kind,s.transaction_date::text,s.currency,s.currency_scale,s.amount_units::text,s.usd_units::text,s.fx_rate_id,s.used_latest_fallback,s.captured_at,to_jsonb(s)::text source FROM money_transaction_snapshots s WHERE s.company_id=$1 AND s.source_type='commerce_product_revision' AND s.source_id=$2 ORDER BY s.amount_kind",
    )
    .bind(company)
    .bind(format!("{product_id}:1"))
    .fetch_all(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            text(row, "company_id")?,
            text(row, "source_type")?,
            text(row, "source_id")?,
            text(row, "amount_kind")?,
            text(row, "transaction_date")?,
            text(row, "currency")?,
            row.try_get::<i64, _>("currency_scale")
                .map_err(|_| unavailable())?,
            text(row, "amount_units")?,
            text(row, "usd_units")?,
            row.try_get::<Option<String>, _>("fx_rate_id")
                .map_err(|_| unavailable())?
                .unwrap_or_default(),
            row.try_get::<bool, _>("used_latest_fallback")
                .map_err(|_| unavailable())?,
            row.try_get::<i64, _>("captured_at")
                .map_err(|_| unavailable())?,
            text(row, "source")?,
        ));
    }
    Ok(out)
}

async fn own_receipt_image(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    operation: &str,
    key: &str,
    id: &str,
) -> Result<Option<String>, BusinessError> {
    let row = sqlx::query_scalar::<_, Option<String>>(RECEIPT_IMAGE_SQL)
        .bind(key)
        .bind(operation)
        .bind(&actor.user_id)
        .bind(id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(row.flatten())
}

fn decimal_to_minor(price: &str) -> Option<i64> {
    let (whole, fraction) = match price.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (price, ""),
    };
    if whole.is_empty() || fraction.chars().count() > 2 {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let mut padded = fraction.to_owned();
    while padded.chars().count() < 2 {
        padded.push('0');
    }
    let fraction_value: i64 = if padded.is_empty() {
        0
    } else {
        padded.parse().ok()?
    };
    whole.checked_mul(100)?.checked_add(fraction_value)
}

fn product_request_json(input: &ProductInput) -> String {
    format!(
        "{{\"itemType\":{},\"sku\":{},\"name\":{},\"unit\":{},\"trackingMode\":{},\"price\":{},\"taxBps\":{},\"status\":{}}}",
        json_str(input.item_type.as_str()),
        json_str(&input.sku),
        json_str(&input.name),
        json_str(&input.unit),
        json_str(input.tracking_mode.as_str()),
        json_str(&input.price),
        input.tax_bps,
        json_str(input.status.as_str()),
    )
}

fn warehouse_request_json(input: &WarehouseInput) -> String {
    format!(
        "{{\"code\":{},\"name\":{},\"branchId\":{},\"status\":{}}}",
        json_str(&input.code),
        json_str(&input.name),
        json_str(&input.branch_id),
        json_str(input.status.as_str()),
    )
}

fn master_matches(
    source_text: Option<&str>,
    actor: &StartupWorkspaceActor,
    kind: &str,
    product: Option<&ProductInput>,
    warehouse: Option<&WarehouseInput>,
    id: &str,
) -> bool {
    let Some(text) = source_text else {
        return false;
    };
    let Ok(source) = source_of(text) else {
        return false;
    };
    if source.get("id").and_then(serde_json::Value::as_str) != Some(id)
        || source.get("company_id").and_then(serde_json::Value::as_str)
            != Some(actor.company_id.as_str())
        || source.get("version").and_then(serde_json::Value::as_i64) != Some(1)
    {
        return false;
    }
    if let Some(want) = product {
        source.get("status").and_then(serde_json::Value::as_str) == Some(want.status.as_str())
            && source.get("item_type").and_then(serde_json::Value::as_str)
                == Some(want.item_type.as_str())
            && source.get("sku").and_then(serde_json::Value::as_str) == Some(want.sku.as_str())
            && source.get("name").and_then(serde_json::Value::as_str) == Some(want.name.as_str())
            && source.get("unit").and_then(serde_json::Value::as_str) == Some(want.unit.as_str())
            && source
                .get("tracking_mode")
                .and_then(serde_json::Value::as_str)
                == Some(want.tracking_mode.as_str())
            && source
                .get("price_minor")
                .and_then(serde_json::Value::as_i64)
                == decimal_to_minor(&want.price)
            && source.get("tax_bps").and_then(serde_json::Value::as_i64) == Some(want.tax_bps)
    } else if let Some(want) = warehouse {
        let _ = kind;
        source.get("status").and_then(serde_json::Value::as_str) == Some(want.status.as_str())
            && source.get("branch_id").and_then(serde_json::Value::as_str)
                == Some(want.branch_id.as_str())
            && source.get("code").and_then(serde_json::Value::as_str) == Some(want.code.as_str())
            && source.get("name").and_then(serde_json::Value::as_str) == Some(want.name.as_str())
    } else {
        false
    }
}

/// TS masters `create()` for products/warehouses on the caller unit.
/// Warehouse creation is fully executed; product creation fails
/// closed at the money-snapshot step (no POS-local FX quote port).
async fn master_command(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    kind: &str,
    key: &str,
    product: Option<&ProductInput>,
    warehouse: Option<&WarehouseInput>,
) -> Result<crate::domain::startup_commands::MasterResult, BusinessError> {
    use crate::domain::startup_commands::MasterResult;
    let company = actor.company_id.clone();
    let operation = if kind == "products" {
        StartupAction::Products.operation()
    } else {
        StartupAction::Warehouses.operation()
    };
    let id = format!("{kind}-{key}");
    let request_json = match (product, warehouse) {
        (Some(input), _) => product_request_json(input),
        (_, Some(input)) => warehouse_request_json(input),
        _ => return Err(unavailable()),
    };
    master_write_leases(c, &company).await?;
    let current = stock_authority(c, actor).await?;
    let probe: Option<i32> = sqlx::query_scalar(COMMERCE_RECEIPT_SQL)
        .bind(key)
        .bind(operation)
        .bind(&actor.user_id)
        .bind(&company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let purpose = if probe.is_some() {
        "history"
    } else {
        "new-work"
    };
    check_all_purchases(c, &company, purpose).await?;
    let Some(mapping) = finance_commerce_mapping(c, &company).await? else {
        return Err(conflict(
            "POS_STARTUP_SETUP_REQUIRED",
            "Configure the original POS posting mapping first.",
        ));
    };
    let finance = finance_master_source(c, &company, &mapping.chart_id, &mapping.currency).await?;
    let before_master = master_source(c, actor, kind, &id).await?;
    let before_money = if kind == "products" {
        money_source_rows(c, &company, &id).await?
    } else {
        Vec::new()
    };
    let mut selected_branch: Option<crate::application::startup_workspace::RawOrgNode> = None;
    if probe.is_none()
        && let Some(want) = warehouse
    {
        if let Some(branch) = &actor.branch_id
            && !branch.is_empty()
            && branch != &want.branch_id
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "SCOPE_FORBIDDEN",
                "Choose your assigned branch.",
            ));
        }
            selected_branch = organization_nodes(c, &company)
                .await?
                .into_iter()
                .find(|row| row.kind == "branch" && row.id == want.branch_id);
            if selected_branch.is_none() {
                return Err(conflict(
                    "CONFLICT",
                    "Choose an active Branch in this Company.",
                ));
            }
    }
    let result: MasterResult = if probe.is_some() {
        let replayed = replay_result(c, actor, key, operation, &id, &request_json).await?;
        let Some(value) = replayed else {
            return Err(changed());
        };
        if before_master.is_none() {
            return Err(changed());
        }
        MasterResult {
            id: v_str(&value, "id")?,
            version: v_i64(&value, "version")?,
        }
    } else {
        if before_master.is_some() || !before_money.is_empty() {
            return Err(changed());
        }
        let finance_ok = finance.effective.as_ref().is_some_and(|row| {
            row.chart_id == mapping.chart_id
                && row.currency == mapping.currency
                && row.base_currency == mapping.currency
        });
        if !finance_ok {
            return Err(conflict(
                "POS_STARTUP_SETUP_REQUIRED",
                "Use the active original POS posting chart and document currency.",
            ));
        }
        if kind == "products" {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_STARTUP_PRODUCT_UNAVAILABLE",
                "The native POS startup product writer is unavailable.",
            ));
        }
        let want = warehouse.ok_or_else(unavailable)?;
        let now = now_ms();
        let inserted = sqlx::query(
            "INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(id) DO NOTHING",
        )
        .bind(&id)
        .bind(&company)
        .bind(&want.branch_id)
        .bind(&want.code)
        .bind(&want.name)
        .bind(want.status.as_str())
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .rows_affected();
        if inserted != 1 {
            return Err(changed());
        }
        let created = master_source(c, actor, kind, &id).await?;
        if !master_matches(created.as_deref(), actor, kind, product, warehouse, &id) {
            return Err(changed());
        }
        let done = MasterResult {
            id: id.clone(),
            version: 1,
        };
        let hash = request_fingerprint(actor, operation, &id, &request_json);
        write_commerce_receipt(c, &CommerceReceipt {
            key,
            operation,
            actor_id: &actor.user_id,
            company: &company,
            request_hash: &hash,
            record: &id,
            result: &done.value(),
            now,
        })
        .await?;
        done
    };
    if result.id != id || result.version != 1 {
        return Err(changed());
    }
    let expected_master = master_source(c, actor, kind, &id).await?;
    let expected_money = if kind == "products" {
        money_source_rows(c, &company, &id).await?
    } else {
        Vec::new()
    };
    let Some(expected_receipt) = own_receipt_image(c, actor, operation, key, &id).await? else {
        return Err(changed());
    };
    let receipt_value: serde_json::Value =
        serde_json::from_str(&expected_receipt).map_err(|_| unavailable())?;
    let saved_hash = receipt_value
        .get("request_hash")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let saved_result: serde_json::Value = receipt_value
        .get("result_json")
        .and_then(serde_json::Value::as_str)
        .and_then(|text| serde_json::from_str(text).ok())
        .ok_or_else(unavailable)?;
    if saved_hash.is_empty()
        || saved_result.get("id").and_then(serde_json::Value::as_str) != Some(id.as_str())
        || saved_result
            .get("version")
            .and_then(serde_json::Value::as_i64)
            != Some(1)
    {
        return Err(changed());
    }
    flush_deferred(c).await?;
    let final_receipt = own_receipt_image(c, actor, operation, key, &id).await?;
    let final_mapping = finance_commerce_mapping(c, &company).await?;
    let final_finance =
        finance_master_source(c, &company, &mapping.chart_id, &mapping.currency).await?;
    let final_master = master_source(c, actor, kind, &id).await?;
    let final_money = if kind == "products" {
        money_source_rows(c, &company, &id).await?
    } else {
        Vec::new()
    };
    if final_receipt.as_deref() != Some(expected_receipt.as_str())
        || final_mapping.as_ref().map(|row| row.image.as_str()) != Some(mapping.image.as_str())
        || final_finance.image != finance.image
        || final_master != expected_master
        || final_money != expected_money
    {
        return Err(changed());
    }
    if probe.is_some() && (before_master != expected_master || before_money != expected_money) {
        return Err(changed());
    }
    if probe.is_none() {
        if !master_matches(
            expected_master.as_deref(),
            actor,
            kind,
            product,
            warehouse,
            &id,
        ) {
            return Err(changed());
        }
        if let Some(want) = warehouse {
            let final_branch = organization_nodes(c, &company)
                .await?
                .into_iter()
                .find(|row| row.kind == "branch" && row.id == want.branch_id);
            if final_branch != selected_branch {
                return Err(changed());
            }
        }
    }
    let final_actor = stock_authority(c, actor).await?;
    if crate::application::startup_workspace::authority_image(&current)
        != crate::application::startup_workspace::authority_image(&final_actor)
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "QUEUED_AUTHORITY_CHANGED",
            "The original Stock assignment changed before completion.",
        ));
    }
    check_all_purchases(c, &company, purpose).await?;
    Ok(result)
}

type FinanceFactsArc =
    Arc<std::sync::Mutex<Option<Box<dyn FinanceStartupFactsPort + Send>>>>;

struct FactsHold {
    facts: FinanceFactsArc,
    port: Option<Box<dyn FinanceStartupFactsPort + Send>>,
}

impl FactsHold {
    fn take(facts: &FinanceFactsArc) -> Self {
        let port = facts
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        Self {
            facts: facts.clone(),
            port,
        }
    }
}

impl Drop for FactsHold {
    fn drop(&mut self) {
        if let Some(port) = self.port.take() {
            let mut slot = self.facts.lock().unwrap_or_else(|error| error.into_inner());
            if slot.is_none() {
                *slot = Some(port);
            }
        }
    }
}

/// Production [`StartupCommandPort`]: one serializable Holding unit
/// per command, bound per registered Holding (`holding_id` feeds
/// the prerequisites/mapping `contextKey` tuples).
pub struct PgStartupCommandPort {
    pool: DatabasePool,
    holding_id: String,
    finance_facts: Option<FinanceFactsArc>,
}

impl PgStartupCommandPort {
    pub fn new(pool: DatabasePool, holding_id: impl Into<String>) -> Self {
        Self {
            pool,
            holding_id: holding_id.into(),
            finance_facts: None,
        }
    }

    pub fn with_finance_facts(
        pool: DatabasePool,
        holding_id: impl Into<String>,
        finance_facts: FinanceFactsArc,
    ) -> Self {
        Self {
            pool,
            holding_id: holding_id.into(),
            finance_facts: Some(finance_facts),
        }
    }
}

impl StartupCommandPort for PgStartupCommandPort {
    fn execute<'a>(
        &'a self,
        actor: &'a StartupWorkspaceActor,
        command: StartupCommand,
    ) -> StartupPortFuture<'a, StartupCommandResult> {
        Box::pin(async move {
            let holding_id = self.holding_id.clone();
            let actor = Arc::new(actor.clone());
            let finance_facts = self.finance_facts.clone();
            PgUnitOfWork::new(self.pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let command = command.clone();
                    let holding_id = holding_id.clone();
                    let finance_facts = finance_facts.clone();
                    Box::pin(async move {
                        let result = match &command {
                            StartupCommand::Chart { key, request } => {
                                let request_json =
                                    chart_request_json(&request.context_key, &request.input);
                                finance_command(&mut *connection, &FinanceCommand {
                                    holding_id: &holding_id,
                                    actor: &actor,
                                    input: &FinInput::Chart(&request.input),
                                    key: key.as_str(),
                                    context_key: &request.context_key,
                                    request_json: &request_json,
                                    operation: StartupAction::Charts.operation(),
                                    permission: "finance.write",
                                    writer_sql: CHART_WRITER_SQL,
                                })
                                .await?
                            }
                            StartupCommand::Account { key, request } => {
                                let request_json =
                                    account_request_json(&request.context_key, &request.input);
                                finance_command(&mut *connection, &FinanceCommand {
                                    holding_id: &holding_id,
                                    actor: &actor,
                                    input: &FinInput::Account(&request.input),
                                    key: key.as_str(),
                                    context_key: &request.context_key,
                                    request_json: &request_json,
                                    operation: StartupAction::Accounts.operation(),
                                    permission: "finance.write",
                                    writer_sql: ACCOUNT_WRITER_SQL,
                                })
                                .await?
                            }
                            StartupCommand::Period { key, request } => {
                                let request_json =
                                    period_request_json(&request.context_key, &request.input);
                                finance_command(&mut *connection, &FinanceCommand {
                                    holding_id: &holding_id,
                                    actor: &actor,
                                    input: &FinInput::Period(&request.input),
                                    key: key.as_str(),
                                    context_key: &request.context_key,
                                    request_json: &request_json,
                                    operation: StartupAction::Periods.operation(),
                                    permission: "finance.write",
                                    writer_sql: PERIOD_WRITER_SQL,
                                })
                                .await?
                            }
                            StartupCommand::Rate { key, request } => {
                                let request_json =
                                    rate_request_json(&request.context_key, &request.input);
                                finance_command(&mut *connection, &FinanceCommand {
                                    holding_id: &holding_id,
                                    actor: &actor,
                                    input: &FinInput::Rate(&request.input),
                                    key: key.as_str(),
                                    context_key: &request.context_key,
                                    request_json: &request_json,
                                    operation: StartupAction::Rates.operation(),
                                    permission: "finance.approve",
                                    writer_sql: RATE_WRITER_SQL,
                                })
                                .await?
                            }
                            StartupCommand::Mapping { key, input } => {
                                let mut hold = finance_facts.as_ref().map(FactsHold::take);
                                StartupCommandResult::Mapping(
                                    mapping_command(
                                        &mut *connection,
                                        &holding_id,
                                        &actor,
                                        input,
                                        key.as_str(),
                                        &mut hold,
                                    )
                                    .await?,
                                )
                            }
                            StartupCommand::Product { key, input } => {
                                StartupCommandResult::Product(
                                    master_command(
                                        &mut *connection,
                                        &actor,
                                        "products",
                                        key.as_str(),
                                        Some(input),
                                        None,
                                    )
                                    .await?,
                                )
                            }
                            StartupCommand::Warehouse { key, input } => {
                                StartupCommandResult::Warehouse(
                                    master_command(
                                        &mut *connection,
                                        &actor,
                                        "warehouses",
                                        key.as_str(),
                                        None,
                                        Some(input),
                                    )
                                    .await?,
                                )
                            }
                        };
                        Ok(result)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_units_match_ts_scale() {
        assert_eq!(decimal_units_18("1.0800"), decimal_units_18("1.08"));
        assert_eq!(decimal_units_18("150"), decimal_units_18("150.0"));
        assert_eq!(decimal_units_18("0"), Some(0));
        assert_eq!(decimal_units_18("0.000"), Some(0));
        assert_eq!(decimal_units_18("abc"), None);
        assert_eq!(decimal_units_18("1.1234567890123456789"), None);
    }

    #[test]
    fn minor_conversion_matches_amount_schema() {
        assert_eq!(decimal_to_minor("12"), Some(1200));
        assert_eq!(decimal_to_minor("12.3"), Some(1230));
        assert_eq!(decimal_to_minor("12.34"), Some(1234));
        assert_eq!(decimal_to_minor("12.345"), None);
    }

    #[test]
    fn iso_scales_from_catalogue() {
        assert_eq!(iso_scale("THB"), Some(Some(2)));
        assert_eq!(iso_scale("USD"), Some(Some(2)));
        assert_eq!(iso_scale("ZZZ"), None);
    }

    #[test]
    fn request_json_renders_defaults_in_schema_order() {
        let chart = chart_request_json(
            &"a".repeat(64),
            &ChartInput {
                name: "Main".to_owned(),
                base_currency: "THB".to_owned(),
                accounting_basis: "IFRS".to_owned(),
            },
        );
        assert_eq!(
            chart,
            format!(
                "{{\"expectedVersion\":0,\"contextKey\":\"{}\",\"input\":{{\"name\":\"Main\",\"baseCurrency\":\"THB\",\"accountingBasis\":\"IFRS\"}}}}",
                "a".repeat(64)
            )
        );
        let account = account_request_json(
            &"b".repeat(64),
            &AccountInput {
                chart_id: "chart-1".to_owned(),
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
                category: AccountCategory::Asset,
                parent_id: None,
                currency: None,
                is_control: false,
                control_kind: ControlKind::Bank,
            },
        );
        assert!(account.contains("\"isControl\":false,\"controlKind\":\"bank\""));
        assert!(!account.contains("parentId"));
        assert!(!account.contains("\"currency\""));
    }

    #[test]
    fn isolated_finance_writes_fail_closed_and_skip_foreign_locks() {
        assert!(finance_write_gate(FinanceFactsMode::LegacySharedDb).is_ok());
        let error = finance_write_gate(FinanceFactsMode::Isolated).unwrap_err();
        assert_eq!(error.code, "POS_FINANCE_WRITE_UNSUPPLIED");
        assert_eq!(
            legacy_finance_lock(FinanceFactsMode::Isolated, FINANCE_POSTING_READ_SQL),
            None
        );
        assert_eq!(
            legacy_finance_lock(FinanceFactsMode::Isolated, PRODUCT_DEFAULTS_SHARE_SQL),
            None
        );
        assert_eq!(
            legacy_finance_lock(FinanceFactsMode::LegacySharedDb, FINANCE_POSTING_READ_SQL),
            Some(FINANCE_POSTING_READ_SQL)
        );
        assert!(FINANCE_POSTING_READ_SQL.contains("finance_periods"));
        assert!(PRODUCT_DEFAULTS_SHARE_SQL.contains("finance_accounts"));
    }

    #[test]
    fn split_defaults_come_from_scoped_port_facts() {
        use crate::adapters::startup_port_facts::FinEditionFact;
        let facts = FinanceStartupFacts {
            company_id: "company".to_owned(),
            charts: vec![],
            chart_sources: vec![],
            accounts: vec![],
            account_sources: vec![],
            editions: vec![FinEditionFact {
                id: "ed-1".to_owned(),
                version: 2,
                status: "approved".to_owned(),
                source: "{\"company_id\":\"company\",\"chart_id\":\"chart-1\",\"currency\":\"THB\",\"receivable_account_id\":\"recv-1\",\"revenue_account_id\":\"rev-1\",\"tax_account_id\":\"tax-1\"}".to_owned(),
            }],
            effective: serde_json::json!({"approved_sales_defaults_id": "ed-1"}),
            money: vec![],
            history: vec![],
        };
        let row = defaults_from_facts(&facts, "company").unwrap().unwrap();
        assert_eq!(row.chart_id, "chart-1");
        assert_eq!(row.currency, "THB");
        assert_eq!(row.receivable_account_id, "recv-1");
        assert_eq!(row.revenue_account_id, "rev-1");
        assert_eq!(row.tax_account_id.as_deref(), Some("tax-1"));
        let error = defaults_from_facts(&facts, "other-company")
            .err()
            .expect("foreign company must fail");
        assert_eq!(error.code, "POS_STARTUP_UNAVAILABLE");
        let mut foreign = facts.clone();
        foreign.editions[0].source = foreign.editions[0]
            .source
            .replace("\"company_id\":\"company\"", "\"company_id\":\"other-company\"");
        assert!(foreign.editions[0].source.contains("\"company_id\":\"other-company\""));
        let error = defaults_from_facts(&foreign, "company")
            .err()
            .expect("foreign edition company must fail");
        assert_eq!(error.code, "POS_STARTUP_UNAVAILABLE");
        let mut pending = facts;
        pending.editions[0].status = "pending".to_owned();
        assert!(defaults_from_facts(&pending, "company").unwrap().is_none());
    }

    #[test]
    fn lock_and_receipt_literals_are_registered_shapes() {
        assert_eq!(
            SETTLEMENT_SQL,
            "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE"
        );
        assert_eq!(
            CHART_WRITER_SQL,
            "LOCK TABLE finance_charts IN SHARE ROW EXCLUSIVE MODE"
        );
        assert_eq!(
            RATE_WRITER_SQL,
            "LOCK TABLE company_fx_rates IN SHARE ROW EXCLUSIVE MODE"
        );
        assert!(COMMERCE_RECEIPT_RECORD_SQL.contains("record_id=$3"));
        assert!(RECEIPT_IMAGE_SQL.contains("r.record_id=$4"));
        assert!(REPLAY_RECEIPT_SQL.contains("actor_id"));
        assert!(REPLAY_RECEIPT_SQL.contains("record_id"));
        assert!(REPLAY_RECEIPT_SQL.contains("companyId"));
        assert_eq!(
            BOOK_PROJECTION_IMMEDIATE_SQL,
            "SET CONSTRAINTS finance_book_projection IMMEDIATE"
        );
    }

    #[test]
    fn replay_receipt_binds_persisted_scope_before_decode() {
        let actor = StartupWorkspaceActor {
            company_id: "company-1".to_owned(),
            user_id: "user-1".to_owned(),
            ..Default::default()
        };
        let operation = "finance.chart.create";
        let record_id = "chart-key-1";
        let hash = "a".repeat(64);
        let row = |actor_id: &str, company_id: Option<&str>| ReceiptRow {
            operation: operation.to_owned(),
            actor_id: actor_id.to_owned(),
            record_id: record_id.to_owned(),
            company_id: company_id.map(str::to_owned),
            request_hash: hash.clone(),
            result_json: "{}".to_owned(),
        };
        let own = row("user-1", Some("company-1"));
        assert!(receipt_bound(&own, &actor, operation, record_id, &hash));
        assert!(!receipt_bound(
            &row("user-2", Some("company-1")),
            &actor,
            operation,
            record_id,
            &hash
        ));
        assert!(!receipt_bound(
            &row("user-1", Some("company-2")),
            &actor,
            operation,
            record_id,
            &hash
        ));
        assert!(!receipt_bound(
            &row("user-1", None),
            &actor,
            operation,
            record_id,
            &hash
        ));
        assert!(!receipt_bound(
            &own,
            &actor,
            "finance.account.create",
            record_id,
            &hash
        ));
        assert!(!receipt_bound(
            &own,
            &actor,
            operation,
            "chart-other",
            &hash
        ));
        assert!(!receipt_bound(
            &own,
            &actor,
            operation,
            record_id,
            &"b".repeat(64)
        ));
    }
}
