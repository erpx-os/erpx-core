//! Composition backend for the native Commerce posting-setup family
//! (`GET|POST /commerce/posting-setup` and
//! `GET|POST /commerce/sales-goods-posting-setup`, Slice B rows 2/3/7/8).
//!
//! The HTTP transport, strict domain parse and the owner SQL core live
//! in `erpx-commerce-server` (`posting_setup_http` / `posting_setup`);
//! this backend supplies everything the TS owners orchestrated around
//! them: the retained Account session proof (D1: the finance
//! prerequisites session/purchase adapters are reused as-is), the
//! Finance authority + production-module gate, purchased-capability
//! verdicts, the Finance charts/accounts reference reads and
//! validation (including money-scale), the approved Sales defaults and
//! document/history images, the TS byte-exact `contextKey` images, and
//! the drift re-resolves. Every operation runs on one serializable
//! Holding unit; the owner `initialize_*` writers re-check receipt,
//! already-configured, context and history inside the same unit.
//!
//! Parity divergences accepted at cutover (OC39 §4): query strings are
//! 422 `COMMERCE_POSTING_SETUP_REQUEST_INVALID`, a present mismatched
//! Origin is 403 on GET too, schema violations are 422
//! `COMMERCE_POSTING_SETUP_INVALID` / `SALES_GOODS_POSTING_SETUP_INVALID`
//! and are parsed before any session/purchase work, and the owner
//! receipt hash (`posting_setup::canonical`) does not byte-match the
//! TS `nativePostingCommit` fingerprint (D3; TS-issued receipts replay
//! as source-changed, Rust-issued receipts round-trip internally).
use erpx_commerce_server::public::posting_setup::{
    POSTING_OPERATION, PostingSetupInput, SALES_GOODS_OPERATION, SalesGoodsPostingSetupInput,
    current_mapping, initialize_posting_setup, initialize_sales_goods_posting_setup,
    parse_posting_setup, parse_sales_goods_posting_setup,
};
use erpx_commerce_server::public::posting_setup_http::{
    PostingSetupHttpBackend, PostingSetupHttpFuture, PostingSetupHttpRequest,
    PostingSetupHttpTarget, commerce_posting_setup_http_router,
};
use erpx_finance_server::public::document_history::{
    FinanceCapabilityPurpose, FinanceEnforcementMode, FinancePurchasedAccess,
};
use erpx_finance_server::public::embedded_currency_rules;
use erpx_finance_server::public::finance_setup::lock_finance_setup_sources;
use erpx_finance_server::public::native_r3_posting_prereq::{
    PostingPrereqPurchasePort, PostingPrereqSession, PostingPrereqSessionPort, PurchaseVerdict,
    SUPPLY_CAPABILITIES,
};
use erpx_identity_access_server::public::AccountPolicy;
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, HoldingId};
use erpx_pms_server::public::feature_availability::assert_production_module_enabled_pg;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Column, PgConnection, Row};
use std::collections::BTreeMap;
use std::sync::Arc;

type PgResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// TS posting-setup capabilities (`posting-setup.ts:30`).
const POSTING_CAPABILITIES: [&str; 2] = SUPPLY_CAPABILITIES;
/// TS sales-goods capabilities (`sales-goods-posting-setup.ts:25`).
const SALES_GOODS_CAPABILITIES: [&str; 3] = [
    "sales.orders",
    "inventory.stock-core",
    "finance.sales-posting",
];

const CHARTS_SQL: &str = "SELECT c.id,c.name,c.base_currency,c.status,c.version,to_jsonb(c)::text source FROM finance_charts c WHERE c.company_id=$1 ORDER BY c.id";
const ACCOUNTS_SQL: &str = "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.currency,a.control_kind,a.status,a.version,to_jsonb(a)::text source FROM finance_accounts a WHERE a.company_id=$1 ORDER BY a.id";
const RECEIPT_SQL: &str = "SELECT record_id FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4";
const COMMERCE_STATE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=$1) configured, EXISTS(SELECT 1 FROM commerce_orders WHERE company_id=$1) OR EXISTS(SELECT 1 FROM commerce_stock_moves m JOIN commerce_warehouses w ON w.id=m.warehouse_id WHERE w.company_id=$1) OR EXISTS(SELECT 1 FROM commerce_stock s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=$1 AND (s.quantity_milli<>0 OR s.value_minor<>0)) OR EXISTS(SELECT 1 FROM commerce_goods_valuations WHERE company_id=$1) history";
const SCALE_SQL: &str =
    "SELECT scale::bigint FROM company_currency_scales WHERE company_id=$1 AND currency=$2";
// TS `finance_rd_approved_sales_defaults` (`?` -> `$1`).
const APPROVED_DEFAULTS_SQL: &str = "SELECT d.id,d.version,d.status,d.chart_id,d.currency,d.receivable_account_id,d.revenue_account_id,d.tax_account_id,to_jsonb(d)::text source FROM finance_sales_defaults d WHERE d.company_id=$1 ORDER BY d.id";
// TS `finance_rd_sales_goods_settings_image` (`?` -> `$1,$2,$3`, company bound thrice).
const SETTINGS_IMAGE_SQL: &str = "SELECT 'settings' kind,to_jsonb(s)::text source FROM company_money_settings s WHERE s.company_id=$1 UNION ALL SELECT 'scale:'||s.currency,to_jsonb(s)::text FROM company_currency_scales s WHERE s.company_id=$2 UNION ALL SELECT 'rate:'||r.id,to_jsonb(r)::text FROM company_fx_rates r WHERE r.company_id=$3 ORDER BY kind";
// TS `finance_rd_sales_goods_posting_history` (`?` -> `$1`).
const SALES_HISTORY_SQL: &str = "WITH scope AS(SELECT $1::text company_id),fulfillments AS MATERIALIZED(SELECT actual.* FROM (SELECT f.id,f.invoice_id,o.company_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE o.kind='sales') actual WHERE actual.company_id=(SELECT company_id FROM scope)),invoices AS MATERIALIZED(SELECT invoice.* FROM finance_invoices invoice WHERE invoice.company_id=(SELECT company_id FROM scope) AND (EXISTS(SELECT 1 FROM fulfillments f WHERE f.invoice_id=invoice.id) OR invoice.source_type='commerce_fulfillment' AND EXISTS(SELECT 1 FROM fulfillments f WHERE f.id=invoice.source_id))),payments AS MATERIALIZED(SELECT p.* FROM finance_payments p WHERE p.company_id=(SELECT company_id FROM scope) AND EXISTS(SELECT 1 FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id WHERE a.payment_id=p.id AND a.company_id=p.company_id)),reversals AS MATERIALIZED(SELECT r.* FROM finance_payment_reversals r JOIN payments p ON p.id=r.payment_id),primary_journals AS MATERIALIZED(SELECT journal_id id FROM invoices WHERE journal_id IS NOT NULL UNION SELECT journal_id FROM payments WHERE journal_id IS NOT NULL UNION SELECT fx_journal_id FROM payments WHERE fx_journal_id IS NOT NULL UNION SELECT reversal_journal_id FROM reversals UNION SELECT fx_reversal_journal_id FROM reversals WHERE fx_reversal_journal_id IS NOT NULL),journals AS MATERIALIZED(SELECT id FROM primary_journals UNION SELECT b.secondary_journal_id FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id=(SELECT company_id FROM scope))\n SELECT 'invoice:'||i.id kind,to_jsonb(i)::text source FROM invoices i\n UNION ALL SELECT 'invoice-line:'||l.id,to_jsonb(l)::text FROM finance_invoice_line_versions l JOIN invoices i ON i.id=l.invoice_id AND i.company_id=l.company_id\n UNION ALL SELECT 'allocation:'||a.id,to_jsonb(a)::text FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id AND i.company_id=a.company_id\n UNION ALL SELECT 'payment:'||p.id,to_jsonb(p)::text FROM payments p\n UNION ALL SELECT 'reversal:'||r.id,to_jsonb(r)::text FROM reversals r\n UNION ALL SELECT 'receipt:'||r.id,to_jsonb(r)::text FROM finance_customer_receipts r JOIN payments p ON p.id=r.payment_id AND p.company_id=r.company_id\n UNION ALL SELECT 'journal:'||j.id,to_jsonb(j)::text FROM finance_journals j JOIN journals actual ON actual.id=j.id WHERE j.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'capture:'||c.id,to_jsonb(c)::text FROM finance_financial_events c JOIN journals actual ON actual.id=c.journal_id WHERE c.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'book:'||b.secondary_journal_id,to_jsonb(b)::text FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'line:'||l.id,to_jsonb(l)::text FROM finance_journal_lines l JOIN journals actual ON actual.id=l.journal_id\n UNION ALL SELECT 'money:'||m.source_type||':'||m.source_id||':'||m.amount_kind,to_jsonb(m)::text FROM money_transaction_snapshots m WHERE m.company_id=(SELECT company_id FROM scope) AND (m.source_id IN(SELECT id FROM invoices) OR m.source_id IN(SELECT id FROM payments) OR m.source_id IN(SELECT id FROM journals))\n UNION ALL SELECT 'integrity',jsonb_build_object(\n 'fulfillmentInvoice',EXISTS(SELECT 1 FROM fulfillments f WHERE f.invoice_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_invoices i WHERE i.id=f.invoice_id AND i.company_id=f.company_id AND i.kind='receivable')),\n 'invoiceLink',EXISTS(SELECT 1 FROM invoices i JOIN fulfillments f ON i.source_type='commerce_fulfillment' AND i.source_id=f.id WHERE f.invoice_id IS DISTINCT FROM i.id),\n 'invoiceJournal',EXISTS(SELECT 1 FROM invoices i WHERE i.journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=i.journal_id AND j.company_id=i.company_id)),\n 'invoiceLine',EXISTS(SELECT 1 FROM finance_invoice_line_versions l JOIN invoices i ON i.id=l.invoice_id WHERE l.company_id<>i.company_id),\n 'allocation',EXISTS(SELECT 1 FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id LEFT JOIN finance_payments p ON p.id=a.payment_id WHERE a.company_id<>i.company_id OR p.company_id IS DISTINCT FROM i.company_id),\n 'paymentJournal',EXISTS(SELECT 1 FROM payments p WHERE p.journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.journal_id AND j.company_id=p.company_id) OR p.fx_journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.fx_journal_id AND j.company_id=p.company_id)),\n 'reversalJournal',EXISTS(SELECT 1 FROM reversals r JOIN payments p ON p.id=r.payment_id WHERE NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.reversal_journal_id AND j.company_id=p.company_id) OR r.fx_reversal_journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.fx_reversal_journal_id AND j.company_id=p.company_id)),\n 'book',EXISTS(SELECT 1 FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id<>(SELECT company_id FROM scope) OR NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=b.secondary_journal_id AND j.company_id=b.company_id)),\n 'capture',EXISTS(SELECT 1 FROM finance_financial_events c JOIN journals actual ON actual.id=c.journal_id WHERE c.company_id<>(SELECT company_id FROM scope)))::text\n ORDER BY kind,source";
// TS `commerce_rd_sales_goods_posting_document_state` (`?` -> `$1`).
const DOCUMENT_STATE_SQL: &str = r#"WITH scope AS(SELECT $1::text company_id),warehouses AS MATERIALIZED(SELECT w.id FROM commerce_warehouses w,scope WHERE w.company_id=scope.company_id),orders AS MATERIALIZED(SELECT o.* FROM commerce_orders o,scope WHERE o.company_id=scope.company_id),fulfillments AS MATERIALIZED(SELECT f.* FROM commerce_fulfillments f JOIN orders o ON o.id=f.order_id),lines AS MATERIALIZED(SELECT l.* FROM commerce_order_lines l JOIN orders o ON o.id=l.order_id)
  SELECT EXISTS(SELECT 1 FROM orders) history,
  (EXISTS(SELECT 1 FROM commerce_fulfillment_lines fl JOIN fulfillments f ON f.id=fl.fulfillment_id JOIN lines l ON l.id=fl.order_line_id WHERE l.item_type='stock')
  OR EXISTS(SELECT 1 FROM commerce_goods_valuations v,scope WHERE v.company_id=scope.company_id)
  OR EXISTS(SELECT 1 FROM commerce_stock_moves m JOIN warehouses w ON w.id=m.warehouse_id)
  OR EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN warehouses w ON w.id=s.warehouse_id WHERE s.quantity_milli<>0 OR s.value_minor<>0)
  OR EXISTS(SELECT 1 FROM (SELECT "id","warehouse_id","product_id","quantity_milli","value_minor","created_at","movement_date","source_type","source_id","source_number" FROM inventory_ledger) l JOIN warehouses w ON w.id=l.warehouse_id)
  OR EXISTS(SELECT 1 FROM (SELECT "lot_id","warehouse_id","quantity_milli","value_minor","version" FROM inventory_lot_balances) b JOIN warehouses w ON w.id=b.warehouse_id WHERE b.quantity_milli<>0 OR b.value_minor<>0)) goods,
  jsonb_build_array(
  (SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),
  (SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM lines l),
  (SELECT jsonb_agg(to_jsonb(f) ORDER BY f.id) FROM fulfillments f),
  (SELECT jsonb_agg(to_jsonb(fl) ORDER BY fl.id) FROM commerce_fulfillment_lines fl JOIN fulfillments f ON f.id=fl.fulfillment_id),
  (SELECT jsonb_agg(to_jsonb(v) ORDER BY v.fulfillment_id) FROM commerce_goods_valuations v,scope WHERE v.company_id=scope.company_id),
  (SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM commerce_stock_moves m JOIN warehouses w ON w.id=m.warehouse_id),
  (SELECT jsonb_agg(to_jsonb(s) ORDER BY s.warehouse_id,s.product_id) FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN warehouses w ON w.id=s.warehouse_id),
  (SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM (SELECT "id","warehouse_id","product_id","quantity_milli","value_minor","created_at","movement_date","source_type","source_id","source_number" FROM inventory_ledger) l JOIN warehouses w ON w.id=l.warehouse_id),
  (SELECT jsonb_agg(to_jsonb(b) ORDER BY b.warehouse_id,b.lot_id) FROM (SELECT "lot_id","warehouse_id","quantity_milli","value_minor","version" FROM inventory_lot_balances) b JOIN warehouses w ON w.id=b.warehouse_id))::text image"#;
// TS effective service join (`SQL_RD_COMMERCE_SETTINGS_IMAGE`, `?` -> `$1`).
const EFFECTIVE_SQL: &str = "SELECT s.*,c.base_currency,d.id approved_sales_defaults_id,COALESCE(d.receivable_account_id,s.receivable_account_id) receivable_account_id,COALESCE(d.revenue_account_id,s.revenue_account_id) revenue_account_id,CASE WHEN d.id IS NOT NULL THEN d.tax_account_id ELSE s.output_tax_account_id END output_tax_account_id FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) s JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id AND c.status='active' LEFT JOIN finance_sales_defaults d ON d.company_id=s.company_id AND d.chart_id=s.chart_id AND d.currency=s.currency AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) WHERE s.company_id=$1";
/// TS `finance_rd_commerce_sales_defaults` fallback arm
/// (`commerce-joined-facts.ts:11`): latest valid approved defaults when the
/// settings-image join misses. `?` -> `$1`, Slice A precedent.
const SALES_DEFAULTS_SQL: &str = "SELECT d.company_id,d.chart_id,d.currency,c.base_currency,d.id approved_sales_defaults_id,d.receivable_account_id,d.revenue_account_id,d.tax_account_id output_tax_account_id,NULL::text inventory_account_id,NULL::text cogs_account_id,NULL::text clearing_account_id,NULL::text payable_account_id,NULL::text input_tax_account_id,NULL::text cash_account_id FROM finance_sales_defaults d JOIN finance_charts c ON c.id=d.chart_id AND c.company_id=d.company_id AND c.status='active' WHERE d.company_id=$1 AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) ORDER BY d.created_at DESC,d.id LIMIT 1";

/// Finance reference role rules (TS `commerce-posting-setup.ts:15`).
const ACCOUNT_RULES: [(&str, &str, &str); 9] = [
    ("receivableAccountId", "asset", "receivable"),
    ("payableAccountId", "liability", "payable"),
    ("revenueAccountId", "revenue", "none"),
    ("inventoryAccountId", "asset", "none"),
    ("clearingAccountId", "liability", "none"),
    ("cogsAccountId", "expense", "none"),
    ("inputTaxAccountId", "asset", "none"),
    ("outputTaxAccountId", "liability", "none"),
    ("cashAccountId", "asset", "bank"),
];

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_POSTING_SETUP_UNAVAILABLE",
        "The Commerce posting setup is unavailable.",
    )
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

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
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

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn json_opt_str(value: &Option<String>) -> String {
    match value {
        Some(value) => json_str(value),
        None => "null".to_owned(),
    }
}

fn json_opt_i64(value: Option<i64>) -> String {
    match value {
        Some(value) => value.to_string(),
        None => "null".to_owned(),
    }
}

/// TS `actor.authority` rendered in TS insertion order
/// `{sessionId,revision,assignmentVersion}` (`native-account-context.ts`).
/// `serde_json::Map` sorts keys alphabetically without `preserve_order`,
/// so the object is rendered field by field, never via `to_string`.
fn json_authority(value: &Option<Value>) -> String {
    match value {
        Some(Value::Object(fields)) => {
            let session = match fields.get("sessionId") {
                Some(Value::String(session)) => json_str(session),
                _ => "null".to_owned(),
            };
            let number = |key: &str| match fields.get(key) {
                Some(Value::Number(number)) => number.to_string(),
                _ => "null".to_owned(),
            };
            format!(
                "{{\"sessionId\":{},\"revision\":{},\"assignmentVersion\":{}}}",
                session,
                number("revision"),
                number("assignmentVersion")
            )
        }
        Some(value) => serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned()),
        None => "null".to_owned(),
    }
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

/// TS GET pre-check (`posting-setup.ts:47` / `sales-goods-posting-setup.ts:48`):
/// holding scope, no branch/department narrowing, `finance.read` + `finance.write`.
fn authority_ready(session: &PostingPrereqSession) -> bool {
    let actor = &session.actor;
    actor.scope_kind == "holding"
        && actor.branch_id.is_none()
        && actor.department_id.is_none()
        && session.has_permission("finance.read")
        && session.has_permission("finance.write")
}

/// TS POST authority throw order: permissions, then Company scope
/// (posting-setup `COMPANY_FINANCE_REQUIRED`, sales-goods
/// `COMPANY_SCOPE_REQUIRED`). Module enablement runs in-unit beside it.
fn require_post_authority(
    session: &PostingPrereqSession,
    sales_goods: bool,
) -> Result<(), BusinessError> {
    if !session.has_permission("finance.read") || !session.has_permission("finance.write") {
        return Err(permission_required());
    }
    let actor = &session.actor;
    if actor.scope_kind != "holding" || actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(if sales_goods {
            BusinessError::new(
                FailureKind::Forbidden,
                "COMPANY_SCOPE_REQUIRED",
                "Use a current Company Finance assignment for Sales goods posting setup.",
            )
        } else {
            BusinessError::new(
                FailureKind::Forbidden,
                "COMPANY_FINANCE_REQUIRED",
                "Use a Company Finance assignment for initial posting configuration.",
            )
        });
    }
    Ok(())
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

fn every_allowed(
    accesses: &BTreeMap<String, FinancePurchasedAccess>,
    capabilities: &[&str],
    purpose: FinanceCapabilityPurpose,
) -> PgResult<bool> {
    let mut allowed = true;
    for capability in capabilities {
        allowed = allowed && purpose_flag(access_for(accesses, capability)?, purpose).0;
    }
    Ok(allowed)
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

#[derive(Clone, Debug)]
struct ChartRow {
    id: String,
    name: String,
    base_currency: String,
    status: String,
    source: String,
}

#[derive(Clone, Debug)]
struct AccountRow {
    id: String,
    chart_id: String,
    code: String,
    name: String,
    category: String,
    currency: Option<String>,
    control_kind: String,
    status: String,
    source: String,
}

#[derive(Clone, Debug)]
struct KindSourceRow {
    kind: String,
    source: String,
}

#[derive(Clone, Debug)]
struct EditionRow {
    id: String,
    version: i64,
    status: String,
    chart_id: String,
    currency: String,
    receivable_account_id: String,
    revenue_account_id: String,
    tax_account_id: Option<String>,
    source: String,
}

#[derive(Clone, Debug, Default)]
struct Refs {
    charts: Vec<ChartRow>,
    accounts: Vec<AccountRow>,
    /// TS `references.image`: JSON of the chart/account source strings.
    image: String,
}

fn sources_array(sources: &[String]) -> String {
    let parts: Vec<String> = sources.iter().map(|s| json_str(s)).collect();
    format!("[{}]", parts.join(","))
}

fn kind_source_json(row: &KindSourceRow) -> String {
    format!(
        "{{\"kind\":{},\"source\":{}}}",
        json_str(&row.kind),
        json_str(&row.source)
    )
}

fn kind_source_array(rows: &[KindSourceRow]) -> String {
    let parts: Vec<String> = rows.iter().map(kind_source_json).collect();
    format!("[{}]", parts.join(","))
}

async fn read_refs(connection: &mut PgConnection, company_id: &str) -> PgResult<Refs> {
    let mut refs = Refs::default();
    for row in sqlx::query(CHARTS_SQL)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?
    {
        refs.charts.push(ChartRow {
            id: text(&row, "id")?,
            name: text(&row, "name")?,
            base_currency: text(&row, "base_currency")?,
            status: text(&row, "status")?,
            source: text(&row, "source")?,
        });
    }
    for row in sqlx::query(ACCOUNTS_SQL)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?
    {
        refs.accounts.push(AccountRow {
            id: text(&row, "id")?,
            chart_id: text(&row, "chart_id")?,
            code: text(&row, "code")?,
            name: text(&row, "name")?,
            category: text(&row, "category")?,
            currency: opt_text(&row, "currency")?,
            control_kind: text(&row, "control_kind")?,
            status: text(&row, "status")?,
            source: text(&row, "source")?,
        });
    }
    let chart_sources: Vec<String> = refs.charts.iter().map(|r| r.source.clone()).collect();
    let account_sources: Vec<String> = refs.accounts.iter().map(|r| r.source.clone()).collect();
    refs.image = format!(
        "[{},{}]",
        sources_array(&chart_sources),
        sources_array(&account_sources)
    );
    Ok(refs)
}

async fn read_commerce_state(
    connection: &mut PgConnection,
    company_id: &str,
) -> PgResult<(bool, bool)> {
    let row = sqlx::query(COMMERCE_STATE_SQL)
        .bind(company_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    Ok((
        row.try_get::<bool, _>("configured")
            .map_err(|_| PgTransactionError::Business(unavailable()))?,
        row.try_get::<bool, _>("history")
            .map_err(|_| PgTransactionError::Business(unavailable()))?,
    ))
}

async fn receipt_exists(
    connection: &mut PgConnection,
    key: &str,
    operation: &str,
    actor_id: &str,
    company_id: &str,
) -> PgResult<bool> {
    let row = sqlx::query_scalar::<_, Option<String>>(RECEIPT_SQL)
        .bind(key)
        .bind(operation)
        .bind(actor_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    Ok(row.is_some_and(|record_id| record_id.is_some()))
}

async fn read_kind_source(
    sql: &'static str,
    connection: &mut PgConnection,
    company_id: &str,
    thrice: bool,
) -> PgResult<Vec<KindSourceRow>> {
    let mut query = sqlx::query(sql).bind(company_id);
    if thrice {
        query = query.bind(company_id).bind(company_id);
    }
    let mut rows = Vec::new();
    for row in query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?
    {
        rows.push(KindSourceRow {
            kind: text(&row, "kind")?,
            source: text(&row, "source")?,
        });
    }
    Ok(rows)
}

fn row_value(row: &sqlx::postgres::PgRow) -> PgResult<Value> {
    let mut map = serde_json::Map::new();
    for (index, column) in row.columns().iter().enumerate() {
        let value = match row.try_get::<Option<String>, _>(index) {
            Ok(Some(text)) => Value::String(text),
            Ok(None) => Value::Null,
            Err(_) => match row.try_get::<Option<i64>, _>(index) {
                Ok(Some(number)) => serde_json::json!(number),
                _ => Value::Null,
            },
        };
        map.insert(column.name().to_owned(), value);
    }
    Ok(Value::Object(map))
}

/// TS effective joined Sales service (`approved-sales-posting-defaults.ts:11`):
/// `chart_id,currency,receivable_account_id,revenue_account_id,output_tax_account_id`
/// rendered in that key order, or `null` when no effective row exists.
fn service_json(effective: &Option<Value>) -> String {
    let Some(effective) = effective else {
        return "null".to_owned();
    };
    let field = |key: &str| match effective.get(key) {
        Some(Value::String(value)) => json_str(value),
        _ => "null".to_owned(),
    };
    format!(
        "{{\"chart_id\":{},\"currency\":{},\"receivable_account_id\":{},\"revenue_account_id\":{},\"output_tax_account_id\":{}}}",
        field("chart_id"),
        field("currency"),
        field("receivable_account_id"),
        field("revenue_account_id"),
        field("output_tax_account_id")
    )
}

#[derive(Clone, Debug)]
struct FinanceState {
    refs: Refs,
    defaults: Option<EditionRow>,
    expected_sales_defaults: Option<(String, i64)>,
    service: String,
    history_invalid: bool,
    defaults_blocked: bool,
    image: String,
}

async fn read_finance_state(
    connection: &mut PgConnection,
    company_id: &str,
) -> PgResult<FinanceState> {
    let refs = read_refs(connection, company_id).await?;
    let mut editions = Vec::new();
    for row in sqlx::query(APPROVED_DEFAULTS_SQL)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?
    {
        editions.push(EditionRow {
            id: text(&row, "id")?,
            version: integer(&row, "version")?,
            status: text(&row, "status")?,
            chart_id: text(&row, "chart_id")?,
            currency: text(&row, "currency")?,
            receivable_account_id: text(&row, "receivable_account_id")?,
            revenue_account_id: text(&row, "revenue_account_id")?,
            tax_account_id: opt_text(&row, "tax_account_id")?,
            source: text(&row, "source")?,
        });
    }
    // TS `readCommerceSettings1`: settings image, else the approved
    // sales-defaults fallback (`commerce-joined-facts.ts:11`).
    let mut effective_row = sqlx::query(EFFECTIVE_SQL)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    if effective_row.is_none() {
        effective_row = sqlx::query(SALES_DEFAULTS_SQL)
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| PgTransactionError::Business(unavailable()))?;
    }
    let effective = match effective_row {
        Some(row) => Some(row_value(&row)?),
        None => None,
    };
    let approved_id = effective
        .as_ref()
        .and_then(|v| v.get("approved_sales_defaults_id"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let defaults = editions
        .iter()
        .find(|row| approved_id.as_deref() == Some(row.id.as_str()) && row.status == "approved")
        .cloned();
    let expected_sales_defaults = defaults.as_ref().map(|d| (d.id.clone(), d.version));
    let defaults_blocked =
        defaults.is_none() && editions.iter().any(|row| row.status == "approved");
    let service = service_json(&effective);
    let money = read_kind_source(SETTINGS_IMAGE_SQL, connection, company_id, true).await?;
    let history = read_kind_source(SALES_HISTORY_SQL, connection, company_id, false).await?;
    let history_invalid = history.iter().any(|row| {
        row.kind == "integrity"
            && serde_json::from_str::<Value>(&row.source).is_ok_and(|parsed| {
                parsed
                    .as_object()
                    .is_some_and(|object| object.values().any(|v| v.as_bool() == Some(true)))
            })
    });
    let edition_sources: Vec<String> = editions.iter().map(|r| r.source.clone()).collect();
    let image = format!(
        "[{},{},{},{}]",
        json_str(&refs.image),
        sources_array(&edition_sources),
        kind_source_array(&money),
        kind_source_array(&history)
    );
    Ok(FinanceState {
        refs,
        defaults,
        expected_sales_defaults,
        service,
        history_invalid,
        defaults_blocked,
        image,
    })
}

#[derive(Clone, Debug)]
struct DocumentState {
    history: bool,
    goods: bool,
    image: String,
}

async fn read_document_state(
    connection: &mut PgConnection,
    company_id: &str,
) -> PgResult<DocumentState> {
    let row = sqlx::query(DOCUMENT_STATE_SQL)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?
        .ok_or_else(|| {
            PgTransactionError::Business(BusinessError::new(
                FailureKind::Unavailable,
                "SALES_GOODS_POSTING_SOURCE_UNAVAILABLE",
                "The original Sales posting source is unavailable.",
            ))
        })?;
    Ok(DocumentState {
        history: row
            .try_get::<bool, _>("history")
            .map_err(|_| PgTransactionError::Business(unavailable()))?,
        goods: row
            .try_get::<bool, _>("goods")
            .map_err(|_| PgTransactionError::Business(unavailable()))?,
        image: text(&row, "image")?,
    })
}

fn documents_json(documents: &DocumentState) -> String {
    format!(
        "{{\"history\":{},\"goods\":{},\"image\":{}}}",
        documents.history,
        documents.goods,
        json_str(&documents.image)
    )
}

fn configuration_json(configuration: &Option<Value>) -> String {
    let Some(configuration) = configuration else {
        return "null".to_owned();
    };
    let field = |key: &str| match configuration.get(key) {
        Some(Value::String(value)) => json_str(value),
        _ => "null".to_owned(),
    };
    format!(
        "{{\"chartId\":{},\"currency\":{},\"receivableAccountId\":{},\"payableAccountId\":{},\"revenueAccountId\":{},\"inventoryAccountId\":{},\"clearingAccountId\":{},\"cogsAccountId\":{},\"inputTaxAccountId\":{},\"outputTaxAccountId\":{},\"cashAccountId\":{}}}",
        field("chartId"),
        field("currency"),
        field("receivableAccountId"),
        field("payableAccountId"),
        field("revenueAccountId"),
        field("inventoryAccountId"),
        field("clearingAccountId"),
        field("cogsAccountId"),
        field("inputTaxAccountId"),
        field("outputTaxAccountId"),
        field("cashAccountId")
    )
}

/// TS posting-setup `contextKey` tuple (`posting-setup.ts:38`), image last.
fn posting_authority_tuple(session: &PostingPrereqSession) -> String {
    let actor = &session.actor;
    format!(
        "[{},{},{},{},{},{},{},{},{},{},{},{}]",
        json_str(&session.holding_id),
        json_str(&actor.company_id),
        json_opt_str(&actor.branch_id),
        json_opt_str(&actor.department_id),
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        json_authority(&session.authority),
        json_opt_i64(session.queued_assignment_version),
        json_opt_i64(session.identity_version),
        json_opt_i64(session.role_revision),
        json_opt_i64(session.hr_appointment_version),
    )
}

fn posting_context_key(session: &PostingPrereqSession, references_image: &str) -> String {
    let tuple = posting_authority_tuple(session);
    let inner = &tuple[1..tuple.len() - 1];
    sha256_hex(&format!("[{},{}]", inner, json_str(references_image)))
}

/// TS sales-goods `authorityImage` (`sales-goods-posting-setup.ts:38`): the
/// JSON string whose last element is the whole IAM projection object.
fn sales_authority_image(session: &PostingPrereqSession) -> String {
    let actor = &session.actor;
    let iam =
        if !actor.iam_json.is_empty() && serde_json::from_str::<Value>(&actor.iam_json).is_ok() {
            actor.iam_json.clone()
        } else {
            "null".to_owned()
        };
    format!(
        "[{},{},{},{},{},{},{},{},{}]",
        json_str(&session.holding_id),
        json_str(&actor.company_id),
        json_opt_str(&actor.branch_id),
        json_opt_str(&actor.department_id),
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        json_authority(&session.authority),
        iam,
    )
}

fn expected_sales_defaults_json(expected: &Option<(String, i64)>) -> String {
    match expected {
        Some((id, version)) => format!("{{\"id\":{},\"version\":{}}}", json_str(id), version),
        None => "null".to_owned(),
    }
}

/// TS sales-goods `contextKey` (`sales-goods-posting-setup.ts:39`).
fn sales_goods_context_key(
    session: &PostingPrereqSession,
    finance: &FinanceState,
    documents: &DocumentState,
    configuration: &Option<Value>,
) -> String {
    sha256_hex(&format!(
        "[{},{},{},{},{},{}]",
        json_str(&sales_authority_image(session)),
        json_str(&finance.image),
        finance.service,
        expected_sales_defaults_json(&finance.expected_sales_defaults),
        documents_json(documents),
        configuration_json(configuration),
    ))
}

fn chart_views(refs: &Refs) -> Value {
    Value::Array(
        refs.charts.iter().filter(|row| row.status == "active").map(|row| {
            serde_json::json!({"id": row.id, "name": row.name, "baseCurrency": row.base_currency})
        }).collect(),
    )
}

fn account_views(refs: &Refs) -> Value {
    let base_currency: BTreeMap<String, String> = refs
        .charts
        .iter()
        .map(|c| (c.id.clone(), c.base_currency.clone()))
        .collect();
    Value::Array(
        refs.accounts.iter().filter(|row| row.status == "active").map(|row| {
            // Legacy rows may carry a NULL currency meaning the chart base
            // currency (finance prereq account projection precedent).
            let currency = row.currency.clone().or_else(|| base_currency.get(&row.chart_id).cloned()).unwrap_or_default();
            serde_json::json!({"id": row.id, "chartId": row.chart_id, "code": row.code, "name": row.name, "category": row.category, "currency": currency, "controlKind": row.control_kind})
        }).collect(),
    )
}

fn posting_unavailable(company_id: &str, reason: &'static str) -> Value {
    serde_json::json!({"companyId": company_id, "available": false, "configured": null, "version": null, "canConfigure": false, "contextKey": null, "configuration": null, "charts": [], "accounts": [], "unavailableReason": reason})
}

fn sales_goods_unavailable(company_id: &str, reason: &'static str) -> Value {
    serde_json::json!({"companyId": company_id, "available": false, "configured": null, "version": null, "canConfigure": false, "contextKey": null, "configuration": null, "charts": [], "accounts": [], "expectedSalesDefaults": null, "requiresApprovedDefaults": false, "unavailableReason": reason})
}

/// TS `requireFinanceMoneyScale`: ISO scale (definition scale, else the
/// company-configured scale) must resolve and must be 2.
async fn require_money_scale(
    connection: &mut PgConnection,
    company_id: &str,
    currency: &str,
) -> PgResult<()> {
    let configured: Option<Option<i64>> = sqlx::query_scalar(SCALE_SQL)
        .bind(company_id)
        .bind(currency)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    let configured = configured.flatten();
    let rules =
        embedded_currency_rules().map_err(|_| PgTransactionError::Business(unavailable()))?;
    let scale = rules.scale(currency, configured).map_err(|_| {
        PgTransactionError::Business(BusinessError::invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Configure the currency scale.",
        ))
    })?;
    if scale != 2 {
        return Err(PgTransactionError::Business(BusinessError::invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        )));
    }
    Ok(())
}

/// TS `validateCommercePostingFinanceReferences` over already-read refs.
async fn validate_references(
    connection: &mut PgConnection,
    company_id: &str,
    refs: &Refs,
    input: &PostingSetupInput,
) -> PgResult<()> {
    let chart = refs
        .charts
        .iter()
        .find(|row| row.id == input.get("chartId").unwrap_or_default() && row.status == "active")
        .ok_or_else(|| {
            PgTransactionError::Business(BusinessError::invalid(
                "COMMERCE_POSTING_ACCOUNTS_INVALID",
                "Choose an active chart belonging to this Company.",
            ))
        })?;
    let input_currency = input.get("currency").unwrap_or_default();
    for (field, category, control) in ACCOUNT_RULES {
        let wanted = input.get(field).unwrap_or_default();
        let account = refs.accounts.iter().find(|row| row.id == wanted);
        let valid = account.is_some_and(|account| {
            account.status == "active"
                && account.chart_id == chart.id
                && account.category == category
                && account.control_kind == control
                && (account.currency.as_deref() == Some(input_currency)
                    || account.currency.as_deref() == Some(chart.base_currency.as_str()))
        });
        if !valid {
            return Err(PgTransactionError::Business(BusinessError::invalid(
                "COMMERCE_POSTING_ACCOUNTS_INVALID",
                "Every selected posting role must use an active Company account in the selected chart with its original category, control and currency meaning.",
            )));
        }
    }
    require_money_scale(connection, company_id, input_currency).await?;
    require_money_scale(connection, company_id, &chart.base_currency).await?;
    Ok(())
}

fn same_mapping(configuration: &Option<Value>, input: &PostingSetupInput) -> bool {
    let Some(configuration) = configuration else {
        return false;
    };
    [
        "chartId",
        "currency",
        "receivableAccountId",
        "payableAccountId",
        "revenueAccountId",
        "inventoryAccountId",
        "clearingAccountId",
        "cogsAccountId",
        "inputTaxAccountId",
        "outputTaxAccountId",
        "cashAccountId",
    ]
    .iter()
    .all(|field| configuration.get(*field).and_then(Value::as_str) == input.get(field))
}

async fn resolve_drift(
    sessions: &Arc<dyn PostingPrereqSessionPort>,
    host: &str,
    holding_slug: &str,
    headers: &HeaderMap,
) -> PgResult<PostingPrereqSession> {
    sessions
        .resolve(host, holding_slug, headers)
        .await
        .map_err(PgTransactionError::Business)
}

fn emergency_until(session: &PostingPrereqSession) -> String {
    match serde_json::from_str::<Value>(&session.actor.iam_json) {
        Ok(parsed) => parsed
            .get("emergencyUntil")
            .cloned()
            .unwrap_or(Value::Null)
            .to_string(),
        Err(_) => "null".to_owned(),
    }
}

/// Whether `iam_json` parses to an object carrying a `permissions`
/// array, so the sales-goods image (whole iam verbatim) can cover
/// permission drift. Empty/invalid iam reads `null` on both sides in
/// the image, and a bare `{}` carries no permissions at all.
fn iam_known(session: &PostingPrereqSession) -> bool {
    serde_json::from_str::<Value>(&session.actor.iam_json)
        .is_ok_and(|value| value.get("permissions").is_some_and(Value::is_array))
}

/// Drift-only compare (G5): the pinned posting tuple / sales-goods
/// image plus the fields those preimages exclude but downstream reads
/// — posting: `finance.read`/`finance.write` bits and
/// `emergencyUntil`; sales-goods: `queued_assignment_version`, with a
/// permissions/person fallback when either iam is not known (above).
/// Preimages stay byte-identical.
fn drift_changed(
    session: &PostingPrereqSession,
    current: &PostingPrereqSession,
    sales_goods: bool,
) -> bool {
    if sales_goods {
        sales_authority_image(session) != sales_authority_image(current)
            || json_opt_i64(session.queued_assignment_version)
                != json_opt_i64(current.queued_assignment_version)
            || ((!iam_known(session) || !iam_known(current))
                && (session.permissions != current.permissions
                    || session.person_user_ids != current.person_user_ids))
    } else {
        posting_authority_tuple(session) != posting_authority_tuple(current)
            || session.has_permission("finance.read") != current.has_permission("finance.read")
            || session.has_permission("finance.write") != current.has_permission("finance.write")
            || emergency_until(session) != emergency_until(current)
    }
}

async fn posting_view_unit(
    connection: &mut PgConnection,
    purchases: &Arc<dyn PostingPrereqPurchasePort>,
    sessions: &Arc<dyn PostingPrereqSessionPort>,
    host: String,
    holding_slug: String,
    headers: HeaderMap,
    session: PostingPrereqSession,
) -> PgResult<Value> {
    lock_finance_setup_sources(connection).await?;
    let company_id = session.actor.company_id.clone();
    assert_modules(connection, &company_id, &["procurement", "finance"]).await?;
    let accesses = purchases
        .read_purchased_accesses(
            connection,
            FinanceEnforcementMode::Enforced,
            &company_id,
            &POSTING_CAPABILITIES,
        )
        .await?;
    if !every_allowed(
        &accesses,
        &POSTING_CAPABILITIES,
        FinanceCapabilityPurpose::History,
    )? {
        return Ok(posting_unavailable(&company_id, "purchase-required"));
    }
    let configuration = current_mapping(connection, &company_id).await?;
    let refs = read_refs(connection, &company_id).await?;
    let (_, history) = read_commerce_state(connection, &company_id).await?;
    let new_work = every_allowed(
        &accesses,
        &POSTING_CAPABILITIES,
        FinanceCapabilityPurpose::NewWork,
    )?;
    let current = resolve_drift(sessions, &host, &holding_slug, &headers).await?;
    if drift_changed(&session, &current, false) {
        return Err(conflict(
            "COMMERCE_POSTING_CONTEXT_CHANGED",
            "The selected Finance authority changed during setup discovery.",
        )
        .into());
    }
    if !authority_ready(&current) {
        return Ok(posting_unavailable(
            &current.actor.company_id,
            "authority-required",
        ));
    }
    assert_modules(
        connection,
        &current.actor.company_id,
        &["procurement", "finance"],
    )
    .await?;
    purchase_verdict(
        &accesses,
        &POSTING_CAPABILITIES,
        FinanceCapabilityPurpose::History,
    )?
    .require()
    .map_err(PgTransactionError::Business)?;
    let configured = configuration.is_some();
    Ok(serde_json::json!({
        "companyId": company_id,
        "available": true,
        "configured": configured,
        "version": if configured { 1 } else { 0 },
        "canConfigure": !configured && !history && new_work,
        "contextKey": posting_context_key(&current, &refs.image),
        "configuration": configuration,
        "unavailableReason": null,
        "charts": chart_views(&refs),
        "accounts": account_views(&refs),
    }))
}

async fn sales_goods_view_unit(
    connection: &mut PgConnection,
    purchases: &Arc<dyn PostingPrereqPurchasePort>,
    sessions: &Arc<dyn PostingPrereqSessionPort>,
    host: String,
    holding_slug: String,
    headers: HeaderMap,
    session: PostingPrereqSession,
) -> PgResult<Value> {
    lock_finance_setup_sources(connection).await?;
    let company_id = session.actor.company_id.clone();
    assert_modules(connection, &company_id, &["sales", "finance"]).await?;
    let accesses = purchases
        .read_purchased_accesses(
            connection,
            FinanceEnforcementMode::Enforced,
            &company_id,
            &SALES_GOODS_CAPABILITIES,
        )
        .await?;
    if !every_allowed(
        &accesses,
        &SALES_GOODS_CAPABILITIES,
        FinanceCapabilityPurpose::History,
    )? {
        return Ok(sales_goods_unavailable(&company_id, "purchase-required"));
    }
    let configuration = current_mapping(connection, &company_id).await?;
    let finance = read_finance_state(connection, &company_id).await?;
    let documents = read_document_state(connection, &company_id).await?;
    let configured = configuration.is_some();
    let reason: Option<&'static str> = if configured {
        None
    } else if documents.goods || finance.history_invalid {
        Some("goods-history-requires-review")
    } else if finance.defaults_blocked || (documents.history && finance.defaults.is_none()) {
        Some("sales-defaults-required")
    } else {
        None
    };
    let current = resolve_drift(sessions, &host, &holding_slug, &headers).await?;
    if drift_changed(&session, &current, true) {
        return Err(conflict(
            "SALES_GOODS_POSTING_CONTEXT_CHANGED",
            "The selected Finance authority changed during Sales goods setup discovery.",
        )
        .into());
    }
    if !authority_ready(&current) {
        return Ok(sales_goods_unavailable(
            &current.actor.company_id,
            "authority-required",
        ));
    }
    assert_modules(connection, &current.actor.company_id, &["sales", "finance"]).await?;
    purchase_verdict(
        &accesses,
        &SALES_GOODS_CAPABILITIES,
        FinanceCapabilityPurpose::History,
    )?
    .require()
    .map_err(PgTransactionError::Business)?;
    let new_work = every_allowed(
        &accesses,
        &SALES_GOODS_CAPABILITIES,
        FinanceCapabilityPurpose::NewWork,
    )?;
    Ok(serde_json::json!({
        "companyId": company_id,
        "available": true,
        "configured": configured,
        "version": if configured { 1 } else { 0 },
        "canConfigure": !configured && reason.is_none() && new_work,
        "contextKey": sales_goods_context_key(&current, &finance, &documents, &configuration),
        "configuration": configuration,
        "expectedSalesDefaults": match &finance.expected_sales_defaults {
            Some((id, version)) => serde_json::json!({"id": id, "version": version}),
            None => Value::Null,
        },
        "requiresApprovedDefaults": documents.history,
        "charts": chart_views(&finance.refs),
        "accounts": account_views(&finance.refs),
        "unavailableReason": reason,
    }))
}

struct InitPosting<'a> {
    purchases: &'a Arc<dyn PostingPrereqPurchasePort>,
    sessions: &'a Arc<dyn PostingPrereqSessionPort>,
    host: &'a str,
    holding_slug: &'a str,
    headers: &'a HeaderMap,
    session: &'a PostingPrereqSession,
    raw: &'a Value,
    input: &'a PostingSetupInput,
    key: &'a str,
    now: i64,
}

async fn init_posting_unit(
    connection: &mut PgConnection,
    args: &InitPosting<'_>,
) -> PgResult<Value> {
    lock_finance_setup_sources(connection).await?;
    let company_id = args.session.actor.company_id.clone();
    let user_id = args.session.actor.user_id.clone();
    require_post_authority(args.session, false).map_err(PgTransactionError::Business)?;
    assert_modules(connection, &company_id, &["procurement", "finance"]).await?;
    let replay = receipt_exists(connection, args.key, POSTING_OPERATION, &user_id, &company_id).await?;
    let accesses = args.purchases
        .read_purchased_accesses(
            connection,
            FinanceEnforcementMode::Enforced,
            &company_id,
            &POSTING_CAPABILITIES,
        )
        .await?;
    let purpose = if replay {
        FinanceCapabilityPurpose::History
    } else {
        FinanceCapabilityPurpose::NewWork
    };
    purchase_verdict(&accesses, &POSTING_CAPABILITIES, purpose)?
        .require()
        .map_err(PgTransactionError::Business)?;
    let mut expected_context = String::new();
    let mut references_image = String::new();
    if !replay {
        let configuration = current_mapping(connection, &company_id).await?;
        if configuration.is_some() {
            return Err(conflict("COMMERCE_POSTING_ALREADY_CONFIGURED", "The existing Company posting mapping is retained. Initial setup cannot replace it.").into());
        }
        let refs = read_refs(connection, &company_id).await?;
        references_image = refs.image.clone();
        expected_context = posting_context_key(args.session, &refs.image);
        if expected_context != args.input.context_key {
            return Err(conflict("COMMERCE_POSTING_CONTEXT_CHANGED", "The selected work context or accounting references changed. Keep your draft and review the current setup.").into());
        }
        validate_references(connection, &company_id, &refs, args.input).await?;
    }
    let result = initialize_posting_setup(
        connection,
        &company_id,
        &user_id,
        args.raw,
        args.key,
        args.now,
        &expected_context,
    )
    .await?;
    let current = resolve_drift(args.sessions, args.host, args.holding_slug, args.headers).await?;
    if drift_changed(args.session, &current, false) {
        return Err(conflict(
            "COMMERCE_POSTING_CONTEXT_CHANGED",
            "The selected Finance authority changed before configuration completed.",
        )
        .into());
    }
    require_post_authority(&current, false).map_err(PgTransactionError::Business)?;
    assert_modules(
        connection,
        &current.actor.company_id,
        &["procurement", "finance"],
    )
    .await?;
    if !same_mapping(&current_mapping(connection, &company_id).await?, args.input) {
        return Err(conflict(
            "COMMERCE_POSTING_SOURCE_CHANGED",
            "The original Company posting mapping changed before completion.",
        )
        .into());
    }
    if !replay {
        let after = read_refs(connection, &company_id).await?;
        if after.image != references_image {
            return Err(conflict(
                "COMMERCE_POSTING_SOURCE_CHANGED",
                "The original accounting references changed before completion.",
            )
            .into());
        }
        let (_, history) = read_commerce_state(connection, &company_id).await?;
        if history {
            return Err(conflict("COMMERCE_POSTING_HISTORY_REQUIRES_REVIEW", "Existing Commerce source history needs its original owner reconciliation; initial setup cannot rebind it.").into());
        }
    }
    Ok(result)
}

fn approved_default_matches(defaults: &Option<EditionRow>, input: &PostingSetupInput) -> bool {
    let Some(defaults) = defaults else {
        return true;
    };
    input.get("chartId") == Some(defaults.chart_id.as_str())
        && input.get("currency") == Some(defaults.currency.as_str())
        && input.get("receivableAccountId") == Some(defaults.receivable_account_id.as_str())
        && input.get("revenueAccountId") == Some(defaults.revenue_account_id.as_str())
        && (defaults.tax_account_id.is_none()
            || input.get("outputTaxAccountId") == defaults.tax_account_id.as_deref())
}

struct InitSalesGoods<'a> {
    purchases: &'a Arc<dyn PostingPrereqPurchasePort>,
    sessions: &'a Arc<dyn PostingPrereqSessionPort>,
    host: &'a str,
    holding_slug: &'a str,
    headers: &'a HeaderMap,
    session: &'a PostingPrereqSession,
    raw: &'a Value,
    input: &'a SalesGoodsPostingSetupInput,
    key: &'a str,
    now: i64,
}

async fn init_sales_goods_unit(
    connection: &mut PgConnection,
    args: &InitSalesGoods<'_>,
) -> PgResult<Value> {
    lock_finance_setup_sources(connection).await?;
    let company_id = args.session.actor.company_id.clone();
    let user_id = args.session.actor.user_id.clone();
    require_post_authority(args.session, true).map_err(PgTransactionError::Business)?;
    assert_modules(connection, &company_id, &["sales", "finance"]).await?;
    let replay = receipt_exists(
        connection,
        args.key,
        SALES_GOODS_OPERATION,
        &user_id,
        &company_id,
    )
    .await?;
    let accesses = args.purchases
        .read_purchased_accesses(
            connection,
            FinanceEnforcementMode::Enforced,
            &company_id,
            &SALES_GOODS_CAPABILITIES,
        )
        .await?;
    let purpose = if replay {
        FinanceCapabilityPurpose::History
    } else {
        FinanceCapabilityPurpose::NewWork
    };
    purchase_verdict(&accesses, &SALES_GOODS_CAPABILITIES, purpose)?
        .require()
        .map_err(PgTransactionError::Business)?;
    let configuration = current_mapping(connection, &company_id).await?;
    let finance = read_finance_state(connection, &company_id).await?;
    let documents = read_document_state(connection, &company_id).await?;
    let computed_context = sales_goods_context_key(args.session, &finance, &documents, &configuration);
    if !replay {
        if configuration.is_some() {
            return Err(conflict("COMMERCE_POSTING_ALREADY_CONFIGURED", "The existing Company posting mapping is retained. Initial setup cannot replace it.").into());
        }
        if args.input.base.context_key != computed_context {
            return Err(conflict("SALES_GOODS_POSTING_CONTEXT_CHANGED", "The selected context, reviewed defaults or original documents changed. Keep the draft and review the current setup.").into());
        }
        if documents.goods {
            return Err(conflict("SALES_GOODS_POSTING_HISTORY_REQUIRES_REVIEW", "Goods economics without their original mapping require owner reconciliation. Initial Sales setup cannot repair them.").into());
        }
        if finance.history_invalid {
            return Err(conflict("SALES_GOODS_POSTING_HISTORY_REQUIRES_REVIEW", "The existing Sales financial source has a missing or foreign owner relationship. Reconcile the original source before initial goods setup.").into());
        }
        validate_references(connection, &company_id, &finance.refs, &args.input.base).await?;
        if finance.defaults_blocked || (documents.history && finance.defaults.is_none()) {
            return Err(conflict("SALES_DEFAULTS_REQUIRED", "Restore or independently approve current Sales defaults before adding goods posting to existing documents.").into());
        }
        if args.input.expected_sales_defaults != finance.expected_sales_defaults {
            return Err(conflict("SALES_GOODS_POSTING_DEFAULTS_CHANGED", "The reviewed Sales defaults edition changed. Keep the mapping draft and review the current edition.").into());
        }
        if !approved_default_matches(&finance.defaults, &args.input.base) {
            return Err(conflict("SALES_GOODS_POSTING_DEFAULTS_CHANGED", "Retain the current independently approved Sales ledger, currency, receivable, revenue and VAT settings.").into());
        }
    }
    let expected_context = if replay {
        String::new()
    } else {
        computed_context
    };
    let result = initialize_sales_goods_posting_setup(
        connection,
        &company_id,
        &user_id,
        args.raw,
        args.key,
        args.now,
        &expected_context,
    )
    .await?;
    let current = resolve_drift(args.sessions, args.host, args.holding_slug, args.headers).await?;
    if drift_changed(args.session, &current, true) {
        return Err(conflict(
            "SALES_GOODS_POSTING_CONTEXT_CHANGED",
            "The selected Finance authority changed before Sales goods setup completed.",
        )
        .into());
    }
    require_post_authority(&current, true).map_err(PgTransactionError::Business)?;
    assert_modules(connection, &current.actor.company_id, &["sales", "finance"]).await?;
    if !same_mapping(
        &current_mapping(connection, &company_id).await?,
        &args.input.base,
    ) {
        return Err(conflict(
            "SALES_GOODS_POSTING_SOURCE_CHANGED",
            "The original goods posting mapping changed before completion.",
        )
        .into());
    }
    let final_finance = read_finance_state(connection, &company_id).await?;
    let final_documents = read_document_state(connection, &company_id).await?;
    if finance.image != final_finance.image
        || documents.image != final_documents.image
        || (!replay && finance.defaults.is_some() && finance.service != final_finance.service)
    {
        return Err(conflict(
            "SALES_GOODS_POSTING_SOURCE_CHANGED",
            "The original reviewed Sales settings or document economics changed before completion.",
        )
        .into());
    }
    Ok(result)
}

/// Postgres posting-setup backend for one Holding pool.
pub(crate) struct CommercePostingSetupBackend {
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    sessions: Arc<dyn PostingPrereqSessionPort>,
    purchases: Arc<dyn PostingPrereqPurchasePort>,
}

impl CommercePostingSetupBackend {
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
        request: &PostingSetupHttpRequest<'_>,
    ) -> Result<PostingPrereqSession, BusinessError> {
        self.sessions
            .resolve(request.host, request.holding_slug, request.headers)
            .await
    }
}

fn command_key(request: &PostingSetupHttpRequest<'_>) -> Result<String, BusinessError> {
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

impl PostingSetupHttpBackend for CommercePostingSetupBackend {
    fn get_posting<'a>(
        &'a self,
        request: PostingSetupHttpRequest<'a>,
    ) -> PostingSetupHttpFuture<'a, Value> {
        Box::pin(async move {
            let session = self.resolve(&request).await?;
            if !authority_ready(&session) {
                return Ok(posting_unavailable(
                    &session.actor.company_id.clone(),
                    "authority-required",
                ));
            }
            let purchases = self.purchases.clone();
            let sessions = self.sessions.clone();
            let host = request.host.to_owned();
            let holding_slug = request.holding_slug.to_owned();
            let headers = request.headers.clone();
            PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let purchases = purchases.clone();
                    let sessions = sessions.clone();
                    let host = host.clone();
                    let holding_slug = holding_slug.clone();
                    let headers = headers.clone();
                    let session = session.clone();
                    Box::pin(async move {
                        posting_view_unit(
                            connection,
                            &purchases,
                            &sessions,
                            host,
                            holding_slug,
                            headers,
                            session,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn init_posting<'a>(
        &'a self,
        request: PostingSetupHttpRequest<'a>,
    ) -> PostingSetupHttpFuture<'a, Value> {
        Box::pin(async move {
            // Parse first, before session/purchase work (TS route precedence).
            let raw = request.body.cloned().unwrap_or(Value::Null);
            let input = parse_posting_setup(&raw)?;
            let key = command_key(&request)?;
            let session = self.resolve(&request).await?;
            let purchases = self.purchases.clone();
            let sessions = self.sessions.clone();
            let host = request.host.to_owned();
            let holding_slug = request.holding_slug.to_owned();
            let headers = request.headers.clone();
            let now = self.clock.now().get();
            PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let purchases = purchases.clone();
                    let sessions = sessions.clone();
                    let host = host.clone();
                    let holding_slug = holding_slug.clone();
                    let headers = headers.clone();
                    let session = session.clone();
                    let raw = raw.clone();
                    let input = input.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        init_posting_unit(
                            connection,
                            &InitPosting {
                                purchases: &purchases,
                                sessions: &sessions,
                                host: &host,
                                holding_slug: &holding_slug,
                                headers: &headers,
                                session: &session,
                                raw: &raw,
                                input: &input,
                                key: &key,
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

    fn get_sales_goods<'a>(
        &'a self,
        request: PostingSetupHttpRequest<'a>,
    ) -> PostingSetupHttpFuture<'a, Value> {
        Box::pin(async move {
            let session = self.resolve(&request).await?;
            if !authority_ready(&session) {
                return Ok(sales_goods_unavailable(
                    &session.actor.company_id.clone(),
                    "authority-required",
                ));
            }
            let purchases = self.purchases.clone();
            let sessions = self.sessions.clone();
            let host = request.host.to_owned();
            let holding_slug = request.holding_slug.to_owned();
            let headers = request.headers.clone();
            PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let purchases = purchases.clone();
                    let sessions = sessions.clone();
                    let host = host.clone();
                    let holding_slug = holding_slug.clone();
                    let headers = headers.clone();
                    let session = session.clone();
                    Box::pin(async move {
                        sales_goods_view_unit(
                            connection,
                            &purchases,
                            &sessions,
                            host,
                            holding_slug,
                            headers,
                            session,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn init_sales_goods<'a>(
        &'a self,
        request: PostingSetupHttpRequest<'a>,
    ) -> PostingSetupHttpFuture<'a, Value> {
        Box::pin(async move {
            // Parse first, before session/purchase work (TS route precedence).
            let raw = request.body.cloned().unwrap_or(Value::Null);
            let input = parse_sales_goods_posting_setup(&raw)?;
            let key = command_key(&request)?;
            let session = self.resolve(&request).await?;
            let purchases = self.purchases.clone();
            let sessions = self.sessions.clone();
            let host = request.host.to_owned();
            let holding_slug = request.holding_slug.to_owned();
            let headers = request.headers.clone();
            let now = self.clock.now().get();
            PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let purchases = purchases.clone();
                    let sessions = sessions.clone();
                    let host = host.clone();
                    let holding_slug = holding_slug.clone();
                    let headers = headers.clone();
                    let session = session.clone();
                    let raw = raw.clone();
                    let input = input.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        init_sales_goods_unit(
                            connection,
                            &InitSalesGoods {
                                purchases: &purchases,
                                sessions: &sessions,
                                host: &host,
                                holding_slug: &holding_slug,
                                headers: &headers,
                                session: &session,
                                raw: &raw,
                                input: &input,
                                key: &key,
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

pub(crate) fn commerce_posting_setup_backend(
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
) -> Arc<CommercePostingSetupBackend> {
    Arc::new(CommercePostingSetupBackend::new(
        pool,
        clock,
        // D1: reuse the finance prerequisites session/purchase binds as-is.
        Arc::new(crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(authorizer, policy)),
        Arc::new(crate::posting_prereq_bind::PostingPrereqPurchaseAdapter::new(holding)),
    ))
}

pub struct CommercePostingSetupRouter {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub pool: DatabasePool,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub policy: Arc<AccountPolicy>,
    pub holding: HoldingId,
}

pub fn commerce_posting_setup_composed_router(
    args: CommercePostingSetupRouter,
) -> Result<Router, BusinessError> {
    commerce_posting_setup_http_router(vec![PostingSetupHttpTarget {
        host: args.host,
        holding_slug: args.holding_slug,
        origin: args.origin,
        backend: commerce_posting_setup_backend(
            args.pool,
            args.clock,
            args.authorizer,
            args.policy,
            args.holding,
        ),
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
                iam_json: "{\"personUserIds\":[\"u1\"],\"permissions\":[\"finance.read\",\"finance.write\"]}".into(),
            },
            permissions: vec!["finance.read".into(), "finance.write".into()],
            holding_id: "h1".into(),
            authority: None,
            queued_assignment_version: Some(3),
            identity_version: Some(5),
            role_revision: Some(7),
            hr_appointment_version: None,
            person_user_ids: vec!["u1".into()],
        }
    }

    #[test]
    fn posting_context_key_matches_ts_preimage() {
        // TS: sha256(JSON.stringify(["h1","c1",null,null,"u1","a1","accountant",null,3,5,7,null,image]))
        let image = "[[\"src-c1\"],[\"src-a1\",\"src-a2\"]]";
        assert_eq!(
            posting_context_key(&session(), image),
            "7f7c0c7d99b6fdf69d78dfe85c6415451487ec9c79fa2b1dee6a47b730143c9d"
        );
    }

    fn session_with_authority() -> PostingPrereqSession {
        let mut session = session();
        session.authority =
            Some(serde_json::json!({"sessionId": "s1", "revision": 2, "assignmentVersion": 1}));
        session
    }

    #[test]
    fn authority_renders_in_ts_key_order() {
        // The `serde_json` map sorts keys alphabetically; the hash path
        // must emit TS insertion order `{sessionId,revision,
        // assignmentVersion}` regardless of the stored map order.
        let authority = session_with_authority().authority;
        assert_eq!(
            json_authority(&authority),
            "{\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":1}"
        );
        assert_eq!(json_authority(&None), "null");
        assert_eq!(
            sales_authority_image(&session_with_authority()),
            "[\"h1\",\"c1\",null,null,\"u1\",\"a1\",\"accountant\",{\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":1},{\"personUserIds\":[\"u1\"],\"permissions\":[\"finance.read\",\"finance.write\"]}]"
        );
    }

    #[test]
    fn posting_context_key_with_authority_matches_ts_preimage() {
        // Independently computed from the TS formula over the literal
        // preimage `["h1","c1",null,null,"u1","a1","accountant",
        // {"sessionId":"s1","revision":2,"assignmentVersion":1},3,5,7,null,image]`
        // (never from Rust output); the alphabetical rendering hashes
        // to a different value (`e7188278…`).
        let image = "[[\"src-c1\"],[\"src-a1\",\"src-a2\"]]";
        assert_eq!(
            posting_context_key(&session_with_authority(), image),
            "529d429aa772f3327fc39bf994e7ceb64eaa659cfa57ea7646d7f47e78f3c698"
        );
    }

    #[test]
    fn sales_defaults_sql_is_the_fallback_arm() {
        assert!(EFFECTIVE_SQL.contains("WHERE s.company_id=$1"));
        // Fallback arm (`finance_rd_commerce_sales_defaults`).
        assert!(SALES_DEFAULTS_SQL.contains("d.tax_account_id output_tax_account_id"));
        assert!(SALES_DEFAULTS_SQL.contains("ORDER BY d.created_at DESC,d.id LIMIT 1"));
        assert!(SALES_DEFAULTS_SQL.contains("WHERE d.company_id=$1 AND d.status='approved'"));
    }

    #[test]
    fn sales_authority_image_carries_whole_iam_object() {
        assert_eq!(
            sales_authority_image(&session()),
            "[\"h1\",\"c1\",null,null,\"u1\",\"a1\",\"accountant\",null,{\"personUserIds\":[\"u1\"],\"permissions\":[\"finance.read\",\"finance.write\"]}]"
        );
    }

    #[test]
    fn unavailable_views_are_the_ts_shapes() {
        let posting = posting_unavailable("c1", "authority-required");
        assert_eq!(posting["available"], false);
        assert_eq!(posting["configured"], Value::Null);
        assert_eq!(posting["version"], Value::Null);
        assert_eq!(posting["canConfigure"], false);
        assert_eq!(posting["contextKey"], Value::Null);
        assert_eq!(posting["configuration"], Value::Null);
        assert_eq!(posting["charts"], serde_json::json!([]));
        assert_eq!(posting["unavailableReason"], "authority-required");
        let sales = sales_goods_unavailable("c1", "purchase-required");
        assert_eq!(sales["expectedSalesDefaults"], Value::Null);
        assert_eq!(sales["requiresApprovedDefaults"], false);
        assert_eq!(sales["unavailableReason"], "purchase-required");
    }

    #[test]
    fn authority_ready_requires_read_and_write_at_holding_scope() {
        assert!(authority_ready(&session()));
        let mut narrowed = session();
        narrowed.actor.branch_id = Some("b1".into());
        assert!(!authority_ready(&narrowed));
        let mut write_only = session();
        write_only.permissions = vec!["finance.write".into()];
        assert!(!authority_ready(&write_only));
        // `finance.approve` is not the Slice B write permission.
        let mut approve_only = session();
        approve_only.permissions = vec!["finance.read".into(), "finance.approve".into()];
        assert!(!authority_ready(&approve_only));
        assert!(require_post_authority(&approve_only, false).is_err());
    }

    #[test]
    fn drift_compare_covers_fields_excluded_from_preimages() {
        let base = session();
        assert!(!drift_changed(&base, &base.clone(), false));
        assert!(!drift_changed(&base, &base.clone(), true));

        // Posting: tuple excludes permissions/emergencyUntil.
        let mut no_write = base.clone();
        no_write.permissions = vec!["finance.read".into()];
        assert_eq!(
            posting_authority_tuple(&base),
            posting_authority_tuple(&no_write)
        );
        assert!(drift_changed(&base, &no_write, false));
        let mut no_read = base.clone();
        no_read.permissions = vec!["finance.write".into()];
        assert!(drift_changed(&base, &no_read, false));
        let mut emergency = base.clone();
        emergency.actor.iam_json = "{\"emergencyUntil\":123}".into();
        assert_eq!(
            posting_authority_tuple(&base),
            posting_authority_tuple(&emergency)
        );
        assert!(drift_changed(&base, &emergency, false));
        // Unrelated permission added mid-request passes (TS final authority).
        let mut extra = base.clone();
        extra.permissions.push("calendar.read".into());
        assert!(!drift_changed(&base, &extra, false));

        // Sales-goods: image excludes queued_assignment_version.
        let mut queued = base.clone();
        queued.queued_assignment_version = Some(4);
        assert_eq!(sales_authority_image(&base), sales_authority_image(&queued));
        assert!(drift_changed(&base, &queued, true));
        // Whole-iam image already covers iam permission flips.
        let mut iam_flip = base.clone();
        iam_flip.actor.iam_json =
            "{\"personUserIds\":[\"u1\"],\"permissions\":[\"finance.read\"]}".into();
        assert_ne!(
            sales_authority_image(&base),
            sales_authority_image(&iam_flip)
        );
        assert!(drift_changed(&base, &iam_flip, true));
        // Valid iam: permissions vec alone is not compared (bind keeps in sync).
        let mut vec_only = base.clone();
        vec_only.permissions = vec!["finance.read".into()];
        assert!(!drift_changed(&base, &vec_only, true));
        // Empty/bare iam: image cannot cover permissions, fallback compares vecs.
        for iam in ["", "{}"] {
            let mut bare = base.clone();
            bare.actor.iam_json = iam.into();
            bare.permissions = vec!["finance.read".into()];
            let mut bare_other = base.clone();
            bare_other.actor.iam_json = iam.into();
            assert!(drift_changed(&bare, &bare_other, true), "iam={iam:?}");
        }
    }

    #[test]
    fn account_rules_pin_ts_category_control_table() {
        assert_eq!(ACCOUNT_RULES.len(), 9);
        assert_eq!(
            ACCOUNT_RULES[0],
            ("receivableAccountId", "asset", "receivable")
        );
        assert_eq!(ACCOUNT_RULES[8], ("cashAccountId", "asset", "bank"));
    }
}
