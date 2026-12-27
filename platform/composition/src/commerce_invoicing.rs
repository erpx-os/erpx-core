//! Composition backend for native Commerce invoicing
//! (`POST /commerce/fulfillments/{id}/invoice`,
//! `POST /commerce/invoices/{id}/settle`, Slice C1 rows 11-12).
//!
//! The HTTP transport, strict domain parses and the owner SQL cores
//! live in `erpx-commerce-server` (`commerce_invoicing_http` /
//! `commerce_invoicing`); this backend supplies everything the TS
//! orchestration (`invoiceFulfillment` / `settleInvoice` /
//! `prepareInvoiceSettlement`) did around them: the retained Account
//! session proof (the finance posting-prerequisites session/purchase
//! adapters reused as-is, Slice B D1), production-module enablement
//! by resolved kind, purchased-capability verdicts (TS boundary:
//! kind capability + financial capability, purpose settle-existing,
//! history on replay), effective settings, money snapshots, the
//! `finance_invoices` row, the supplier-bill handoff steps, the
//! settlement journal/payment/allocation rows, expense-claim
//! effects, the payment-slip attachment binding and the customer
//! receipt issue. Every operation runs on one serializable Holding
//! unit; the owner cores re-check receipt, versions and amounts
//! inside the same unit before linking/settling.
//!
//! Lead decisions taken here (OC104 §2/§10): D-C1a the invoice result
//! is `{id, invoiceId}` only (owner strips totals); D-C1b the backend
//! inserts the invoice row (and, for a matched supplier bill, the
//! receipt links) in the same unit BEFORE calling the owner, which
//! tolerates sources pre-linked to this command's invoice at
//! expected+1. Purchase capabilities were verified against the TS
//! boundary (`adapters/commerce.ts` wrappers: purpose
//! settle-existing, `finance.write`, financial scope by kind).
//!
//! Payment-slip owner bindings (follow-up to the OC117 NO-GO):
//! the authorize gate's document-history and invoice-flow ports
//! are now bound in this file — document history through the
//! backend's landed purchase port plus the
//! `ERPX_FINANCE_PACKAGE_ENFORCEMENT` mode, flow through the
//! Finance `resolve_invoice_payment_flow` facade with Records /
//! People external facts. The marker/finance-read/snapshot/
//! payable/status checks still run inline here (the Finance
//! `invoice_payment_owner` facade order differs and its
//! native-service rejection needs request plumbing this backend
//! does not carry); only the former fail-closed tail is replaced.
//!
//! Accepted parity divergences (Slice A/B style): query strings are
//! 422 `COMMERCE_INVOICING_REQUEST_INVALID`, present-mismatched
//! Origin is 403, schema violations are 422 family codes and are
//! parsed before session work, package enforcement is read Enforced
//! (Slice B precedent), receipt probe runs after the read-only
//! kind/scope reads it needs for the verdict, and TS command-guard
//! assertion failures (unhandled DB 23514 in TS) surface here as
//! named 409 conflicts.
use erpx_collaboration_server::public::notification_statement::supplier_bill_notification_statement;
use erpx_commerce_server::public::commerce_invoicing::{
    InvoiceFromDeliveryInput, SettleInvoice, SettlementInput,
    invoice_fulfillment as owner_invoice_fulfillment, parse_invoice_from_delivery,
    parse_settlement, settle_invoice as owner_settle_invoice, settleable,
};
use erpx_commerce_server::public::commerce_invoicing_http::{
    CommerceInvoicingHttpBackend, CommerceInvoicingHttpFuture, CommerceInvoicingHttpRequest,
    CommerceInvoicingHttpTarget, commerce_invoicing_http_router,
};
use erpx_commercial_server::public::asset_package_mode::{
    ResolvedPackageEnvironment, resolve_assets_package_mode,
};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_finance_server::public::FinanceActor;
use erpx_finance_server::public::document_history::{
    FINANCE_DOCUMENT_FOUNDATIONS, FinanceCapabilityPurpose, FinanceDocumentHistoryActor,
    FinanceDocumentHistoryPorts, FinanceDocumentKind, FinanceEnforcementMode,
    FinancePurchasedAccess, require_finance_document_history,
};
use erpx_finance_server::public::finance_owner_write_adapter::statement_sql;
use erpx_finance_server::public::invoice_payment_flow::{
    InvoicePaymentExternalFactsPort, resolve_invoice_payment_flow,
};
use erpx_finance_server::public::money_snapshot::{MoneySnapshotInput, prepare_money_snapshot};
use erpx_finance_server::public::native_finance_read::{
    FINANCE_RD_INVOICE_PAYMENT_NATIVE_MARKER, RD_INVOICE2_INVOICE_SNAPSHOT, read_statement,
};
use erpx_finance_server::public::native_r3_posting_prereq::{
    PostingPrereqPurchasePort, PostingPrereqSession, PostingPrereqSessionPort, PurchaseVerdict,
};
use erpx_finance_server::public::service_receipt::issue_customer_receipt;
use erpx_identity_access_server::public::AccountPolicy;
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis, UserId,
};
use erpx_pms_server::public::feature_availability::assert_production_module_enabled_pg;
use erpx_procurement_server::public::supplier_bill_handoff::{
    BillHandoffBill, handoff_requirement, require_invoice_handoff,
};
use erpx_workflow_server::public::flow_resolution::{
    BLOCKER_INELIGIBLE_PRIMARY, BLOCKER_NO_ELIGIBLE, BLOCKER_REPAIR, BLOCKER_SELECT_PRIMARY,
    FlowResolutionActor, InvoiceRequestFact,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::sync::Arc;

type PgResult<T> = Result<T, PgTransactionError<BusinessError>>;

// Domain operation spellings (`domain/commerce_invoicing.rs` consts).
const INVOICE_OPERATION: &str = "commerce.invoice.create";
const SETTLE_OPERATION: &str = "commerce.invoice.settle";
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

// TS `finance_rd_commerce_settings_image` (`?` -> `$1`), Slice A/B precedent.
const EFFECTIVE_SQL: &str = "SELECT s.*,c.base_currency,d.id approved_sales_defaults_id,COALESCE(d.receivable_account_id,s.receivable_account_id) receivable_account_id,COALESCE(d.revenue_account_id,s.revenue_account_id) revenue_account_id,CASE WHEN d.id IS NOT NULL THEN d.tax_account_id ELSE s.output_tax_account_id END output_tax_account_id FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) s JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id AND c.status='active' LEFT JOIN finance_sales_defaults d ON d.company_id=s.company_id AND d.chart_id=s.chart_id AND d.currency=s.currency AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) WHERE s.company_id=$1";
// TS `finance_rd_commerce_sales_defaults` fallback (`?` -> `$1`), Slice A precedent.
const SALES_DEFAULTS_SQL: &str = "SELECT d.company_id,d.chart_id,d.currency,c.base_currency,d.id approved_sales_defaults_id,d.receivable_account_id,d.revenue_account_id,d.tax_account_id output_tax_account_id,NULL::text inventory_account_id,NULL::text cogs_account_id,NULL::text clearing_account_id,NULL::text payable_account_id,NULL::text input_tax_account_id,NULL::text cash_account_id FROM finance_sales_defaults d JOIN finance_charts c ON c.id=d.chart_id AND c.company_id=d.company_id AND c.status='active' WHERE d.company_id=$1 AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) ORDER BY d.created_at DESC,d.id LIMIT 1";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_INVOICING_UNAVAILABLE",
        "The Commerce invoicing service is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn conflict409(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn invalid422(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn source_changed() -> BusinessError {
    conflict409(
        "INVOICING_SOURCE_CHANGED",
        "The original invoicing source changed before completion.",
    )
}

fn sha256_hex(preimage: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(preimage.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn text(row: &sqlx::postgres::PgRow, key: &str) -> PgResult<String> {
    row.try_get::<String, _>(key)
        .map_err(|_| PgTransactionError::Business(unavailable()))
}

fn opt_text(row: &sqlx::postgres::PgRow, key: &str) -> PgResult<Option<String>> {
    row.try_get::<Option<String>, _>(key)
        .map_err(|_| PgTransactionError::Business(unavailable()))
}

fn integer(row: &sqlx::postgres::PgRow, key: &str) -> PgResult<i64> {
    row.try_get::<i64, _>(key)
        .map_err(|_| PgTransactionError::Business(unavailable()))
}

fn truthy(row: &sqlx::postgres::PgRow, key: &str) -> bool {
    if let Ok(Some(value)) = row.try_get::<Option<bool>, _>(key) {
        return value;
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(key) {
        return value != 0;
    }
    matches!(row.try_get::<Option<String>, _>(key), Ok(Some(value)) if value == "true" || value == "t")
}

async fn assert_modules(
    connection: &mut PgConnection,
    company_id: &str,
    modules: &[&str],
) -> PgResult<()> {
    for module in modules {
        assert_production_module_enabled_pg(connection, company_id, module)
            .await
            .map_err(business)?;
    }
    Ok(())
}

fn access_for<'a>(
    accesses: &'a BTreeMap<String, FinancePurchasedAccess>,
    capability: &str,
) -> PgResult<&'a FinancePurchasedAccess> {
    accesses
        .get(capability)
        .ok_or_else(|| PgTransactionError::Business(unavailable()))
}

fn purpose_flag(
    access: &FinancePurchasedAccess,
    purpose: FinanceCapabilityPurpose,
) -> (bool, &str) {
    match purpose {
        FinanceCapabilityPurpose::History => (access.history, &access.codes.history),
        FinanceCapabilityPurpose::NewWork => (access.new_work, &access.codes.new_work),
        FinanceCapabilityPurpose::SettleExisting => {
            (access.settle_existing, &access.codes.settle_existing)
        }
    }
}

fn denial_code(code: &str) -> &'static str {
    match code {
        "PACKAGE_DRAINING" => "PACKAGE_DRAINING",
        "PACKAGE_INACTIVE" => "PACKAGE_INACTIVE",
        "DEPENDENCY_REQUIRED" => "DEPENDENCY_REQUIRED",
        _ => "PACKAGE_REQUIRED",
    }
}

/// First-denial verdict in capability order (TS `checkPurchasedCapability`).
fn purchase_verdict(
    accesses: &BTreeMap<String, FinancePurchasedAccess>,
    capabilities: &[&str],
    purpose: FinanceCapabilityPurpose,
) -> PgResult<PurchaseVerdict> {
    for capability in capabilities {
        let (flag, code) = purpose_flag(access_for(accesses, capability)?, purpose);
        if !flag {
            return Ok(PurchaseVerdict::from_access(false, denial_code(code)));
        }
    }
    Ok(PurchaseVerdict::granted())
}

/// TS purchase-boundary kind capability (`purchase-boundary.ts`).
fn kind_capability(kind: &str) -> &'static str {
    match kind {
        "purchase" => "supply.purchasing",
        "quote" => "sales.quotes",
        _ => "sales.orders",
    }
}

/// TS purchase-boundary financial capability for invoicing commands.
fn financial_capability(kind: &str) -> &'static str {
    if kind == "purchase" {
        "finance.inventory-valuation"
    } else {
        "finance.sales-posting"
    }
}

async fn verdict(
    purchases: &Arc<dyn PostingPrereqPurchasePort>,
    connection: &mut PgConnection,
    company_id: &str,
    kind: &str,
    replay: bool,
) -> PgResult<()> {
    let capabilities = [kind_capability(kind), financial_capability(kind)];
    let accesses = purchases
        .read_purchased_accesses(
            connection,
            FinanceEnforcementMode::Enforced,
            company_id,
            &capabilities,
        )
        .await?;
    let purpose = if replay {
        FinanceCapabilityPurpose::History
    } else {
        FinanceCapabilityPurpose::SettleExisting
    };
    purchase_verdict(&accesses, &capabilities, purpose)?
        .require()
        .map_err(PgTransactionError::Business)
}

/// Owner-identical receipt probe (`commerce_invoicing::receipt` read):
/// returns the stored result after hash verification, `None` on miss.
async fn receipt_probe(
    connection: &mut PgConnection,
    key: &str,
    operation: &str,
    record_id: &str,
    actor_id: &str,
    company_id: &str,
    request_hash: &str,
) -> PgResult<Option<Value>> {
    let text: Option<String> = sqlx::query_scalar(
        "SELECT to_jsonb(r)::text FROM command_receipts r WHERE command_id=$1 AND operation=$2 \
         AND record_id=$3 AND actor_id=$4 AND authority_json::jsonb->>'companyId'=$5",
    )
    .bind(key)
    .bind(operation)
    .bind(record_id)
    .bind(actor_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await?;
    match text {
        Some(raw) => {
            let value: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
            if value.get("request_hash").and_then(Value::as_str) != Some(request_hash) {
                return Err(PgTransactionError::Business(source_changed()));
            }
            let result: Value = value
                .get("result_json")
                .and_then(Value::as_str)
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);
            Ok(Some(result))
        }
        None => Ok(None),
    }
}

fn sql_literal(value: &Value) -> PgResult<String> {
    let unavailable = || PgTransactionError::Business(unavailable());
    Ok(match value {
        Value::Null => "NULL".to_owned(),
        Value::Bool(flag) => {
            if *flag {
                "TRUE".to_owned()
            } else {
                "FALSE".to_owned()
            }
        }
        Value::Number(number) => number.to_string(),
        Value::String(text) => {
            if text.contains('\0') {
                return Err(unavailable());
            }
            format!("'{}'", text.replace('\'', "''"))
        }
        Value::Array(_) | Value::Object(_) => {
            let text = value.to_string();
            if text.contains('\0') {
                return Err(unavailable());
            }
            format!("'{}'", text.replace('\'', "''"))
        }
    })
}

/// Execute one owner-registered `?`-placeholder statement by literal
/// interpolation (Finance owner-write executor precedent). The SQL
/// text is an owner constant; only value positions are caller data.
async fn exec_interpolated(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> PgResult<u64> {
    let mut rendered = String::with_capacity(sql.len() + values.len() * 8);
    let mut values = values.iter();
    for character in sql.chars() {
        if character == '?' {
            let value = values
                .next()
                .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            rendered.push_str(&sql_literal(value)?);
        } else {
            rendered.push(character);
        }
    }
    if values.next().is_some() {
        return Err(PgTransactionError::Business(unavailable()));
    }
    let result = sqlx::raw_sql(sqlx::AssertSqlSafe(rendered.as_str()))
        .execute(&mut *connection)
        .await?;
    Ok(result.rows_affected())
}

async fn exec_finance_kind(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> PgResult<u64> {
    let sql = statement_sql(kind, values.len())
        .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
    exec_interpolated(connection, &sql, values).await
}

fn bind_all<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &'q [Value],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    query = query.persistent(false);
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Number(number) => query.bind(number.as_i64().unwrap_or(0)),
            Value::Bool(flag) => query.bind(*flag),
            Value::Null => query.bind(Option::<i64>::None),
            _ => query.bind(value.to_string()),
        };
    }
    query
}

/// Execute one Files owner statement (`$n` binds from `files_wave1b::sql`).
async fn exec_files_kind(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> PgResult<u64> {
    let sql = erpx_files_server::public::files_wave1b::sql(kind)
        .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
    let result = bind_all(sqlx::query(sql), values)
        .execute(&mut *connection)
        .await?;
    Ok(result.rows_affected())
}

/// Evaluate one copied guard condition (`$n` binds) on this unit.
async fn guard_true(
    connection: &mut PgConnection,
    condition: &str,
    values: &[Value],
) -> PgResult<bool> {
    let sql = format!("SELECT COALESCE(({condition}), false)");
    let row = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), values)
        .fetch_one(&mut *connection)
        .await?;
    Ok(row.try_get::<bool, _>(0)?)
}

/// Renumber a registered `?`-placeholder plan to `$n` binds.
fn renumbered(plan_sql: &str) -> String {
    let mut out = String::with_capacity(plan_sql.len() + 8);
    let mut index = 0usize;
    for ch in plan_sql.chars() {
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

struct FixedClock(TimestampMillis);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

/// TS `commerceMoney`: the Finance `snapshotMoney` plan persisted in-unit.
async fn money_snapshot(
    connection: &mut PgConnection,
    company_id: &str,
    input: MoneySnapshotInput,
    now: i64,
) -> PgResult<()> {
    if !(-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&input.amount_units) {
        return Err(PgTransactionError::Business(invalid422(
            "MONEY_OVERFLOW",
            "The commerce amount exceeds supported ledger precision.",
        )));
    }
    let company = CompanyId::new(company_id.to_owned())
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    let prepared = prepare_money_snapshot(
        connection,
        &company,
        MoneySnapshotInput {
            currency_scale: Some(2),
            ..input
        },
        &FixedClock(TimestampMillis::new(now)),
    )
    .await?;
    prepared.persist(connection).await?;
    Ok(())
}

struct Settings {
    chart_id: String,
    currency: String,
    receivable_account_id: Option<String>,
    payable_account_id: Option<String>,
    revenue_account_id: Option<String>,
    clearing_account_id: Option<String>,
    input_tax_account_id: Option<String>,
    output_tax_account_id: Option<String>,
    cash_account_id: Option<String>,
    approved_sales_defaults_id: Option<String>,
}

/// TS `settings()`: effective joined settings, else approved sales
/// defaults, else 409 `COMMERCE_SETUP_REQUIRED`.
async fn read_settings(connection: &mut PgConnection, company_id: &str) -> PgResult<Settings> {
    let row = sqlx::query(EFFECTIVE_SQL)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    let row = match row {
        Some(row) => row,
        None => match sqlx::query(SALES_DEFAULTS_SQL)
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await?
        {
            Some(row) => row,
            None => {
                return Err(PgTransactionError::Business(conflict409(
                    "COMMERCE_SETUP_REQUIRED",
                    "Configure the company posting accounts before processing orders.",
                )));
            }
        },
    };
    Ok(Settings {
        chart_id: text(&row, "chart_id")?,
        currency: text(&row, "currency")?,
        receivable_account_id: opt_text(&row, "receivable_account_id")?,
        payable_account_id: opt_text(&row, "payable_account_id")?,
        revenue_account_id: opt_text(&row, "revenue_account_id")?,
        clearing_account_id: opt_text(&row, "clearing_account_id")?,
        input_tax_account_id: opt_text(&row, "input_tax_account_id")?,
        output_tax_account_id: opt_text(&row, "output_tax_account_id")?,
        cash_account_id: opt_text(&row, "cash_account_id")?,
        approved_sales_defaults_id: opt_text(&row, "approved_sales_defaults_id")?,
    })
}

struct OrderRow {
    id: String,
    kind: String,
    party_id: Option<String>,
    currency: String,
}

/// TS `orderRow`: workspace-scoped order read, else 404 `ORDER_NOT_FOUND`.
async fn read_order(
    connection: &mut PgConnection,
    session: &PostingPrereqSession,
    order_id: &str,
) -> PgResult<OrderRow> {
    let company_id = session.actor.company_id.as_str();
    let row = sqlx::query(
        "SELECT id,kind,party_id,currency FROM commerce_orders \
         WHERE id=$1 AND company_id=$2 \
         AND ($3::text IS NULL OR branch_id=$3) \
         AND ($4::text IS NULL OR department_id=$4)",
    )
    .bind(order_id)
    .bind(company_id)
    .bind(session.actor.branch_id.as_deref())
    .bind(session.actor.department_id.as_deref())
    .fetch_optional(&mut *connection)
    .await?;
    match row {
        Some(row) => Ok(OrderRow {
            id: text(&row, "id")?,
            kind: text(&row, "kind")?,
            party_id: opt_text(&row, "party_id")?,
            currency: text(&row, "currency")?,
        }),
        None => Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::NotFound,
            "ORDER_NOT_FOUND",
            "Order not found in this workspace.",
        ))),
    }
}

struct Fulfillment {
    id: String,
    order_id: String,
    journal_id: Option<String>,
    invoice_id: Option<String>,
    version: i64,
    fulfillment_date: String,
    completion_kind: String,
}

async fn read_fulfillment(
    connection: &mut PgConnection,
    fulfillment_id: &str,
) -> PgResult<Option<Fulfillment>> {
    let row = sqlx::query(
        "SELECT id,order_id,journal_id,invoice_id,version,fulfillment_date,completion_kind \
         FROM commerce_fulfillments WHERE id=$1",
    )
    .bind(fulfillment_id)
    .fetch_optional(&mut *connection)
    .await?;
    match row {
        Some(row) => Ok(Some(Fulfillment {
            id: text(&row, "id")?,
            order_id: text(&row, "order_id")?,
            journal_id: opt_text(&row, "journal_id")?,
            invoice_id: opt_text(&row, "invoice_id")?,
            version: integer(&row, "version")?,
            fulfillment_date: text(&row, "fulfillment_date")?,
            completion_kind: text(&row, "completion_kind")?,
        })),
        None => Ok(None),
    }
}

fn same_person(session: &PostingPrereqSession, user_id: Option<&str>) -> bool {
    match user_id {
        Some(id) => {
            session.actor.user_id == id || session.person_user_ids.iter().any(|person| person == id)
        }
        None => false,
    }
}

/// TS `GL-${journalId.slice(-36)}` journal number.
fn journal_number(journal_id: &str) -> String {
    let tail: String = journal_id
        .chars()
        .rev()
        .take(36)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("GL-{tail}")
}

/// TS invoice number suffix (`INV|BILL-${sha256(key)[0..24]}` upper-case).
fn invoice_number(kind: &str, key: &str) -> String {
    let digest = sha256_hex(key);
    format!("{kind}-{}", digest[..24].to_uppercase())
}

fn require_finance_write(session: &PostingPrereqSession) -> PgResult<()> {
    if session.has_permission("finance.write") {
        Ok(())
    } else {
        Err(PgTransactionError::Business(permission_required()))
    }
}

struct MatchedBill {
    subtotal_minor: i64,
    tax_minor: i64,
    currency: String,
    clearing_account_id: Option<String>,
    payable_account_id: Option<String>,
    tax_account_id: Option<String>,
    version: i64,
    receipts: Vec<(String, i64)>,
}

/// TS `supplierBillInvoiceHandoff` (payable invoicing): resolve the
/// approved bill match for the primary fulfillment, or `None` when
/// no history/policy requires one. Steps run after the invoice row.
async fn resolve_supplier_bill(
    connection: &mut PgConnection,
    session: &PostingPrereqSession,
    fulfillment_id: &str,
    input: &InvoiceFromDeliveryInput,
) -> PgResult<Option<MatchedBill>> {
    let company_id = session.actor.company_id.as_str();
    let history: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM procurement_bill_match_receipts WHERE fulfillment_id=$1)",
    )
    .bind(fulfillment_id)
    .fetch_one(&mut *connection)
    .await?;
    let required: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM procurement_invoice_policies WHERE company_id=$1 AND matching_mode='required')",
    )
    .bind(company_id)
    .fetch_one(&mut *connection)
    .await?;
    let Some(match_id) = handoff_requirement(history, required, input.match_id.as_deref())
        .map_err(PgTransactionError::Business)?
    else {
        return Ok(None);
    };
    let match_id = match_id.as_str();
    // TS `get()` authorizeRead carries `finance.read`.
    if !session.has_permission("finance.read") {
        return Err(PgTransactionError::Business(permission_required()));
    }
    let bill = sqlx::query(
        "SELECT m.id,m.fulfillment_id,m.status,m.quantity_matches,m.invoice_date,m.due_date,\
         m.subtotal_minor,m.tax_minor,m.currency,m.clearing_account_id,m.payable_account_id,\
         m.tax_account_id,m.supplier_id,m.expected_subtotal_minor,m.variance_account_id,m.version \
         FROM procurement_bill_matches m \
         WHERE m.id=$1 AND m.company_id=$2 \
         AND ($3::text IS NULL OR m.branch_id=$3) \
         AND ($4::text IS NULL OR m.department_id=$4)",
    )
    .bind(match_id)
    .bind(company_id)
    .bind(session.actor.branch_id.as_deref())
    .bind(session.actor.department_id.as_deref())
    .fetch_optional(&mut *connection)
    .await?;
    let Some(bill) = bill else {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::NotFound,
            "SUPPLIER_BILL_NOT_FOUND",
            "Supplier invoice review not found in this scope.",
        )));
    };
    let receipts: Vec<(String, i64)> = sqlx::query(
        "SELECT id,captured_version FROM procurement_bill_match_receipts WHERE match_id=$1 ORDER BY id",
    )
    .bind(match_id)
    .fetch_all(&mut *connection)
    .await?
    .iter()
    .map(|row| {
        (
            row.try_get::<String, _>("id").unwrap_or_default(),
            row.try_get::<i64, _>("captured_version").unwrap_or(0),
        )
    })
    .collect();
    let clearing_account_id = opt_text(&bill, "clearing_account_id")?;
    let payable_account_id = opt_text(&bill, "payable_account_id")?;
    let tax_account_id = opt_text(&bill, "tax_account_id")?;
    let subtotal_minor = integer(&bill, "subtotal_minor")?;
    let tax_minor = integer(&bill, "tax_minor")?;
    let currency = text(&bill, "currency")?;
    let version = integer(&bill, "version")?;
    require_invoice_handoff(
        &BillHandoffBill {
            fulfillment_id: text(&bill, "fulfillment_id")?,
            status: text(&bill, "status")?,
            quantity_matches: truthy(&bill, "quantity_matches"),
            invoice_date: text(&bill, "invoice_date")?,
            due_date: text(&bill, "due_date")?,
            currency: currency.clone(),
            supplier_id: text(&bill, "supplier_id")?,
            expected_subtotal_minor: integer(&bill, "expected_subtotal_minor")?,
            subtotal_minor,
            tax_minor,
            clearing_account_id: clearing_account_id.clone().unwrap_or_default(),
            payable_account_id: payable_account_id.clone().unwrap_or_default(),
            tax_account_id: tax_account_id.clone().unwrap_or_default(),
            variance_account_id: opt_text(&bill, "variance_account_id")?,
        },
        receipts.len(),
        fulfillment_id,
        &input.date,
        &input.due_date,
    )
    .map_err(PgTransactionError::Business)?;
    Ok(Some(MatchedBill {
        subtotal_minor,
        tax_minor,
        currency,
        clearing_account_id,
        payable_account_id,
        tax_account_id,
        version,
        receipts,
    }))
}

/// TS `stageInvoice` steps after the invoice row: handoff/receipt
/// guards, receipt fulfillment links, bill invoiced flip, event and
/// the supplier-bill notification statement.
struct StageBill<'a> {
    session: &'a PostingPrereqSession,
    matched: &'a MatchedBill,
    match_id: &'a str,
    fulfillment_id: &'a str,
    match_version: i64,
    invoice_id: &'a str,
    key: &'a str,
    now: i64,
}

async fn stage_supplier_bill(connection: &mut PgConnection, bill: StageBill<'_>) -> PgResult<()> {
    let StageBill {
        session,
        matched,
        match_id,
        fulfillment_id,
        match_version,
        invoice_id,
        key,
        now,
    } = bill;
    let company_id = session.actor.company_id.clone();
    let guard = guard_true(
        connection,
        "EXISTS(SELECT 1 FROM procurement_bill_matches WHERE id=$1 AND company_id=$2 AND fulfillment_id=$3 AND status='approved' AND version=$4 AND invoice_id IS NULL)",
        &[
            json!(match_id),
            json!(company_id),
            json!(fulfillment_id),
            json!(match_version),
        ],
    )
    .await?;
    if !guard {
        return Err(PgTransactionError::Business(conflict409(
            "SUPPLIER_BILL_MATCH_REQUIRED",
            "Use the approved review, its primary receipt and its invoice dates.",
        )));
    }
    for (receipt_id, _) in &matched.receipts {
        let guard = guard_true(
            connection,
            "EXISTS(SELECT 1 FROM procurement_bill_match_receipts br JOIN commerce_fulfillments f ON f.id=br.fulfillment_id WHERE br.id=$1 AND br.match_id=$2 AND br.active=TRUE AND f.version=br.captured_version AND f.invoice_id IS NULL)",
            &[json!(receipt_id), json!(match_id)],
        )
        .await?;
        if !guard {
            return Err(PgTransactionError::Business(conflict409(
                "SUPPLIER_BILL_MATCH_REQUIRED",
                "Use the approved review, its primary receipt and its invoice dates.",
            )));
        }
    }
    let links: Vec<String> = sqlx::query_scalar(
        "SELECT fulfillment_id FROM procurement_bill_match_receipts WHERE match_id=$1 AND active=TRUE",
    )
    .bind(match_id)
    .fetch_all(&mut *connection)
    .await?;
    for link_id in &links {
        sqlx::query("UPDATE commerce_fulfillments SET invoice_id=$1,version=version+1 WHERE id=$2")
            .bind(invoice_id)
            .bind(link_id)
            .execute(&mut *connection)
            .await?;
    }
    sqlx::query(
        "UPDATE procurement_bill_matches SET status='invoiced',invoice_id=$1,version=version+1,updated_at=$2 WHERE id=$3",
    )
    .bind(invoice_id)
    .bind(now)
    .bind(match_id)
    .execute(&mut *connection)
    .await?;
    let note = format!(
        "Draft invoice {invoice_id} prepared from {} receipt(s) for independent GL posting",
        matched.receipts.len()
    );
    sqlx::query("INSERT INTO procurement_bill_match_events VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(format!("bill-event-{key}"))
        .bind(match_id)
        .bind(matched.version + 1)
        .bind("invoice-created")
        .bind(session.actor.user_id.as_str())
        .bind(note)
        .bind(now)
        .execute(&mut *connection)
        .await?;
    let company =
        CompanyId::new(company_id).map_err(|_| PgTransactionError::Business(unavailable()))?;
    let statement =
        supplier_bill_notification_statement(connection, &company, match_id, key).await?;
    exec_interpolated(connection, &statement.sql, &statement.values).await?;
    Ok(())
}

struct InvoiceUnit<'a> {
    purchases: &'a Arc<dyn PostingPrereqPurchasePort>,
    session: PostingPrereqSession,
    raw: Value,
    input: InvoiceFromDeliveryInput,
    key: String,
    fulfillment_id: String,
    now: i64,
}

async fn invoice_unit(connection: &mut PgConnection, unit: InvoiceUnit<'_>) -> PgResult<Value> {
    let InvoiceUnit {
        purchases,
        session,
        raw,
        input,
        key,
        fulfillment_id,
        now,
    } = unit;
    require_finance_write(&session)?;
    let company_id = session.actor.company_id.clone();
    let user_id = session.actor.user_id.clone();
    let primary = match read_fulfillment(connection, &fulfillment_id).await? {
        Some(row) => row,
        None => {
            return Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::NotFound,
                "DELIVERY_NOT_FOUND",
                "Delivery or service completion not found.",
            )));
        }
    };
    let order = read_order(connection, &session, &primary.order_id).await?;
    let payable = order.kind == "purchase";
    // Sources: distinct, one order; payable forbids additional sources.
    let mut sources: Vec<(Fulfillment, i64)> = vec![(primary, input.expected_version)];
    for additional in &input.additional_fulfillments {
        if payable || sources.iter().any(|(row, _)| row.id == additional.id) {
            return Err(PgTransactionError::Business(invalid422(
                "INVOICE_SOURCES_INVALID",
                "Combine distinct sales completions from one order.",
            )));
        }
        let row = read_fulfillment(connection, &additional.id).await?;
        let row = match row {
            Some(row) if row.order_id == order.id => row,
            _ => {
                return Err(PgTransactionError::Business(invalid422(
                    "INVOICE_SOURCES_INVALID",
                    "All completions must belong to this sales order.",
                )));
            }
        };
        sources.push((row, additional.expected_version));
    }
    let kind_module = if payable { "procurement" } else { "sales" };
    assert_modules(connection, &company_id, &[kind_module, "finance"]).await?;
    let invoice_id = format!("invoice-{key}");
    let request_hash =
        sha256_hex(&json!({"fulfillmentId": fulfillment_id, "input": raw}).to_string());
    let replay = receipt_probe(
        connection,
        &key,
        INVOICE_OPERATION,
        &fulfillment_id,
        &user_id,
        &company_id,
        &request_hash,
    )
    .await?;
    verdict(
        purchases,
        connection,
        &company_id,
        &order.kind,
        replay.is_some(),
    )
    .await?;
    if let Some(result) = replay {
        return Ok(result);
    }
    let mut subtotal: i64 = 0;
    let mut tax: i64 = 0;
    for (source, expected_version) in &sources {
        if source.version != *expected_version || source.invoice_id.is_some() {
            return Err(PgTransactionError::Business(conflict409(
                "VERSION_CONFLICT",
                "A completion changed or is already invoiced. Refresh the order.",
            )));
        }
        if source.completion_kind != "service" {
            let posted = match source.journal_id.as_deref() {
                Some(journal_id) => {
                    sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM finance_journals WHERE id=$1 AND company_id=$2 AND status='posted')",
                    )
                    .bind(journal_id)
                    .bind(&company_id)
                    .fetch_one(&mut *connection)
                    .await?
                }
                None => false,
            };
            if !posted {
                return Err(PgTransactionError::Business(conflict409(
                    "STOCK_GL_REQUIRED",
                    "An accountant must review and post the goods movement GL before invoicing.",
                )));
            }
        }
        if input.due_date < input.date || input.date < source.fulfillment_date {
            return Err(PgTransactionError::Business(invalid422(
                "INVALID_DATES",
                "Invoice and due dates must follow every completion date.",
            )));
        }
        let amounts = sqlx::query(
            "SELECT COALESCE(SUM(subtotal_minor),0) subtotal,COALESCE(SUM(tax_minor),0) tax \
             FROM commerce_fulfillment_lines WHERE fulfillment_id=$1",
        )
        .bind(&source.id)
        .fetch_one(&mut *connection)
        .await?;
        let source_subtotal = integer(&amounts, "subtotal")?;
        let source_tax = integer(&amounts, "tax")?;
        if source_subtotal == 0 {
            return Err(PgTransactionError::Business(invalid422(
                "EMPTY_DELIVERY",
                "There are no billable lines.",
            )));
        }
        subtotal = subtotal.checked_add(source_subtotal).ok_or_else(|| {
            PgTransactionError::Business(invalid422(
                "MONEY_OVERFLOW",
                "Invoice exceeds supported precision.",
            ))
        })?;
        tax = tax.checked_add(source_tax).ok_or_else(|| {
            PgTransactionError::Business(invalid422(
                "MONEY_OVERFLOW",
                "Invoice exceeds supported precision.",
            ))
        })?;
    }
    let settings = read_settings(connection, &company_id).await?;
    if input.use_sales_defaults == Some(true) && settings.approved_sales_defaults_id.is_none() {
        return Err(PgTransactionError::Business(conflict409(
            "SALES_DEFAULTS_REQUIRED",
            "Approve valid Company sales defaults before preparing this invoice.",
        )));
    }
    let matched = if payable {
        resolve_supplier_bill(connection, &session, &fulfillment_id, &input).await?
    } else {
        None
    };
    if let Some(bill) = &matched {
        subtotal = bill.subtotal_minor;
        tax = bill.tax_minor;
    }
    let total = subtotal.checked_add(tax).ok_or_else(|| {
        PgTransactionError::Business(invalid422(
            "MONEY_OVERFLOW",
            "Invoice exceeds supported precision.",
        ))
    })?;
    if !(-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&total) {
        return Err(PgTransactionError::Business(invalid422(
            "MONEY_OVERFLOW",
            "Invoice exceeds supported precision.",
        )));
    }
    let currency = matched
        .as_ref()
        .map(|bill| bill.currency.clone())
        .unwrap_or_else(|| order.currency.clone());
    money_snapshot(
        connection,
        &company_id,
        MoneySnapshotInput {
            source_type: "commerce_invoice_source".into(),
            source_id: invoice_id.clone(),
            amount_kind: "total".into(),
            transaction_date: input.date.clone(),
            currency: currency.clone(),
            currency_scale: Some(2),
            amount_units: total,
        },
        now,
    )
    .await?;
    if payable {
        money_snapshot(
            connection,
            &company_id,
            MoneySnapshotInput {
                source_type: "finance_invoice".into(),
                source_id: invoice_id.clone(),
                amount_kind: "draft:v1".into(),
                transaction_date: input.date.clone(),
                currency: currency.clone(),
                currency_scale: Some(2),
                amount_units: total,
            },
            now,
        )
        .await?;
    }
    let (debit_account, credit_account, tax_account) = if payable {
        (
            matched
                .as_ref()
                .and_then(|bill| bill.clearing_account_id.clone())
                .or_else(|| settings.clearing_account_id.clone()),
            matched
                .as_ref()
                .and_then(|bill| bill.payable_account_id.clone())
                .or_else(|| settings.payable_account_id.clone()),
            matched
                .as_ref()
                .and_then(|bill| bill.tax_account_id.clone())
                .or_else(|| settings.input_tax_account_id.clone()),
        )
    } else {
        (
            settings.receivable_account_id.clone(),
            settings.revenue_account_id.clone(),
            settings.output_tax_account_id.clone(),
        )
    };
    let kind_word = if payable { "payable" } else { "receivable" };
    let inserted = exec_finance_kind(
        connection,
        "commerce_invoice_insert",
        &[
            json!(invoice_id),
            json!(company_id),
            json!(order.party_id),
            json!(kind_word),
            json!(kind_word),
            json!(company_id),
            json!(input.date),
            json!(invoice_number(if payable { "BILL" } else { "INV" }, &key)),
            json!(input.date),
            json!(input.due_date),
            json!(currency),
            json!(subtotal),
            json!(tax),
            json!(total),
            json!(total),
            json!(debit_account),
            json!(credit_account),
            json!(tax_account),
            json!(fulfillment_id),
            json!(sources[0].0.version + 1),
            json!(user_id),
            json!(now),
            json!(now),
        ],
    )
    .await?;
    if inserted != 1 {
        return Err(PgTransactionError::Business(unavailable()));
    }
    if payable
        && let (Some(bill), Some(match_id)) = (&matched, input.match_id.as_deref()) {
            stage_supplier_bill(
                connection,
                StageBill {
                    session: &session,
                    matched: bill,
                    match_id,
                    fulfillment_id: &fulfillment_id,
                    match_version: input.match_version.unwrap_or(0),
                    invoice_id: &invoice_id,
                    key: &key,
                    now,
                },
            )
            .await?;
        }
    owner_invoice_fulfillment(
        connection,
        &company_id,
        &user_id,
        &fulfillment_id,
        &raw,
        &key,
        now,
    )
    .await
}

struct Expense {
    id: String,
    employee_id: String,
    claimant_user_id: Option<String>,
    created_by: Option<String>,
    prepared_by: Option<String>,
    workflow_version: i64,
    version: i64,
}

struct BindingPrep {
    manifest_source_ids: Vec<String>,
    sets: Vec<BindingSet>,
}

struct BindingSet {
    id: String,
    links: Vec<BindingLink>,
}

#[derive(Clone)]
struct BindingLink {
    link_id: String,
    attachment_id: Option<String>,
    checksum_sha256: Option<String>,
    media_type: Option<String>,
    bytes: i64,
    source_state: Option<String>,
}

/// TS `safeJson` for the `set.bound` event details: insertion-ordered
/// JSON with `<` escaped, exactly as the retained stringify produces.
fn bound_details_json(binding_id: &str, manifest: &[BindingLink], purpose_key: &str) -> String {
    let mut items = String::new();
    for (index, link) in manifest.iter().enumerate() {
        if index > 0 {
            items.push(',');
        }
        items.push_str(&format!(
            "{{\"linkId\":{},\"sourceId\":{},\"purposeKey\":{},\"checksumSha256\":{},\"mediaType\":{},\"bytes\":{}}}",
            serde_json::to_string(&link.link_id).unwrap_or_default(),
            serde_json::to_string(&link.attachment_id).unwrap_or(Value::Null.to_string()),
            serde_json::to_string(purpose_key).unwrap_or_default(),
            serde_json::to_string(&link.checksum_sha256).unwrap_or(Value::Null.to_string()),
            serde_json::to_string(&link.media_type).unwrap_or(Value::Null.to_string()),
            link.bytes,
        ));
    }
    let raw = format!(
        "{{\"bindingType\":\"invoice_payment_settlement\",\"bindingId\":{},\"manifest\":[{items}]}}",
        serde_json::to_string(binding_id).unwrap_or_default(),
    );
    raw.replace('<', "\\u003c")
}

fn environment() -> impl Fn(&str) -> Option<String> {
    |key: &str| std::env::var(key).ok()
}

/// Staged payment-slip binding (TS `prepareAttachmentBinding` for the
/// `invoice_payment`/`payment_slip`/`legacy-upload-adapter` contract).
/// The authorize gate runs the bound document-history + invoice-flow
/// ports after the marker/permission/snapshot/kind/status checks.
struct PrepareBinding<'a> {
    purchases: &'a Arc<dyn PostingPrereqPurchasePort>,
    session: &'a PostingPrereqSession,
    set_ids: &'a [String],
    invoice_id: &'a str,
    expected_version: i64,
    key: &'a str,
    now: i64,
}

async fn prepare_binding(
    connection: &mut PgConnection,
    binding: PrepareBinding<'_>,
) -> PgResult<BindingPrep> {
    let PrepareBinding {
        purchases,
        session,
        set_ids,
        invoice_id,
        expected_version,
        key,
        now,
    } = binding;
    let company_id = session.actor.company_id.as_str();
    let env = environment();
    let mut compatibility = false;
    if !erpx_files_server::public::attachment_features::attachments_v2_enabled()
        && !set_ids.is_empty()
    {
        let marked: i64 = {
            let sql = erpx_files_server::public::files_wave1b::sql("RD_FILES_DRAFT_SET_COUNT")
                .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            let row = bind_all(
                sqlx::query(sql),
                &[
                    json!(company_id),
                    json!(serde_json::to_string(set_ids).unwrap_or_default()),
                ],
            )
            .fetch_one(&mut *connection)
            .await?;
            row.try_get::<i64, _>(0)?
        };
        compatibility = marked as usize == set_ids.len();
    }
    erpx_files_server::public::generic_attachment_bind::require_generic_bind_write(
        compatibility,
        &env,
    )
    .map_err(PgTransactionError::Business)?;
    erpx_files_server::public::attachment_features::require_attachment_uploads_not_frozen_binding()
        .map_err(PgTransactionError::Business)?;
    let binding_id = format!("invoice-payment-{key}");
    let mut prep = BindingPrep {
        manifest_source_ids: Vec::new(),
        sets: Vec::new(),
    };
    for set_id in set_ids {
        let set = sqlx::query("SELECT * FROM attachment_sets WHERE id=$1 AND company_id=$2")
            .bind(set_id)
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await?;
        let Some(set) = set else {
            return Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_SET_NOT_FOUND",
                "Attachment set not found.",
            )));
        };
        // Legacy writer assert (DB function raises for legacy writers).
        {
            let sql = erpx_files_server::public::files_wave1b::sql("RD_FILES_ASSERT_LEGACY_WRITER")
                .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            bind_all(sqlx::query(sql), &[json!("set"), json!(set_id)])
                .execute(&mut *connection)
                .await?;
        }
        let target_type = text(&set, "target_type")?;
        let target_id = text(&set, "target_id")?;
        let purpose_key = text(&set, "purpose_key")?;
        let component_kind = text(&set, "component_kind")?;
        let component_ref = opt_text(&set, "component_ref")?;
        let state = text(&set, "state")?;
        let set_expected = integer(&set, "expected_target_version")?;
        let required_count = integer(&set, "required_count")?;
        let policy_version = integer(&set, "policy_version")?;
        if target_type != "invoice_payment" || target_id != invoice_id {
            return Err(PgTransactionError::Business(invalid422(
                "ATTACHMENT_SET_TARGET",
                "A file set belongs to another record.",
            )));
        }
        if purpose_key != "payment_slip"
            || component_kind != "action"
            || component_ref.as_deref().map(str::trim) != Some("legacy-upload-adapter")
        {
            return Err(PgTransactionError::Business(invalid422(
                "ATTACHMENT_BINDING_CONTEXT",
                "Choose only files prepared for this exact domain action and component.",
            )));
        }
        if state != "draft" {
            return Err(PgTransactionError::Business(conflict409(
                "ATTACHMENT_SET_LOCKED",
                "A file set was already bound or closed.",
            )));
        }
        if set_expected != expected_version {
            return Err(PgTransactionError::Business(conflict409(
                "ATTACHMENT_SET_STALE",
                "Create a file set for the current record version.",
            )));
        }
        authorize_invoice_payment_attach(connection, purchases, session, invoice_id, now).await?;
        // Owner version guard for `invoice_payment` (TS chain has no
        // landed handler; the equivalent finance-invoice guard):
        let version_ok = guard_true(
            connection,
            "EXISTS(SELECT 1 FROM finance_invoices WHERE id=$1 AND company_id=$2 AND version=$3 AND status IN ('posted','partially_paid'))",
            &[json!(invoice_id), json!(company_id), json!(expected_version)],
        )
        .await?;
        if !version_ok {
            return Err(PgTransactionError::Business(conflict409(
                "ATTACHMENT_SET_CHANGED",
                "The original file binding changed. Refresh before retrying.",
            )));
        }
        let link_sql = erpx_files_server::public::files_wave1b::sql("RD_FILES_DRAFT_LINK_ROWS")
            .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
        let link_rows = bind_all(sqlx::query(link_sql), &[json!(set_id), json!(company_id)])
            .fetch_all(&mut *connection)
            .await?;
        if link_rows.is_empty() {
            return Err(PgTransactionError::Business(invalid422(
                "ATTACHMENT_SET_EMPTY",
                "Bind at least one available file.",
            )));
        }
        let mut links: Vec<BindingLink> = Vec::new();
        for row in &link_rows {
            let link = BindingLink {
                link_id: row.try_get("link_id").unwrap_or_default(),
                attachment_id: row.try_get("attachment_id").ok().flatten(),
                checksum_sha256: row.try_get("checksum_sha256").ok().flatten(),
                media_type: row.try_get("media_type").ok().flatten(),
                bytes: row.try_get("bytes").unwrap_or(0),
                source_state: row.try_get("source_state").ok().flatten(),
            };
            links.push(link);
        }
        if links
            .iter()
            .any(|link| link.source_state.as_deref() != Some("available"))
        {
            return Err(PgTransactionError::Business(conflict409(
                "ATTACHMENT_SCAN_PENDING",
                "Every active file must pass malware scanning before this action.",
            )));
        }
        if (links.len() as i64) < required_count {
            return Err(PgTransactionError::Business(invalid422(
                "ATTACHMENT_REQUIRED",
                "Bind at least the required payment slip file(s).",
            )));
        }
        // Set-version and link guards re-evaluated on this unit.
        let set_guard = guard_true(
            connection,
            "EXISTS(SELECT 1 FROM attachment_sets WHERE id=$1 AND company_id=$2 AND target_type=$3 AND target_id=$4 AND state='draft' AND expected_target_version=$5 AND policy_version=$6 AND purpose_key=$7 AND component_kind=$8 AND component_ref IS NOT DISTINCT FROM $9)",
            &[
                json!(set_id),
                json!(company_id),
                json!("invoice_payment"),
                json!(invoice_id),
                json!(expected_version),
                json!(policy_version),
                json!(purpose_key),
                json!(component_kind),
                json!(component_ref),
            ],
        )
        .await?;
        if !set_guard {
            return Err(PgTransactionError::Business(conflict409(
                "ATTACHMENT_SET_CHANGED",
                "The original file binding changed. Refresh before retrying.",
            )));
        }
        for link in &links {
            let link_guard = guard_true(
                connection,
                "EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.id=$1 AND l.set_id=$2 AND s.company_id=$3 AND l.state='draft' AND a.source_state='available' AND a.checksum_sha256=$4)",
                &[
                    json!(link.link_id),
                    json!(set_id),
                    json!(company_id),
                    json!(link.checksum_sha256),
                ],
            )
            .await?;
            if !link_guard {
                return Err(PgTransactionError::Business(conflict409(
                    "ATTACHMENT_SET_CHANGED",
                    "The original file binding changed. Refresh before retrying.",
                )));
            }
            if let Some(source_id) = &link.attachment_id {
                prep.manifest_source_ids.push(source_id.clone());
            }
        }
        prep.sets.push(BindingSet {
            id: set_id.clone(),
            links,
        });
    }
    let _ = (binding_id, now);
    Ok(prep)
}

/// Execute the staged binding steps (links, sets, events) in TS order.
async fn apply_binding(
    connection: &mut PgConnection,
    session: &PostingPrereqSession,
    prep: &BindingPrep,
    key: &str,
    now: i64,
) -> PgResult<()> {
    let company_id = session.actor.company_id.as_str();
    let binding_id = format!("invoice-payment-{key}");
    for set in &prep.sets {
        for link in &set.links {
            let rows = exec_files_kind(
                connection,
                "SR_058",
                &[
                    json!(now),
                    json!("invoice_payment_settlement"),
                    json!(binding_id),
                    json!(link.link_id),
                    json!(company_id),
                ],
            )
            .await?;
            if rows != 1 {
                return Err(PgTransactionError::Business(conflict409(
                    "ATTACHMENT_SET_CHANGED",
                    "The original file binding changed. Refresh before retrying.",
                )));
            }
        }
        let rows = exec_files_kind(
            connection,
            "SR_020",
            &[
                json!(now),
                json!(key),
                json!(now),
                json!(set.id),
                json!(company_id),
            ],
        )
        .await?;
        if rows != 1 {
            return Err(PgTransactionError::Business(conflict409(
                "ATTACHMENT_SET_CHANGED",
                "The original file binding changed. Refresh before retrying.",
            )));
        }
        let digest = sha256_hex(&format!("{key}\0{}", set.id));
        let event_id = format!("attachment-bind-{}", &digest[..32]);
        let details = bound_details_json(&binding_id, &set.links, "payment_slip");
        exec_files_kind(
            connection,
            "SR_021",
            &[
                json!(event_id),
                json!(company_id),
                json!(set.id),
                json!(session.actor.user_id.as_str()),
                json!("set.bound"),
                json!(details),
                json!(now),
            ],
        )
        .await?;
    }
    Ok(())
}

/// Records linked-request + People spending-pool facts for the
/// invoice payment-flow facade, bound 1:1 on the caller's
/// connection (the two facts Finance cannot read itself).
struct InvoiceExternalFacts;

impl InvoicePaymentExternalFactsPort for InvoiceExternalFacts {
    fn invoice_request<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        source_id: Option<&'a str>,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<InvoiceRequestFact>, BusinessError> {
        Box::pin(async move {
            let fact = erpx_records_server::public::flow_routing_request::read_definitions_request(
                connection,
                &actor.company_id,
                source_id,
            )
            .await?;
            Ok(fact.map(|fact| InvoiceRequestFact {
                requester_user_id: fact.requester_user_id,
                created_by: fact.created_by,
                approval_json: fact.approval_json,
            }))
        })
    }

    fn invoice_spending_users<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        role: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
        Box::pin(async move {
            erpx_people_payroll_server::public::spending_users::spending_user_ids(
                connection,
                &actor.company_id,
                branch_id,
                department_id,
                role,
                now,
            )
            .await
        })
    }
}

/// `ERPX_FINANCE_PACKAGE_ENFORCEMENT` resolution (TS
/// `financePackageEnforcementMode`): disabled unless explicitly
/// set, non-disabled only in the local environment, invalid
/// values fail 503 `PACKAGE_ENFORCEMENT_CONFIGURATION`.
pub(crate) fn finance_enforcement_mode() -> Result<FinanceEnforcementMode, BusinessError> {
    let raw = std::env::var_os("ERPX_FINANCE_PACKAGE_ENFORCEMENT");
    let mode = resolve_assets_package_mode(
        raw.as_deref().map(|value| value.to_str().unwrap_or("")),
        || {
            Ok(ResolvedPackageEnvironment::from_trusted_runtime(
                std::env::var("ERPX_ENVIRONMENT").unwrap_or_default(),
            ))
        },
    )?;
    Ok(match mode {
        PackageEnforcementMode::Disabled => FinanceEnforcementMode::Disabled,
        PackageEnforcementMode::Shadow => FinanceEnforcementMode::Shadow,
        PackageEnforcementMode::Enforced => FinanceEnforcementMode::Enforced,
    })
}

/// Static spelling of a document-history capability (see the
/// check impl): the two base kinds and the initial-stock sets are
/// literals here, the foundations come from the Finance table.
fn static_document_capability(capability: &str) -> Option<&'static str> {
    if let Some(foundation) = FINANCE_DOCUMENT_FOUNDATIONS
        .iter()
        .find(|foundation| **foundation == capability)
    {
        return Some(foundation);
    }
    match capability {
        "finance.accounting" => Some("finance.accounting"),
        "finance.banking" => Some("finance.banking"),
        "service.orders" => Some("service.orders"),
        "service.parts-assets" => Some("service.parts-assets"),
        "pos.sales" => Some("pos.sales"),
        "inventory.stock-core" => Some("inventory.stock-core"),
        "manufacturing.materials" => Some("manufacturing.materials"),
        "manufacturing.costs" => Some("manufacturing.costs"),
        "sales.orders" => Some("sales.orders"),
        _ => None,
    }
}

/// Document-history ports backed by this backend's landed purchase
/// port. Current authority is the session resolved for this
/// request: the actor identity is re-checked fail-closed against
/// it (403 `FINANCE_ACCESS_CHANGED`, the port-default denial).
struct InvoiceDocumentHistoryPorts {
    purchases: Arc<dyn PostingPrereqPurchasePort>,
    user_id: String,
    company_id: String,
    assignment_id: String,
}

impl FinanceDocumentHistoryPorts for InvoiceDocumentHistoryPorts {
    fn enforcement_mode<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, FinanceEnforcementMode, BusinessError> {
        Box::pin(async move { finance_enforcement_mode().map_err(PgTransactionError::Business) })
    }

    fn read_purchased_accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        mode: FinanceEnforcementMode,
        company_id: &'a str,
        capabilities: &'a [&'static str],
    ) -> PgWorkFuture<'a, BTreeMap<String, FinancePurchasedAccess>, BusinessError> {
        self.purchases
            .read_purchased_accesses(connection, mode, company_id, capabilities)
    }

    fn check_purchased_capability<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        mode: FinanceEnforcementMode,
        company_id: &'a str,
        capability: &'a str,
        purpose: FinanceCapabilityPurpose,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if mode == FinanceEnforcementMode::Disabled {
                return Ok(());
            }
            // The purchase port takes `&'static str` capabilities;
            // the document-history gate only ever passes its own
            // static tables (base kinds, foundations, initial-stock
            // sets). Anything else fails closed unavailable.
            let capability = match static_document_capability(capability) {
                Some(capability) => capability,
                None => return Err(unavailable().into()),
            };
            let wanted = [capability];
            let accesses = self
                .purchases
                .read_purchased_accesses(connection, mode, company_id, &wanted)
                .await?;
            let verdict = purchase_verdict(&accesses, &[capability], purpose)?;
            // Shadow observes without throwing; enforced throws the
            // decision code through the verdict (TS boundary).
            if mode == FinanceEnforcementMode::Shadow {
                return Ok(());
            }
            verdict.require().map_err(PgTransactionError::Business)
        })
    }

    fn require_current_authority<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        actor: &'a FinanceDocumentHistoryActor,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if actor.user_id == self.user_id
                && actor.company_id == self.company_id
                && actor.assignment_id == self.assignment_id
            {
                Ok(())
            } else {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "FINANCE_ACCESS_CHANGED",
                    "Choose a current Finance assignment.",
                )
                .into())
            }
        })
    }
}

/// Inline `invoicePaymentOwner` authorize (editable): marker,
/// finance.read, invoice snapshot, payable kind and posted status
/// run here; the document-history gate (TS `getInvoice` ->
/// `requireFinanceDocumentHistory`, kind invoice, history purpose)
/// and the invoice-flow gate (Finance facade over
/// `PgInvoiceFlowResolver`) run bound below. The treasury denial
/// keeps the workflow blocker constant when the blocker is one,
/// else the retained default message (`BusinessError` messages
/// are `&'static str`).
async fn authorize_invoice_payment_attach(
    connection: &mut PgConnection,
    purchases: &Arc<dyn PostingPrereqPurchasePort>,
    session: &PostingPrereqSession,
    invoice_id: &str,
    now: i64,
) -> PgResult<()> {
    let company_id = session.actor.company_id.as_str();
    let marker_sql = renumbered(
        read_statement(FINANCE_RD_INVOICE_PAYMENT_NATIVE_MARKER)
            .ok_or_else(|| PgTransactionError::Business(unavailable()))?
            .sql,
    );
    let native: Option<bool> = sqlx::query_scalar(sqlx::AssertSqlSafe(marker_sql.as_str()))
        .bind(invoice_id)
        .fetch_optional(&mut *connection)
        .await?;
    match native {
        Some(false) => {}
        // Missing marker is owner-unavailable in TS; a native
        // field-service invoice never succeeds through this owner.
        _ => {
            return Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::Unavailable,
                "INVOICE_OWNER_UNAVAILABLE",
                "The invoice owner could not be verified.",
            )));
        }
    }
    if !session.has_permission("finance.read") {
        return Err(PgTransactionError::Business(permission_required()));
    }
    let snapshot_sql = renumbered(
        read_statement(RD_INVOICE2_INVOICE_SNAPSHOT)
            .ok_or_else(|| PgTransactionError::Business(unavailable()))?
            .sql,
    );
    let snapshot = sqlx::query(sqlx::AssertSqlSafe(snapshot_sql.as_str()))
        .bind(invoice_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(snapshot) = snapshot else {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::NotFound,
            "INVOICE_NOT_FOUND",
            "Invoice not found in this company.",
        )));
    };
    let kind = text(&snapshot, "kind")?;
    if kind != "payable" {
        return Err(PgTransactionError::Business(invalid422(
            "PAYABLE_REQUIRED",
            "Payment slips belong to supplier bills.",
        )));
    }
    let status = text(&snapshot, "status")?;
    if !matches!(status.as_str(), "posted" | "partially_paid") {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "TREASURY_REQUIRED",
            "The independent assigned Finance payer must attach payment evidence.",
        )));
    }
    // Document-history gate (TS `getInvoice`):
    // `requireFinanceDocumentHistory(actor, "invoice", id)` with
    // the default history purpose, no strict purchase.
    let history_actor = FinanceDocumentHistoryActor {
        user_id: session.actor.user_id.clone(),
        company_id: company_id.to_owned(),
        assignment_id: session.actor.assignment_id.clone(),
        role: session.actor.role.clone(),
        branch_id: session.actor.branch_id.clone(),
        department_id: session.actor.department_id.clone(),
        permissions: session.permissions.clone(),
    };
    let history_ports = InvoiceDocumentHistoryPorts {
        purchases: purchases.clone(),
        user_id: session.actor.user_id.clone(),
        company_id: company_id.to_owned(),
        assignment_id: session.actor.assignment_id.clone(),
    };
    require_finance_document_history(
        connection,
        &history_ports,
        &history_actor,
        FinanceDocumentKind::Invoice,
        invoice_id,
        FinanceCapabilityPurpose::History,
        false,
    )
    .await?;
    // Invoice-flow gate (TS editable `invoiceFlow`): the assigned
    // Treasury payer must be able to act on this invoice.
    let flow_actor = FlowResolutionActor {
        user_id: session.actor.user_id.clone(),
        company_id: company_id.to_owned(),
        assignment_id: session.actor.assignment_id.clone(),
        role: session.actor.role.clone(),
        branch_id: session.actor.branch_id.clone(),
        department_id: session.actor.department_id.clone(),
        has_inventory_read: session.has_permission("inventory.read"),
        has_commerce_read: session.has_permission("commerce.read"),
        has_leave_evidence_read: session.has_permission("leave.evidence.read"),
        has_authority_context: session.authority.is_some(),
        session_id: Some(session.actor.session_id.clone()),
        authority_revision: Some(session.actor.revision),
        assignment_version: Some(session.actor.assignment_version),
        role_revision: session.role_revision,
        identity_version: session.identity_version,
        emergency_until: None,
        hr_appointment_version: session.hr_appointment_version,
        permissions: Some(session.permissions.clone()),
        display_name: None,
    };
    let outcome = resolve_invoice_payment_flow(
        connection,
        &flow_actor,
        invoice_id,
        TimestampMillis::new(now),
        &InvoiceExternalFacts,
    )
    .await?;
    if !outcome.can_act {
        let message: &'static str = match outcome.blocker.as_deref() {
            Some(BLOCKER_REPAIR) => BLOCKER_REPAIR,
            Some(BLOCKER_NO_ELIGIBLE) => BLOCKER_NO_ELIGIBLE,
            Some(BLOCKER_SELECT_PRIMARY) => BLOCKER_SELECT_PRIMARY,
            Some(BLOCKER_INELIGIBLE_PRIMARY) => BLOCKER_INELIGIBLE_PRIMARY,
            _ => "The independent assigned Finance payer must attach payment evidence.",
        };
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "TREASURY_REQUIRED",
            message,
        )));
    }
    Ok(())
}

struct SettleUnit<'a> {
    purchases: &'a Arc<dyn PostingPrereqPurchasePort>,
    session: PostingPrereqSession,
    raw: Value,
    input: SettlementInput,
    key: String,
    invoice_id: String,
    now: i64,
}

async fn settle_unit(connection: &mut PgConnection, unit: SettleUnit<'_>) -> PgResult<Value> {
    let SettleUnit {
        purchases,
        session,
        raw,
        input,
        key,
        invoice_id,
        now,
    } = unit;
    require_finance_write(&session)?;
    let company_id = session.actor.company_id.clone();
    let user_id = session.actor.user_id.clone();
    let invoice = sqlx::query(
        "SELECT id,invoice_date,currency,outstanding_minor,version,status,kind,party_id,\
         credit_account_id,debit_account_id,created_by,source_type,source_id \
         FROM finance_invoices WHERE id=$1 AND company_id=$2 \
         AND source_type IN ('commerce_fulfillment','standalone','expense_claim')",
    )
    .bind(&invoice_id)
    .bind(&company_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(invoice) = invoice else {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::NotFound,
            "INVOICE_NOT_FOUND",
            "Connected workflow invoice not found.",
        )));
    };
    let invoice_kind = text(&invoice, "kind")?;
    let payable = invoice_kind == "payable";
    let source_type = opt_text(&invoice, "source_type")?;
    let source_id = opt_text(&invoice, "source_id")?;
    let created_by = opt_text(&invoice, "created_by")?;
    // Commerce source resolution (TS boundary + application scope).
    let mut commerce_kind: Option<String> = None;
    if source_type.as_deref() == Some("commerce_fulfillment")
        && let Some(source) = source_id.as_deref() {
            let fulfillment = read_fulfillment(connection, source).await?;
            if let Some(fulfillment) = fulfillment {
                let order = read_order(connection, &session, &fulfillment.order_id).await?;
                commerce_kind = Some(order.kind.clone());
            }
        }
    if commerce_kind.is_none()
        && (session.actor.branch_id.is_some() || session.actor.department_id.is_some())
    {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_SCOPE_REQUIRED",
            "Standalone invoices require a holding-level finance assignment.",
        )));
    }
    // Pilot module by resolved kind; a standalone payable invoice
    // resolves through its finance kind, as the pilot lookup does.
    let kind_module = match commerce_kind.as_deref() {
        Some("purchase") => "procurement",
        Some(_) => "sales",
        None => {
            if payable {
                "procurement"
            } else {
                "sales"
            }
        }
    };
    assert_modules(connection, &company_id, &[kind_module, "finance"]).await?;
    let request_hash = sha256_hex(&raw.to_string());
    let replay = receipt_probe(
        connection,
        &key,
        SETTLE_OPERATION,
        &invoice_id,
        &user_id,
        &company_id,
        &request_hash,
    )
    .await?;
    if let Some(kind) = &commerce_kind {
        verdict(purchases, connection, &company_id, kind, replay.is_some()).await?;
    }
    if let Some(result) = replay {
        return Ok(result);
    }
    if payable
        && (!session.has_permission("finance.pay") || same_person(&session, created_by.as_deref()))
    {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "PAYMENT_APPROVER_REQUIRED",
            "A different finance approver or treasury operator must record the supplier payment.",
        )));
    }
    let mut expense: Option<Expense> = None;
    if source_type.as_deref() == Some("expense_claim") {
        let row = sqlx::query(
            "SELECT x.id,x.employee_id,x.created_by,x.prepared_by,x.workflow_version,x.version,p.user_id claimant_user_id \
             FROM finance_expenses x JOIN hr_people p ON p.id=x.employee_id \
             WHERE x.id=$1 AND x.invoice_id=$2 AND x.company_id=$3",
        )
        .bind(source_id.as_deref())
        .bind(&invoice_id)
        .bind(&company_id)
        .fetch_optional(&mut *connection)
        .await?;
        let found = row.map(|row| Expense {
            id: row.try_get("id").unwrap_or_default(),
            employee_id: row.try_get("employee_id").unwrap_or_default(),
            claimant_user_id: row.try_get("claimant_user_id").ok().flatten(),
            created_by: row.try_get("created_by").ok().flatten(),
            prepared_by: row.try_get("prepared_by").ok().flatten(),
            workflow_version: row.try_get("workflow_version").unwrap_or(0),
            version: row.try_get("version").unwrap_or(0),
        });
        let self_paid = found.as_ref().is_none_or(|expense| {
            [
                expense.created_by.as_deref(),
                expense.prepared_by.as_deref(),
                expense.claimant_user_id.as_deref(),
            ].contains(&Some(user_id.as_str()))
        });
        if self_paid {
            return Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::Forbidden,
                "SELF_REIMBURSEMENT_FORBIDDEN",
                "A different finance approver or treasury operator must record reimbursement.",
            )));
        }
        let found = found.ok_or_else(|| PgTransactionError::Business(unavailable()))?;
        if found.workflow_version == 2 {
            return Err(PgTransactionError::Business(conflict409(
                "EXPENSE_PAYMENT_REQUIRED",
                "Record payment from the expense claim and attach its bank slip.",
            )));
        }
        expense = Some(found);
    }
    if payable && source_type.as_deref() != Some("expense_claim") {
        let configured: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_tax_identities WHERE company_id=$1 AND party_id IS NULL AND status='approved' AND effective_from<=$2 AND effective_to>=$2)",
        )
        .bind(&company_id)
        .bind(&input.date)
        .fetch_one(&mut *connection)
        .await?;
        if configured {
            return Err(PgTransactionError::Business(conflict409(
                "WITHHOLDING_OWNER_REQUIRED",
                "This Company has reviewed Thai statutory payer evidence. Prepare and independently review the supplier payment's income classification in the Finance controlled payment workflow before its net bank result.",
            )));
        }
    }
    let reserved: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_supplier_instructions WHERE invoice_id=$1 AND status IN ('reserved','exported','unknown'))",
    )
    .bind(&invoice_id)
    .fetch_one(&mut *connection)
    .await?;
    if reserved {
        return Err(PgTransactionError::Business(conflict409(
            "CONFLICT",
            "The invoice is already reserved by a supplier payment workflow. Refresh and review it again.",
        )));
    }
    // Payment-slip binding preparation (payable only).
    let mut set_ids: Vec<String> = Vec::new();
    for id in &input.attachment_set_ids {
        if !set_ids.contains(id) {
            set_ids.push(id.clone());
        }
    }
    if payable && set_ids.is_empty()
        && let Some(slip) = input.payment_slip_id.as_deref() {
            let sql = erpx_files_server::public::files_wave1b::sql("RD_FILES_COMMERCE_DRAFT_SET")
                .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            let compat_row = bind_all(
                sqlx::query(sql),
                &[
                    json!(company_id),
                    json!(invoice_id),
                    json!(input.expected_version),
                    json!(slip),
                ],
            )
            .fetch_optional(&mut *connection)
            .await?;
            let compat: Option<String> = match compat_row {
                Some(row) => Some(row.try_get::<String, _>(0)?),
                None => None,
            };
            if let Some(compat_id) = compat {
                set_ids.push(compat_id);
            }
        }
    let binding_prep: Option<BindingPrep> = if payable && !set_ids.is_empty() {
        Some(
            prepare_binding(
                connection,
                PrepareBinding {
                    purchases,
                    session: &session,
                    set_ids: &set_ids,
                    invoice_id: &invoice_id,
                    expected_version: input.expected_version,
                    key: &key,
                    now,
                },
            )
            .await?,
        )
    } else {
        None
    };
    let readable = erpx_files_server::public::attachment_features::attachments_v2_readable();
    if payable && binding_prep.is_none() && input.payment_slip_id.is_none() {
        return Err(PgTransactionError::Business(invalid422(
            "PAYMENT_SLIP_REQUIRED",
            "Upload the bank payment slip before recording payment.",
        )));
    }
    if payable && binding_prep.is_none() && readable {
        return Err(PgTransactionError::Business(invalid422(
            "PAYMENT_SLIP_REQUIRED",
            "Choose a clean payment slip prepared for this exact invoice version.",
        )));
    }
    let bound_slip_id: Option<String> = binding_prep
        .as_ref()
        .and_then(|prep| prep.manifest_source_ids.first().cloned())
        .or_else(|| input.payment_slip_id.clone());
    // Settlement preparation checks (TS order).
    let invoice_date = text(&invoice, "invoice_date")?;
    if input.date < invoice_date {
        return Err(PgTransactionError::Business(invalid422(
            "INVALID_PAYMENT_DATE",
            "Payment date cannot precede the invoice.",
        )));
    }
    let outstanding = integer(&invoice, "outstanding_minor")?;
    if !settleable(input.amount_minor, outstanding) {
        return Err(PgTransactionError::Business(invalid422(
            "PAYMENT_EXCEEDS_BALANCE",
            "Amount must be positive and no greater than the outstanding balance.",
        )));
    }
    let settings = read_settings(connection, &company_id).await?;
    let period_rows: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM finance_periods WHERE company_id=$1 AND start_date<=$2 AND end_date>=$2 AND state='open' AND ($3::text IS NULL OR id=$3)",
    )
    .bind(&company_id)
    .bind(&input.date)
    .bind(input.period_id.as_deref())
    .fetch_all(&mut *connection)
    .await?;
    if period_rows.len() != 1 {
        let message = if input.period_id.is_some() {
            "Choose an open Company accounting period containing the payment date."
        } else {
            "Choose the accounting period when several open periods contain this date."
        };
        return Err(PgTransactionError::Business(conflict409(
            "PERIOD_UNAVAILABLE",
            message,
        )));
    }
    let period_id = period_rows[0].clone();
    if let Some(bank) = input.bank_account_id.as_deref() {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_accounts WHERE id=$1 AND company_id=$2 AND chart_id=$3 AND currency=$4 AND category='asset' AND control_kind='bank' AND status='active')",
        )
        .bind(bank)
        .bind(&company_id)
        .bind(&settings.chart_id)
        .bind(text(&invoice, "currency")?)
        .fetch_one(&mut *connection)
        .await?;
        if !exists {
            return Err(PgTransactionError::Business(invalid422(
                "BANK_ACCOUNT_INVALID",
                "Choose an active bank account from the invoice's primary book and currency.",
            )));
        }
    }
    let bank_account_id: Option<String> = input
        .bank_account_id
        .clone()
        .or_else(|| settings.cash_account_id.clone());
    let invoice_currency = text(&invoice, "currency")?;
    if invoice_currency != settings.currency {
        return Err(PgTransactionError::Business(conflict409(
            "CURRENCY_MAPPING_REQUIRED",
            "Configure settlement accounts for this invoice currency.",
        )));
    }
    // Slip uniqueness guards (TS step order: after preparation checks).
    if payable {
        if let Some(prep) = &binding_prep {
            for source_id in &prep.manifest_source_ids {
                let ok = guard_true(
                    connection,
                    "NOT EXISTS(SELECT 1 FROM finance_payments p JOIN attachments used ON used.id=p.payment_slip_id JOIN attachments proposed ON proposed.id=$1 WHERE p.company_id=$2 AND used.checksum_sha256=proposed.checksum_sha256)",
                    &[json!(source_id), json!(company_id)],
                )
                .await?;
                if !ok {
                    return Err(PgTransactionError::Business(invalid422(
                        "PAYMENT_SLIP_REQUIRED",
                        "Choose a clean payment slip prepared for this exact invoice version.",
                    )));
                }
            }
        } else if let Some(slip) = bound_slip_id.as_deref() {
            let ok = guard_true(
                connection,
                "EXISTS(SELECT 1 FROM attachments WHERE id=$1 AND owner_type='invoice_payment' AND owner_id=$2 AND revoked_at IS NULL AND media_type IN ('image/jpeg','image/png','image/webp','application/pdf'))",
                &[json!(slip), json!(invoice_id)],
            )
            .await?;
            if !ok {
                return Err(PgTransactionError::Business(invalid422(
                    "PAYMENT_SLIP_REQUIRED",
                    "Choose a clean payment slip prepared for this exact invoice version.",
                )));
            }
            let ok = guard_true(
                connection,
                "NOT EXISTS(SELECT 1 FROM finance_payments p JOIN attachments used ON used.id=p.payment_slip_id JOIN attachments proposed ON proposed.id=$1 WHERE p.company_id=$2 AND used.checksum_sha256=proposed.checksum_sha256)",
                &[json!(slip), json!(company_id)],
            )
            .await?;
            if !ok {
                return Err(PgTransactionError::Business(invalid422(
                    "PAYMENT_SLIP_REQUIRED",
                    "Choose a clean payment slip prepared for this exact invoice version.",
                )));
            }
        }
    }
    if let Some(bank) = input.bank_account_id.as_deref() {
        let ok = guard_true(
            connection,
            "EXISTS(SELECT 1 FROM finance_accounts WHERE id=$1 AND company_id=$2 AND chart_id=$3 AND currency=$4 AND category='asset' AND control_kind='bank' AND status='active')",
            &[json!(bank), json!(company_id), json!(settings.chart_id), json!(invoice_currency)],
        )
        .await?;
        if !ok {
            return Err(PgTransactionError::Business(invalid422(
                "BANK_ACCOUNT_INVALID",
                "Choose an active bank account from the invoice's primary book and currency.",
            )));
        }
    }
    let chart_ok = guard_true(
        connection,
        "EXISTS(SELECT 1 FROM finance_charts WHERE id=$1 AND company_id=$2 AND base_currency=$3) AND EXISTS(SELECT 1 FROM finance_invoices WHERE id=$4 AND fx_rate_micros=1000000)",
        &[
            json!(settings.chart_id),
            json!(company_id),
            json!(invoice_currency),
            json!(invoice_id),
        ],
    )
    .await?;
    if !chart_ok {
        return Err(PgTransactionError::Business(conflict409(
            "CURRENCY_MAPPING_REQUIRED",
            "Configure settlement accounts for this invoice currency.",
        )));
    }
    let balance_ok = guard_true(
        connection,
        "EXISTS(SELECT 1 FROM finance_invoices WHERE id=$1 AND outstanding_minor>=$2)",
        &[json!(invoice_id), json!(input.amount_minor)],
    )
    .await?;
    if !balance_ok {
        return Err(PgTransactionError::Business(invalid422(
            "PAYMENT_EXCEEDS_BALANCE",
            "Amount must be positive and no greater than the outstanding balance.",
        )));
    }
    let payment_id = format!("payment-{key}");
    let journal_id = format!("journal-{key}");
    money_snapshot(
        connection,
        &company_id,
        MoneySnapshotInput {
            source_type: "finance_payment".into(),
            source_id: payment_id.clone(),
            amount_kind: "settled".into(),
            transaction_date: input.date.clone(),
            currency: invoice_currency.clone(),
            currency_scale: Some(2),
            amount_units: input.amount_minor,
        },
        now,
    )
    .await?;
    money_snapshot(
        connection,
        &company_id,
        MoneySnapshotInput {
            source_type: "finance_journal".into(),
            source_id: journal_id.clone(),
            amount_kind: "debit_total".into(),
            transaction_date: input.date.clone(),
            currency: invoice_currency.clone(),
            currency_scale: Some(2),
            amount_units: input.amount_minor,
        },
        now,
    )
    .await?;
    let period_ok = guard_true(
        connection,
        "EXISTS(SELECT 1 FROM finance_periods WHERE id=$1 AND company_id=$2 AND state='open' AND start_date<=$3 AND end_date>=$3)",
        &[json!(period_id), json!(company_id), json!(input.date)],
    )
    .await?;
    if !period_ok {
        return Err(PgTransactionError::Business(conflict409(
            "PERIOD_UNAVAILABLE",
            "Choose an open Company accounting period containing the payment date.",
        )));
    }
    let inserted = exec_finance_kind(
        connection,
        "commerce_journal_insert",
        &[
            json!(journal_id),
            json!(company_id),
            json!(settings.chart_id),
            json!(period_id),
            json!(journal_number(&journal_id)),
            json!(input.date),
            json!(settings.currency),
            json!("commerce_payment"),
            json!(payment_id),
            json!(format!("commerce_payment {payment_id}")),
            json!("posted"),
            json!(user_id),
            json!(user_id),
            json!(now),
            json!(now),
            json!(now),
        ],
    )
    .await?;
    if inserted != 1 {
        return Err(PgTransactionError::Business(unavailable()));
    }
    let debit_account = if payable {
        opt_text(&invoice, "credit_account_id")?
    } else {
        bank_account_id.clone()
    };
    let credit_account = if payable {
        bank_account_id.clone()
    } else {
        opt_text(&invoice, "debit_account_id")?
    };
    for (index, (account, debit, credit)) in [
        (debit_account.clone(), input.amount_minor, 0),
        (credit_account.clone(), 0, input.amount_minor),
    ]
    .into_iter()
    .enumerate()
    {
        if debit == 0 && credit == 0 {
            continue;
        }
        let account_ok = match account.as_deref() {
            Some(account_id) => {
                guard_true(
                    connection,
                    "EXISTS(SELECT 1 FROM finance_accounts WHERE id=$1 AND company_id=$2 AND chart_id=$3 AND status='active')",
                    &[json!(account_id), json!(company_id), json!(settings.chart_id)],
                )
                .await?
            }
            None => false,
        };
        if !account_ok {
            return Err(PgTransactionError::Business(conflict409(
                "JOURNAL_ACCOUNT_INVALID",
                "The journal account is not active in the Company chart.",
            )));
        }
        let inserted = exec_finance_kind(
            connection,
            "commerce_journal_lines_insert",
            &[
                json!(format!("{journal_id}-{index}")),
                json!(journal_id),
                json!(account),
                json!(debit),
                json!(credit),
                json!(debit),
                json!(credit),
                json!(index as i64),
            ],
        )
        .await?;
        if inserted != 1 {
            return Err(PgTransactionError::Business(unavailable()));
        }
    }
    let inserted = exec_finance_kind(
        connection,
        "commerce_payment_insert",
        &[
            json!(payment_id),
            json!(company_id),
            json!(opt_text(&invoice, "party_id")?),
            json!(if payable { "payment" } else { "receipt" }),
            json!(input.reference),
            json!(input.date),
            json!(settings.currency),
            json!(input.amount_minor),
            json!(input.amount_minor),
            json!(bank_account_id),
            json!(journal_id),
            json!(user_id),
            json!(if payable { Some(user_id.clone()) } else { None }),
            json!(now),
            json!(now),
            json!(bound_slip_id),
        ],
    )
    .await?;
    if inserted != 1 {
        return Err(PgTransactionError::Business(unavailable()));
    }
    let inserted = exec_finance_kind(
        connection,
        "commerce_allocation_insert",
        &[
            json!(format!("allocation-{key}")),
            json!(company_id),
            json!(payment_id),
            json!(invoice_id),
            json!(input.amount_minor),
            json!(input.amount_minor),
            json!(input.amount_minor),
            json!(user_id),
            json!(now),
        ],
    )
    .await?;
    if inserted != 1 {
        return Err(PgTransactionError::Business(unavailable()));
    }
    let result = owner_settle_invoice(
        connection,
        SettleInvoice {
            company_id: &company_id,
            actor_id: &user_id,
            invoice_id: &invoice_id,
            raw: &raw,
            key: &key,
            now,
            payment_id: &payment_id,
        },
    )
    .await?;
    if let Some(expense) = &expense {
        let claimant_ok = guard_true(
            connection,
            "EXISTS(SELECT 1 FROM hr_people WHERE id=$1 AND user_id IS DISTINCT FROM $2)",
            &[json!(expense.employee_id), json!(user_id)],
        )
        .await?;
        if !claimant_ok {
            return Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::Forbidden,
                "SELF_REIMBURSEMENT_FORBIDDEN",
                "A different finance approver or treasury operator must record reimbursement.",
            )));
        }
        let version_ok = guard_true(
            connection,
            "EXISTS(SELECT 1 FROM finance_expenses WHERE id=$1 AND version=$2 AND status = ANY(string_to_array($3::text,',')))",
            &[json!(expense.id), json!(expense.version), json!("posted")],
        )
        .await?;
        if !version_ok {
            return Err(PgTransactionError::Business(conflict409(
                "VERSION_CONFLICT",
                "The expense claim changed. Refresh and try again.",
            )));
        }
        let unclaimed_ok = guard_true(
            connection,
            "NOT EXISTS(SELECT 1 FROM hr_payment_batches WHERE source_type='expense' AND source_id=$1 AND status!='cancelled')",
            &[json!(expense.id)],
        )
        .await?;
        if !unclaimed_ok {
            return Err(PgTransactionError::Business(conflict409(
                "CONFLICT",
                "The expense claim is already in a payment batch.",
            )));
        }
        let remaining = outstanding - input.amount_minor;
        sqlx::query(
            "UPDATE finance_expenses SET status=CASE WHEN $1=0 THEN 'reimbursed' ELSE 'posted' END,workflow_stage=CASE WHEN $2=0 THEN 'completed' ELSE 'payment' END,reimbursed_at=CASE WHEN $3=0 THEN $4::bigint ELSE NULL END,version=version+1,updated_at=$5 WHERE id=$6",
        )
        .bind(remaining)
        .bind(remaining)
        .bind(remaining)
        .bind(now)
        .bind(now)
        .bind(&expense.id)
        .execute(&mut *connection)
        .await?;
    }
    if let Some(prep) = &binding_prep {
        apply_binding(connection, &session, prep, &key, now).await?;
    }
    if !payable {
        let company_name: String = sqlx::query_scalar(
            "SELECT display_name FROM organization_nodes WHERE id=$1 AND kind='company'",
        )
        .bind(&company_id)
        .fetch_optional(&mut *connection)
        .await?
        .unwrap_or_else(|| company_id.clone());
        let finance_actor = FinanceActor {
            user_id: UserId::new(user_id.clone())
                .map_err(|_| PgTransactionError::Business(unavailable()))?,
            holding_id: HoldingId::new(session.holding_id.clone())
                .map_err(|_| PgTransactionError::Business(unavailable()))?,
            company_id: CompanyId::new(company_id.clone())
                .map_err(|_| PgTransactionError::Business(unavailable()))?,
            assignment_id: AssignmentId::new(session.actor.assignment_id.clone())
                .map_err(|_| PgTransactionError::Business(unavailable()))?,
        };
        issue_customer_receipt(
            connection,
            &finance_actor,
            &payment_id,
            &company_name,
            &FixedClock(TimestampMillis::new(now)),
        )
        .await?;
    }
    Ok(result)
}

fn command_key(request: &CommerceInvoicingHttpRequest<'_>) -> Result<String, BusinessError> {
    request
        .key
        .map(|key| key.as_str().to_owned())
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })
}

/// Commerce invoicing backend for one Holding pool.
pub(crate) struct CommerceInvoicingBackend {
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    sessions: Arc<dyn PostingPrereqSessionPort>,
    purchases: Arc<dyn PostingPrereqPurchasePort>,
}

impl CommerceInvoicingBackend {
    pub(crate) fn new(
        pool: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        sessions: Arc<dyn PostingPrereqSessionPort>,
        purchases: Arc<dyn PostingPrereqPurchasePort>,
    ) -> Self {
        Self {
            pool,
            clock,
            sessions,
            purchases,
        }
    }

    async fn resolve(
        &self,
        request: &CommerceInvoicingHttpRequest<'_>,
    ) -> Result<PostingPrereqSession, BusinessError> {
        self.sessions
            .resolve(request.host, request.holding_slug, request.headers)
            .await
    }
}

impl CommerceInvoicingHttpBackend for CommerceInvoicingBackend {
    fn invoice_fulfillment<'a>(
        &'a self,
        request: CommerceInvoicingHttpRequest<'a>,
    ) -> CommerceInvoicingHttpFuture<'a, Value> {
        Box::pin(async move {
            // Parse first, before session/purchase work (Slice B lesson).
            let raw = request.body.cloned().unwrap_or(Value::Null);
            let input = parse_invoice_from_delivery(&raw)?;
            let key = command_key(&request)?;
            let session = self.resolve(&request).await?;
            let purchases = self.purchases.clone();
            let fulfillment_id = request.id.to_owned();
            let now = self.clock.now().get();
            PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let purchases = purchases.clone();
                    let session = session.clone();
                    let raw = raw.clone();
                    let input = input.clone();
                    let key = key.clone();
                    let fulfillment_id = fulfillment_id.clone();
                    Box::pin(async move {
                        invoice_unit(
                            connection,
                            InvoiceUnit {
                                purchases: &purchases,
                                session,
                                raw,
                                input,
                                key,
                                fulfillment_id,
                                now,
                            },
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn settle_invoice<'a>(
        &'a self,
        request: CommerceInvoicingHttpRequest<'a>,
    ) -> CommerceInvoicingHttpFuture<'a, Value> {
        Box::pin(async move {
            let raw = request.body.cloned().unwrap_or(Value::Null);
            let input = parse_settlement(&raw)?;
            let key = command_key(&request)?;
            let session = self.resolve(&request).await?;
            let purchases = self.purchases.clone();
            let invoice_id = request.id.to_owned();
            let now = self.clock.now().get();
            PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let purchases = purchases.clone();
                    let session = session.clone();
                    let raw = raw.clone();
                    let input = input.clone();
                    let key = key.clone();
                    let invoice_id = invoice_id.clone();
                    Box::pin(async move {
                        settle_unit(
                            connection,
                            SettleUnit {
                                purchases: &purchases,
                                session,
                                raw,
                                input,
                                key,
                                invoice_id,
                                now,
                            },
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

pub(crate) fn commerce_invoicing_backend(
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
) -> Arc<CommerceInvoicingBackend> {
    Arc::new(CommerceInvoicingBackend::new(
        pool,
        clock,
        // D1: reuse the finance prerequisites session/purchase binds as-is.
        Arc::new(crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(authorizer, policy)),
        Arc::new(crate::posting_prereq_bind::PostingPrereqPurchaseAdapter::new(holding)),
    ))
}

pub struct RouterArgs {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub pool: DatabasePool,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub policy: Arc<AccountPolicy>,
    pub holding: HoldingId,
}

pub fn commerce_invoicing_composed_router(args: RouterArgs) -> Result<Router, BusinessError> {
    let RouterArgs {
        host,
        holding_slug,
        origin,
        pool,
        clock,
        authorizer,
        policy,
        holding,
    } = args;
    commerce_invoicing_http_router(vec![CommerceInvoicingHttpTarget {
        host,
        holding_slug,
        origin,
        backend: commerce_invoicing_backend(pool, clock, authorizer, policy, holding),
    }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_finance_server::public::sales_invoice_create::SalesInvoiceCommandActor;

    fn session() -> PostingPrereqSession {
        PostingPrereqSession {
            actor: SalesInvoiceCommandActor {
                user_id: "u1".into(),
                assignment_id: "a1".into(),
                role: "accountant".into(),
                session_id: "s1".into(),
                revision: 1,
                assignment_version: 1,
                company_id: "c1".into(),
                branch_id: None,
                department_id: None,
                scope_kind: "holding".into(),
                scope_node_id: "c1".into(),
                iam_json: "{}".into(),
            },
            permissions: vec!["finance.write".into(), "finance.pay".into()],
            holding_id: "h1".into(),
            authority: None,
            queued_assignment_version: None,
            identity_version: None,
            role_revision: None,
            hr_appointment_version: None,
            person_user_ids: vec!["u1".into(), "u1-alias".into()],
        }
    }

    #[test]
    fn purchase_capabilities_match_ts_boundary() {
        assert_eq!(kind_capability("purchase"), "supply.purchasing");
        assert_eq!(kind_capability("sales"), "sales.orders");
        assert_eq!(kind_capability("quote"), "sales.quotes");
        assert_eq!(
            financial_capability("purchase"),
            "finance.inventory-valuation"
        );
        assert_eq!(financial_capability("sales"), "finance.sales-posting");
    }

    #[test]
    fn document_numbers_match_ts_shapes() {
        let bill = invoice_number("BILL", "inv-key-0001");
        assert_eq!(
            bill,
            format!("BILL-{}", sha256_hex("inv-key-0001")[..24].to_uppercase())
        );
        assert_eq!(bill.len(), 29);
        assert_eq!(journal_number("journal-abc"), "GL-journal-abc".to_string());
        let long = format!("journal-{}", "k".repeat(50));
        assert_eq!(journal_number(&long).len(), 3 + 36);
        assert!(journal_number(&long).ends_with(&"k".repeat(36)));
    }

    #[test]
    fn bound_details_match_ts_key_order_and_escaping() {
        let manifest = vec![BindingLink {
            link_id: "link-1".into(),
            attachment_id: Some("file-1".into()),
            checksum_sha256: Some("abc".into()),
            media_type: Some("application/pdf".into()),
            bytes: 10,
            source_state: Some("available".into()),
        }];
        assert_eq!(
            bound_details_json("invoice-payment-k1", &manifest, "payment_slip"),
            "{\"bindingType\":\"invoice_payment_settlement\",\"bindingId\":\"invoice-payment-k1\",\"manifest\":[{\"linkId\":\"link-1\",\"sourceId\":\"file-1\",\"purposeKey\":\"payment_slip\",\"checksumSha256\":\"abc\",\"mediaType\":\"application/pdf\",\"bytes\":10}]}"
        );
    }

    #[test]
    fn same_person_covers_alias_ids() {
        let session = session();
        assert!(same_person(&session, Some("u1")));
        assert!(same_person(&session, Some("u1-alias")));
        assert!(!same_person(&session, Some("u2")));
        assert!(!same_person(&session, None));
    }

    #[test]
    fn finance_write_gate_matches_session_permissions() {
        assert!(require_finance_write(&session()).is_ok());
        let mut narrowed = session();
        narrowed.permissions = vec!["finance.read".into()];
        let code = match require_finance_write(&narrowed).unwrap_err() {
            PgTransactionError::Business(error) => error.code,
            PgTransactionError::Persistence(_) => panic!("persistence error was masked"),
        };
        assert_eq!(code, "PERMISSION_REQUIRED");
    }
}
