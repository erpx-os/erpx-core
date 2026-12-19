//! Composition backend for the native Manufacturing posting-setup
//! prerequisites read (`GET /production/posting-setup/prerequisites`, OC203
//! C1 step 1c).
//!
//! The HTTP transport and the owner reference projection live in
//! `erpx-manufacturing-server` (`native_r3_posting_prereq_http` /
//! `native_r3_posting_prereq` domain); this backend supplies everything the
//! retained TS owner orchestrated around them
//! (`manufacturing-posting-prerequisites.ts`): the Account session proof and
//! purchased-capability reads through the finance-shaped composition binds
//! (`posting_prereq_bind`, reused as-is exactly like
//! `commerce_posting_setup_backend`), the Finance authority gate
//! (`finance.read` + `finance.write`-else-`finance.approve` at holding scope),
//! the production-module gate, the chart/account/period/rate/money reference
//! image, the posting state (Commerce mapping, Commerce documents,
//! Manufacturing production sources, Inventory counts, Sales-goods finance
//! state), the TS byte-exact `contextKey`/`authorityImage` derivations, and
//! the drift re-resolve. Every read runs on one serializable Holding unit
//! under the finance setup lock; no write happens here (creates stay TS
//! until C4-C7).
//!
//! `read_refs` / `read_finance_state` / `read_document_state` and their SQL
//! are cloned from `commerce_posting_setup.rs` (private there) and extended
//! with the periods/rates/money image rows, the production/stock state reads
//! and the retained financial image the Manufacturing state hashes. Lead may
//! later widen the commerce originals to `pub(crate)` and drop the clones.
//!
//! Recorded parity gap: the TS pre-check also rejects a beta actor
//! (`actor.beta`, `manufacturing-posting-prerequisites.ts:64` and
//! `requireManufacturingPostingFinanceAuthority`); the reused finance session
//! port (`PostingPrereqSession` / `SalesInvoiceCommandActor`) exposes no beta
//! fact, so `authority_ready()` cannot reproduce that clause. All other
//! pre-check clauses (holding scope, no branch/department, `finance.read` +
//! view permission) match TS exactly.
use erpx_commerce_server::public::posting_setup::current_mapping;
use erpx_finance_server::public::document_history::{
    FinanceCapabilityPurpose, FinanceEnforcementMode, FinancePurchasedAccess,
};
use erpx_finance_server::public::finance_setup::lock_finance_setup_sources;
use erpx_finance_server::public::native_r3_posting_prereq::{
    PostingPrereqPurchasePort, PostingPrereqSession, PostingPrereqSessionPort, PurchaseVerdict,
};
#[cfg(feature = "private-field-api")]
use erpx_identity_access_server::public::AccountPolicy;
#[cfg(feature = "private-field-api")]
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_manufacturing_server::public::native_r3_posting_prereq::{
    PrereqHttpBackend, PrereqHttpFuture, PrereqHttpRequest, project_prerequisites,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use erpx_pms_server::public::feature_availability::assert_production_module_enabled_pg;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Column, PgConnection, Row};
use std::collections::BTreeMap;
use std::sync::Arc;

type PgResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// TS purchased capabilities (`manufacturing-posting-prerequisites.ts:29`).
const CAPABILITIES: [&str; 4] = [
    "manufacturing.materials",
    "manufacturing.costs",
    "inventory.stock-core",
    "finance.production-costing",
];

const CHARTS_SQL: &str = "SELECT c.id,c.name,c.base_currency,c.status,c.version,to_jsonb(c)::text source FROM finance_charts c WHERE c.company_id=$1 ORDER BY c.id";
const ACCOUNTS_SQL: &str = "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.currency,a.control_kind,a.status,a.version,to_jsonb(a)::text source FROM finance_accounts a WHERE a.company_id=$1 ORDER BY a.id";
const PERIODS_SQL: &str = "SELECT p.id,p.name,p.start_date,p.end_date,p.state,p.close_version version,to_jsonb(p)::text source FROM finance_periods p WHERE p.company_id=$1 ORDER BY p.id";
const RATES_SQL: &str = "SELECT r.id,r.currency,r.effective_date::text effective_date,r.currency_per_usd::text currency_per_usd,r.confirmed_at,to_jsonb(r)::text source FROM company_fx_rates r WHERE r.company_id=$1 ORDER BY r.id";
const MONEY_SQL: &str = "SELECT 'settings' kind,to_jsonb(s)::text source FROM company_money_settings s WHERE s.company_id=$1 UNION ALL SELECT 'scale:'||s.currency kind,to_jsonb(s)::text source FROM company_currency_scales s WHERE s.company_id=$1 ORDER BY kind";
const APPROVED_DEFAULTS_SQL: &str = "SELECT d.id,d.version,d.status,d.chart_id,d.currency,d.receivable_account_id,d.revenue_account_id,d.tax_account_id,to_jsonb(d)::text source FROM finance_sales_defaults d WHERE d.company_id=$1 ORDER BY d.id";
const SALES_HISTORY_SQL: &str = "WITH scope AS(SELECT $1::text company_id),fulfillments AS MATERIALIZED(SELECT actual.* FROM (SELECT f.id,f.invoice_id,o.company_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE o.kind='sales') actual WHERE actual.company_id=(SELECT company_id FROM scope)),invoices AS MATERIALIZED(SELECT invoice.* FROM finance_invoices invoice WHERE invoice.company_id=(SELECT company_id FROM scope) AND (EXISTS(SELECT 1 FROM fulfillments f WHERE f.invoice_id=invoice.id) OR invoice.source_type='commerce_fulfillment' AND EXISTS(SELECT 1 FROM fulfillments f WHERE f.id=invoice.source_id))),payments AS MATERIALIZED(SELECT p.* FROM finance_payments p WHERE p.company_id=(SELECT company_id FROM scope) AND EXISTS(SELECT 1 FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id WHERE a.payment_id=p.id AND a.company_id=p.company_id)),reversals AS MATERIALIZED(SELECT r.* FROM finance_payment_reversals r JOIN payments p ON p.id=r.payment_id),primary_journals AS MATERIALIZED(SELECT journal_id id FROM invoices WHERE journal_id IS NOT NULL UNION SELECT journal_id FROM payments WHERE journal_id IS NOT NULL UNION SELECT fx_journal_id FROM payments WHERE fx_journal_id IS NOT NULL UNION SELECT reversal_journal_id FROM reversals UNION SELECT fx_reversal_journal_id FROM reversals WHERE fx_reversal_journal_id IS NOT NULL),journals AS MATERIALIZED(SELECT id FROM primary_journals UNION SELECT b.secondary_journal_id FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id=(SELECT company_id FROM scope))\n SELECT 'invoice:'||i.id kind,to_jsonb(i)::text source FROM invoices i\n UNION ALL SELECT 'invoice-line:'||l.id,to_jsonb(l)::text FROM finance_invoice_line_versions l JOIN invoices i ON i.id=l.invoice_id AND i.company_id=l.company_id\n UNION ALL SELECT 'allocation:'||a.id,to_jsonb(a)::text FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id AND i.company_id=a.company_id\n UNION ALL SELECT 'payment:'||p.id,to_jsonb(p)::text FROM payments p\n UNION ALL SELECT 'reversal:'||r.id,to_jsonb(r)::text FROM reversals r\n UNION ALL SELECT 'receipt:'||r.id,to_jsonb(r)::text FROM finance_customer_receipts r JOIN payments p ON p.id=r.payment_id AND p.company_id=r.company_id\n UNION ALL SELECT 'journal:'||j.id,to_jsonb(j)::text FROM finance_journals j JOIN journals actual ON actual.id=j.id WHERE j.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'capture:'||c.id,to_jsonb(c)::text FROM finance_financial_events c JOIN journals actual ON actual.id=c.journal_id WHERE c.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'book:'||b.secondary_journal_id,to_jsonb(b)::text FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'line:'||l.id,to_jsonb(l)::text FROM finance_journal_lines l JOIN journals actual ON actual.id=l.journal_id\n UNION ALL SELECT 'money:'||m.source_type||':'||m.source_id||':'||m.amount_kind,to_jsonb(m)::text FROM money_transaction_snapshots m WHERE m.company_id=(SELECT company_id FROM scope) AND (m.source_id IN(SELECT id FROM invoices) OR m.source_id IN(SELECT id FROM payments) OR m.source_id IN(SELECT id FROM journals))\n UNION ALL SELECT 'integrity',jsonb_build_object(\n 'fulfillmentInvoice',EXISTS(SELECT 1 FROM fulfillments f WHERE f.invoice_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_invoices i WHERE i.id=f.invoice_id AND i.company_id=f.company_id AND i.kind='receivable')),\n 'invoiceLink',EXISTS(SELECT 1 FROM invoices i JOIN fulfillments f ON i.source_type='commerce_fulfillment' AND i.source_id=f.id WHERE f.invoice_id IS DISTINCT FROM i.id),\n 'invoiceJournal',EXISTS(SELECT 1 FROM invoices i WHERE i.journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=i.journal_id AND j.company_id=i.company_id)),\n 'invoiceLine',EXISTS(SELECT 1 FROM finance_invoice_line_versions l JOIN invoices i ON i.id=l.invoice_id WHERE l.company_id<>i.company_id),\n 'allocation',EXISTS(SELECT 1 FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id LEFT JOIN finance_payments p ON p.id=a.payment_id WHERE a.company_id<>i.company_id OR p.company_id IS DISTINCT FROM i.company_id),\n 'paymentJournal',EXISTS(SELECT 1 FROM payments p WHERE p.journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.journal_id AND j.company_id=p.company_id) OR p.fx_journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.fx_journal_id AND j.company_id=p.company_id)),\n 'reversalJournal',EXISTS(SELECT 1 FROM reversals r JOIN payments p ON p.id=r.payment_id WHERE NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.reversal_journal_id AND j.company_id=p.company_id) OR r.fx_reversal_journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.fx_reversal_journal_id AND j.company_id=p.company_id)),\n 'book',EXISTS(SELECT 1 FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id<>(SELECT company_id FROM scope) OR NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=b.secondary_journal_id AND j.company_id=b.company_id)),\n 'capture',EXISTS(SELECT 1 FROM finance_financial_events c JOIN journals actual ON actual.id=c.journal_id WHERE c.company_id<>(SELECT company_id FROM scope)))::text\n ORDER BY kind,source";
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
const EFFECTIVE_SQL: &str = "SELECT s.*,c.base_currency,d.id approved_sales_defaults_id,COALESCE(d.receivable_account_id,s.receivable_account_id) receivable_account_id,COALESCE(d.revenue_account_id,s.revenue_account_id) revenue_account_id,CASE WHEN d.id IS NOT NULL THEN d.tax_account_id ELSE s.output_tax_account_id END output_tax_account_id FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) s JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id AND c.status='active' LEFT JOIN finance_sales_defaults d ON d.company_id=s.company_id AND d.chart_id=s.chart_id AND d.currency=s.currency AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) WHERE s.company_id=$1";
/// TS `finance_rd_commerce_sales_defaults` fallback arm
/// (`commerce-joined-facts.ts:11`): latest valid approved defaults when the
/// settings-image join misses. `?` -> `$1`, Slice A precedent.
const SALES_DEFAULTS_SQL: &str = "SELECT d.company_id,d.chart_id,d.currency,c.base_currency,d.id approved_sales_defaults_id,d.receivable_account_id,d.revenue_account_id,d.tax_account_id output_tax_account_id,NULL::text inventory_account_id,NULL::text cogs_account_id,NULL::text clearing_account_id,NULL::text payable_account_id,NULL::text input_tax_account_id,NULL::text cash_account_id FROM finance_sales_defaults d JOIN finance_charts c ON c.id=d.chart_id AND c.company_id=d.company_id AND c.status='active' WHERE d.company_id=$1 AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) ORDER BY d.created_at DESC,d.id LIMIT 1";
const PRODUCTION_STATE_SQL: &str = "WITH scope AS(SELECT $1::text company_id),orders AS MATERIALIZED(SELECT o.* FROM manufacturing_orders o,scope WHERE o.company_id=scope.company_id),postings AS MATERIALIZED(SELECT p.* FROM manufacturing_order_postings p,scope WHERE p.company_id=scope.company_id),movements AS MATERIALIZED(SELECT m.* FROM manufacturing_cost_movements m,scope WHERE m.company_id=scope.company_id)\n SELECT EXISTS(SELECT 1 FROM postings) OR EXISTS(SELECT 1 FROM movements) OR EXISTS(SELECT 1 FROM orders WHERE material_cost_minor<>0 OR labor_cost_minor<>0 OR overhead_cost_minor<>0 OR reported_output_milli<>0 OR reported_scrap_milli<>0) economics,\n jsonb_build_array((SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM postings p),(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM movements m))::text economic_image,\n jsonb_build_array((SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM postings p),(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM movements m),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM manufacturing_accounting_profiles p,scope WHERE p.company_id=scope.company_id))::text image";
const STOCK_STATE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM inventory_counts WHERE company_id=$1 AND status='posted') economics,COALESCE((SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM inventory_counts c WHERE c.company_id=$2),'[]'::jsonb)::text image";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANUFACTURING_POSTING_PREREQUISITES_UNAVAILABLE",
        "The Manufacturing posting prerequisites are unavailable.",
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

fn field(name: &str, rendered: String) -> String {
    format!("\"{name}\":{rendered}")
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
    version: i64,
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
    version: i64,
    source: String,
}

#[derive(Clone, Debug)]
struct PeriodRow {
    id: String,
    name: String,
    start_date: String,
    end_date: String,
    state: String,
    version: i64,
    source: String,
}

#[derive(Clone, Debug)]
struct RateRow {
    id: String,
    currency: String,
    effective_date: String,
    currency_per_usd: String,
    confirmed_at: i64,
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
    source: String,
}

fn chart_row_json(row: &ChartRow) -> String {
    format!(
        "{{{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("name", json_str(&row.name)),
        field("base_currency", json_str(&row.base_currency)),
        field("status", json_str(&row.status)),
        field("version", row.version.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn account_row_json(row: &AccountRow) -> String {
    format!(
        "{{{},{},{},{},{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("chart_id", json_str(&row.chart_id)),
        field("code", json_str(&row.code)),
        field("name", json_str(&row.name)),
        field("category", json_str(&row.category)),
        field("currency", json_opt_str(&row.currency)),
        field("control_kind", json_str(&row.control_kind)),
        field("status", json_str(&row.status)),
        field("version", row.version.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn period_row_json(row: &PeriodRow) -> String {
    format!(
        "{{{},{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("name", json_str(&row.name)),
        field("start_date", json_str(&row.start_date)),
        field("end_date", json_str(&row.end_date)),
        field("state", json_str(&row.state)),
        field("version", row.version.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn rate_row_json(row: &RateRow) -> String {
    format!(
        "{{{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("currency", json_str(&row.currency)),
        field("effective_date", json_str(&row.effective_date)),
        field("currency_per_usd", json_str(&row.currency_per_usd)),
        field("confirmed_at", row.confirmed_at.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn kind_source_json(row: &KindSourceRow) -> String {
    format!(
        "{{\"kind\":{},\"source\":{}}}",
        json_str(&row.kind),
        json_str(&row.source)
    )
}

fn array_json(parts: &[String]) -> String {
    format!("[{}]", parts.join(","))
}

/// Image rows for one Company, in TS native-read key order. The `source`
/// field is the PG `to_jsonb(row)::text` rendering, carried verbatim.
#[derive(Clone, Debug, Default)]
struct Refs {
    charts: Vec<ChartRow>,
    accounts: Vec<AccountRow>,
    periods: Vec<PeriodRow>,
    rates: Vec<RateRow>,
    money: Vec<KindSourceRow>,
}

impl Refs {
    /// TS `image(rows)`: `[chart,account,period,rate,money]`
    /// (`manufacturing-posting-prerequisites.ts:44`).
    fn image(&self) -> String {
        array_json(&[
            array_json(&self.charts.iter().map(chart_row_json).collect::<Vec<_>>()),
            array_json(
                &self
                    .accounts
                    .iter()
                    .map(account_row_json)
                    .collect::<Vec<_>>(),
            ),
            array_json(&self.periods.iter().map(period_row_json).collect::<Vec<_>>()),
            array_json(&self.rates.iter().map(rate_row_json).collect::<Vec<_>>()),
            array_json(&self.money.iter().map(kind_source_json).collect::<Vec<_>>()),
        ])
    }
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
            version: integer(&row, "version")?,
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
            version: integer(&row, "version")?,
            source: text(&row, "source")?,
        });
    }
    for row in sqlx::query(PERIODS_SQL)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?
    {
        refs.periods.push(PeriodRow {
            id: text(&row, "id")?,
            name: text(&row, "name")?,
            start_date: text(&row, "start_date")?,
            end_date: text(&row, "end_date")?,
            state: text(&row, "state")?,
            version: integer(&row, "version")?,
            source: text(&row, "source")?,
        });
    }
    for row in sqlx::query(RATES_SQL)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?
    {
        refs.rates.push(RateRow {
            id: text(&row, "id")?,
            currency: text(&row, "currency")?,
            effective_date: text(&row, "effective_date")?,
            currency_per_usd: text(&row, "currency_per_usd")?,
            confirmed_at: integer(&row, "confirmed_at")?,
            source: text(&row, "source")?,
        });
    }
    for row in sqlx::query(MONEY_SQL)
        .bind(company_id)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?
    {
        refs.money.push(KindSourceRow {
            kind: text(&row, "kind")?,
            source: text(&row, "source")?,
        });
    }
    Ok(refs)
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

/// TS `salesGoodsPostingFinanceState` pieces the Manufacturing state hashes
/// (`sales-goods-posting-setup.ts:23-32`): approved defaults edition, effective
/// service, history-invalid verdict and the retained financial image. The
/// chart/account references are read once by [`read_refs`] (same SQL as TS
/// `commercePostingFinanceReferences`) and shared.
#[derive(Clone, Debug)]
struct FinanceState {
    expected_sales_defaults: Option<(String, i64)>,
    service: String,
    history_invalid: bool,
    retained_image: String,
}

async fn read_finance_state(
    connection: &mut PgConnection,
    company_id: &str,
) -> PgResult<FinanceState> {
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
    let service = service_json(&effective);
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
    let retained_image = format!(
        "[{},{}]",
        array_json(
            &edition_sources
                .iter()
                .map(|s| json_str(s))
                .collect::<Vec<_>>()
        ),
        array_json(&history.iter().map(kind_source_json).collect::<Vec<_>>())
    );
    Ok(FinanceState {
        expected_sales_defaults,
        service,
        history_invalid,
        retained_image,
    })
}

#[derive(Clone, Debug)]
struct DocumentState {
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
                "MANUFACTURING_POSTING_SOURCE_UNAVAILABLE",
                "The original production posting source is unavailable.",
            ))
        })?;
    Ok(DocumentState {
        goods: row
            .try_get::<bool, _>("goods")
            .map_err(|_| PgTransactionError::Business(unavailable()))?,
        image: text(&row, "image")?,
    })
}

#[derive(Clone, Debug)]
struct ProductionState {
    economics: bool,
    economic_image: String,
    image: String,
}

async fn read_production_state(
    connection: &mut PgConnection,
    company_id: &str,
) -> PgResult<ProductionState> {
    let row = sqlx::query(PRODUCTION_STATE_SQL)
        .bind(company_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    Ok(ProductionState {
        economics: row
            .try_get::<bool, _>("economics")
            .map_err(|_| PgTransactionError::Business(unavailable()))?,
        economic_image: text(&row, "economic_image")?,
        image: text(&row, "image")?,
    })
}

#[derive(Clone, Debug)]
struct StockState {
    economics: bool,
    image: String,
}

async fn read_stock_state(connection: &mut PgConnection, company_id: &str) -> PgResult<StockState> {
    let row = sqlx::query(STOCK_STATE_SQL)
        .bind(company_id)
        .bind(company_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    Ok(StockState {
        economics: row
            .try_get::<bool, _>("economics")
            .map_err(|_| PgTransactionError::Business(unavailable()))?,
        image: text(&row, "image")?,
    })
}

/// TS Commerce mapping (`commerce_rd_posting_mapping_state`) rendered in SQL
/// column order, or `null` when unconfigured.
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

fn expected_sales_defaults_json(expected: &Option<(String, i64)>) -> String {
    match expected {
        Some((id, version)) => format!("{{\"id\":{},\"version\":{}}}", json_str(id), version),
        None => "null".to_owned(),
    }
}

/// TS `postingState` (`manufacturing-posting-prerequisites.ts:55-57`) with
/// every image carried as the exact string TS hashes.
#[derive(Clone, Debug)]
struct PostingState {
    configured: bool,
    history: bool,
    chart_id: Option<String>,
    inventory_account_id: Option<String>,
    production_economic_image: String,
    mapping_image: String,
    financial_image: String,
    document_image: String,
    stock_image: String,
    production_image: String,
    unsupported_existing_mapping: bool,
    image: String,
}

fn assemble_state(
    configuration: &Option<Value>,
    documents: &DocumentState,
    production: &ProductionState,
    stock: &StockState,
    finance: &FinanceState,
    refs: &Refs,
) -> PostingState {
    let configured = configuration.is_some();
    let history =
        documents.goods || production.economics || stock.economics || finance.history_invalid;
    let chart_id = configuration
        .as_ref()
        .and_then(|c| c.get("chartId"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let inventory_account_id = configuration
        .as_ref()
        .and_then(|c| c.get("inventoryAccountId"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let unsupported_existing_mapping = configured
        && refs
            .charts
            .iter()
            .find(|row| Some(row.id.as_str()) == chart_id.as_deref())
            .map(|row| row.base_currency.as_str())
            != Some("THB");
    let image = format!(
        "[{},{},{},{},{},{},{},{}]",
        configuration_json(configuration),
        json_str(&documents.image),
        json_str(&production.image),
        json_str(&stock.image),
        expected_sales_defaults_json(&finance.expected_sales_defaults),
        finance.service,
        finance.history_invalid,
        json_str(&finance.retained_image),
    );
    PostingState {
        configured,
        history,
        chart_id,
        inventory_account_id,
        production_economic_image: production.economic_image.clone(),
        mapping_image: configuration_json(configuration),
        financial_image: finance.retained_image.clone(),
        document_image: documents.image.clone(),
        stock_image: stock.image.clone(),
        production_image: production.image.clone(),
        unsupported_existing_mapping,
        image,
    }
}

/// TS state object serialized in literal key order (`:57`); never via
/// `serde_json::Map`, whose ordering is not the TS insertion order.
fn state_json(state: &PostingState) -> String {
    format!(
        "{{\"configured\":{},\"history\":{},\"chartId\":{},\"inventoryAccountId\":{},\"productionEconomicImage\":{},\"mappingImage\":{},\"financialImage\":{},\"documentImage\":{},\"stockImage\":{},\"productionImage\":{},\"unsupportedExistingMapping\":{},\"image\":{}}}",
        state.configured,
        state.history,
        json_opt_str(&state.chart_id),
        json_opt_str(&state.inventory_account_id),
        json_str(&state.production_economic_image),
        json_str(&state.mapping_image),
        json_str(&state.financial_image),
        json_str(&state.document_image),
        json_str(&state.stock_image),
        json_str(&state.production_image),
        state.unsupported_existing_mapping,
        json_str(&state.image),
    )
}

/// TS `authorityImage` (drift comparison only, `:46`).
fn authority_image(session: &PostingPrereqSession) -> String {
    let actor = &session.actor;
    format!(
        "[{},{},{},{},{},{},{},{},{},{},{}]",
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        json_str(&actor.company_id),
        json_opt_str(&actor.branch_id),
        json_opt_str(&actor.department_id),
        json_authority(&session.authority),
        json_opt_i64(session.queued_assignment_version),
        json_opt_i64(session.identity_version),
        json_opt_i64(session.role_revision),
        json_opt_i64(session.hr_appointment_version),
    )
}

/// Full drift compare between the outer session and the re-resolved
/// `current` session: the TS prerequisites `authorityImage` tuple above
/// plus the wider Manufacturing image (`posting-profiles.ts:19` in
/// `modules/manufacturing`: `holdingId` and the whole `iam` object,
/// carried here as `actor.iam_json`) and the scope/permissions
/// `requireManufacturingPostingFinanceAuthority` re-checks on every
/// re-resolve. `authority_image` alone excludes `holdingId`, the iam
/// permission/person facts and scope, so a revocation between the two
/// resolves was invisible to drift.
fn authority_drifted(session: &PostingPrereqSession, current: &PostingPrereqSession) -> bool {
    authority_image(session) != authority_image(current)
        || session.holding_id != current.holding_id
        || session.actor.iam_json != current.actor.iam_json
        || session.permissions != current.permissions
        || session.actor.scope_kind != current.actor.scope_kind
        || session.actor.scope_node_id != current.actor.scope_node_id
}

/// TS `contextKey` (`:45`): sha256 of
/// `[holdingId,companyId,userId,assignmentId,role,authority,queued,identity,
/// roleRevision,hr,image(rows),state]`.
fn context_key(session: &PostingPrereqSession, refs_image: &str, state: &PostingState) -> String {
    let actor = &session.actor;
    sha256_hex(&format!(
        "[{},{},{},{},{},{},{},{},{},{},{},{}]",
        json_str(&session.holding_id),
        json_str(&actor.company_id),
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        json_authority(&session.authority),
        json_opt_i64(session.queued_assignment_version),
        json_opt_i64(session.identity_version),
        json_opt_i64(session.role_revision),
        json_opt_i64(session.hr_appointment_version),
        json_str(refs_image),
        state_json(state),
    ))
}

/// TS unavailable view (`:61`): every flag false, `configured`/`contextKey`
/// null, `functionalCurrency:"THB"`, empty reference lists.
fn unavailable_view(company_id: &str, reason: &'static str) -> Value {
    serde_json::json!({
        "companyId": company_id,
        "available": false,
        "configured": null,
        "contextKey": null,
        "canCreateChart": false,
        "canCreateAccount": false,
        "canCreatePeriod": false,
        "canConfirmRate": false,
        "functionalCurrency": "THB",
        "unsupportedExistingMapping": false,
        "charts": [],
        "accounts": [],
        "periods": [],
        "rates": [],
        "unavailableReason": reason,
    })
}

/// TS chart projection (`:72`): active THB charts only.
fn chart_views(refs: &Refs) -> Value {
    Value::Array(
        refs.charts
            .iter()
            .filter(|row| row.status == "active" && row.base_currency == "THB")
            .map(|row| serde_json::json!({"id": row.id, "name": row.name, "baseCurrency": row.base_currency}))
            .collect(),
    )
}

/// TS account projection (`:72`): active accounts whose chart is THB (chart
/// status is not re-checked, exactly as TS). A NULL currency falls back to
/// the chart base currency (finance `account_refs` precedent).
fn account_views(refs: &Refs) -> Value {
    let base_currency: BTreeMap<String, String> = refs
        .charts
        .iter()
        .map(|c| (c.id.clone(), c.base_currency.clone()))
        .collect();
    Value::Array(
        refs.accounts
            .iter()
            .filter(|row| {
                row.status == "active"
                    && refs
                        .charts
                        .iter()
                        .any(|chart| chart.id == row.chart_id && chart.base_currency == "THB")
            })
            .map(|row| {
                let currency = row
                    .currency
                    .clone()
                    .or_else(|| base_currency.get(&row.chart_id).cloned())
                    .unwrap_or_default();
                serde_json::json!({"id": row.id, "chartId": row.chart_id, "code": row.code, "name": row.name, "category": row.category, "currency": currency, "controlKind": row.control_kind})
            })
            .collect(),
    )
}

/// Raw period rows for the owner domain projection (date trim + version).
fn periods_value(refs: &Refs) -> Value {
    serde_json::json!({"periods": refs.periods.iter().map(|row| serde_json::json!({
        "id": row.id, "name": row.name, "startDate": row.start_date, "endDate": row.end_date, "state": row.state, "version": row.version,
    })).collect::<Vec<_>>()})
}

/// Raw rate rows for the owner domain projection (date slice + rate trim).
fn rates_value(refs: &Refs) -> Value {
    serde_json::json!({"rates": refs.rates.iter().map(|row| serde_json::json!({
        "id": row.id, "currency": row.currency, "effectiveDate": row.effective_date, "currencyPerUsd": row.currency_per_usd, "confirmedAt": row.confirmed_at,
    })).collect::<Vec<_>>()})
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

async fn view_unit(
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
    assert_modules(
        connection,
        &company_id,
        &["manufacturing", "inventory", "finance"],
    )
    .await?;
    let accesses = purchases
        .read_purchased_accesses(
            connection,
            FinanceEnforcementMode::Enforced,
            &company_id,
            &CAPABILITIES,
        )
        .await?;
    if !every_allowed(&accesses, &CAPABILITIES, FinanceCapabilityPurpose::History)? {
        return Ok(unavailable_view(&company_id, "purchase-required"));
    }
    let configuration = current_mapping(connection, &company_id).await?;
    let refs = read_refs(connection, &company_id).await?;
    let finance = read_finance_state(connection, &company_id).await?;
    let documents = read_document_state(connection, &company_id).await?;
    let production = read_production_state(connection, &company_id).await?;
    let stock = read_stock_state(connection, &company_id).await?;
    let state = assemble_state(
        &configuration,
        &documents,
        &production,
        &stock,
        &finance,
        &refs,
    );
    let current = resolve_drift(sessions, &host, &holding_slug, &headers).await?;
    if authority_drifted(&session, &current) {
        return Err(conflict(
            "MANUFACTURING_POSTING_CONTEXT_CHANGED",
            "The selected Finance authority changed during prerequisite discovery.",
        )
        .into());
    }
    purchase_verdict(&accesses, &CAPABILITIES, FinanceCapabilityPurpose::History)?
        .require()
        .map_err(PgTransactionError::Business)?;
    let active = every_allowed(&accesses, &CAPABILITIES, FinanceCapabilityPurpose::NewWork)?;
    // TS derives `can*`/`contextKey` from the re-resolved `current`
    // (`manufacturing-posting-prerequisites.ts:68,71`), never the outer actor.
    let can_write = current.has_permission("finance.write");
    let can_approve = current.has_permission("finance.approve");
    let initial = !state.configured && !state.history;
    let base = serde_json::json!({
        "configuration": configuration,
        "charts": chart_views(&refs),
        "accounts": account_views(&refs),
    });
    let projected = project_prerequisites(&base, &periods_value(&refs), &rates_value(&refs))
        .map_err(PgTransactionError::Business)?;
    let unavailable_reason: Value = if !state.configured && state.history {
        serde_json::json!("history-requires-review")
    } else {
        Value::Null
    };
    Ok(serde_json::json!({
        "companyId": company_id,
        "available": true,
        "configured": state.configured,
        "contextKey": context_key(&current, &refs.image(), &state),
        "canCreateChart": active && can_write && initial,
        "canCreateAccount": active && can_write && !state.unsupported_existing_mapping,
        "canCreatePeriod": active && can_write,
        "canConfirmRate": active && can_approve,
        "functionalCurrency": "THB",
        "unsupportedExistingMapping": state.unsupported_existing_mapping,
        "unavailableReason": unavailable_reason,
        "charts": projected["charts"],
        "accounts": projected["accounts"],
        "periods": projected["periods"],
        "rates": projected["rates"],
    }))
}

/// Postgres Manufacturing posting-prerequisites backend for one Holding pool
/// (OC203 C1 step 1c; lead mounts it in step 1d).
pub(crate) struct ManufacturingPostingPrereqBackend {
    pool: DatabasePool,
    // Retained for the command slices (C4-C7); the read opens no clock fact.
    #[allow(dead_code)]
    clock: Arc<dyn Clock + Send + Sync>,
    sessions: Arc<dyn PostingPrereqSessionPort>,
    purchases: Arc<dyn PostingPrereqPurchasePort>,
}

impl ManufacturingPostingPrereqBackend {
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
        request: &PrereqHttpRequest<'_>,
    ) -> Result<PostingPrereqSession, BusinessError> {
        self.sessions
            .resolve(request.host, request.holding_slug, request.headers)
            .await
    }
}

impl PrereqHttpBackend for ManufacturingPostingPrereqBackend {
    fn prerequisites<'a>(&'a self, request: PrereqHttpRequest<'a>) -> PrereqHttpFuture<'a, Value> {
        Box::pin(async move {
            let session = self.resolve(&request).await?;
            // TS pre-check (`manufacturing-posting-prerequisites.ts:64`):
            // holding scope, no branch/department, `finance.read` + view
            // permission (`finance.write` else `finance.approve`). The reused
            // session exposes no beta fact; see the module parity note.
            if !session.authority_ready() {
                return Ok(unavailable_view(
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
                        view_unit(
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
}

#[cfg(feature = "private-field-api")]
pub(crate) fn manufacturing_posting_prereq_backend(
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: erpx_platform_shared_server::public::HoldingId,
) -> Arc<ManufacturingPostingPrereqBackend> {
    Arc::new(ManufacturingPostingPrereqBackend::new(
        pool,
        clock,
        // Reuse the finance prerequisites session/purchase binds as-is
        // (precedent: `commerce_posting_setup_backend`).
        Arc::new(crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(authorizer, policy)),
        Arc::new(crate::posting_prereq_bind::PostingPrereqPurchaseAdapter::new(holding)),
    ))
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

    fn fixture_refs() -> Refs {
        Refs {
            charts: vec![ChartRow {
                id: "chart-1".into(),
                name: "Main".into(),
                base_currency: "THB".into(),
                status: "active".into(),
                version: 1,
                source: "src-c1".into(),
            }],
            ..Refs::default()
        }
    }

    fn fixture_state() -> PostingState {
        PostingState {
            configured: false,
            history: false,
            chart_id: None,
            inventory_account_id: None,
            production_economic_image: "prod-econ".into(),
            mapping_image: "null".into(),
            financial_image: "fin".into(),
            document_image: "doc".into(),
            stock_image: "stock".into(),
            production_image: "prod".into(),
            unsupported_existing_mapping: false,
            image: "[null,\"doc\",\"prod\",\"stock\",null,null,false,\"fin\"]".into(),
        }
    }

    #[test]
    fn refs_image_matches_ts_key_order() {
        assert_eq!(
            fixture_refs().image(),
            "[[{\"id\":\"chart-1\",\"name\":\"Main\",\"base_currency\":\"THB\",\"status\":\"active\",\"version\":1,\"source\":\"src-c1\"}],[],[],[],[]]"
        );
    }

    #[test]
    fn state_json_matches_ts_key_order() {
        assert_eq!(
            state_json(&fixture_state()),
            "{\"configured\":false,\"history\":false,\"chartId\":null,\"inventoryAccountId\":null,\"productionEconomicImage\":\"prod-econ\",\"mappingImage\":\"null\",\"financialImage\":\"fin\",\"documentImage\":\"doc\",\"stockImage\":\"stock\",\"productionImage\":\"prod\",\"unsupportedExistingMapping\":false,\"image\":\"[null,\\\"doc\\\",\\\"prod\\\",\\\"stock\\\",null,null,false,\\\"fin\\\"]\"}"
        );
    }

    #[test]
    fn authority_image_matches_ts_tuple() {
        assert_eq!(
            authority_image(&session()),
            "[\"u1\",\"a1\",\"accountant\",\"c1\",null,null,null,3,5,7,null]"
        );
    }

    #[test]
    fn drift_compare_covers_full_ts_authority_image() {
        // G5: drift must see every field TS compares between its two
        // `authority()` resolves — the finance `:46` tuple, the
        // Manufacturing profiles image (`posting-profiles.ts:19`:
        // holdingId + whole iam) and the re-checked scope/permissions.
        let session = session();
        assert!(!authority_drifted(&session, &session.clone()));

        let mut holding = session.clone();
        holding.holding_id = "h2".into();
        assert_eq!(authority_image(&session), authority_image(&holding));
        assert!(authority_drifted(&session, &holding));

        let mut revoked = session.clone();
        revoked.permissions = vec!["finance.read".into()];
        assert!(authority_drifted(&session, &revoked));
        assert!(!revoked.has_permission("finance.write"));

        let mut iam = session.clone();
        iam.actor.iam_json = "{\"emergencyUntil\":1}".into();
        assert!(authority_drifted(&session, &iam));

        let mut scoped = session.clone();
        scoped.actor.scope_kind = "branch".into();
        assert!(authority_drifted(&session, &scoped));

        let mut reassigned = session.clone();
        reassigned.actor.company_id = "c2".into();
        assert!(authority_drifted(&session, &reassigned));
    }

    #[test]
    fn context_key_matches_ts_golden_vector() {
        // Golden vector computed from the TS formula (`:44-46,:57`) with an
        // independent SHA-256 over the literal preimage, never from Rust
        // output. Preimage:
        // ["h1","c1","u1","a1","accountant",null,3,5,7,null,image(rows),state]
        assert_eq!(
            context_key(&session(), &fixture_refs().image(), &fixture_state()),
            "b220224f3b4de7a46202788189eface5d7c46277cf6533b6df6d7315f1d5a041"
        );
    }

    /// OC268 V1 empty-company state inputs (TS `postingState` pieces).
    fn empty_company_state() -> PostingState {
        assemble_state(
            &None,
            &DocumentState {
                goods: false,
                image: "[null,null,null,null,null,null,null,null,null]".into(),
            },
            &ProductionState {
                economics: false,
                economic_image: "[null,null,null]".into(),
                image: "[null,null,null,null]".into(),
            },
            &StockState {
                economics: false,
                image: "[]".into(),
            },
            &FinanceState {
                expected_sales_defaults: None,
                service: "null".into(),
                history_invalid: false,
                retained_image: "[[],[]]".into(),
            },
            &Refs::default(),
        )
    }

    /// OC268 session S1 with the TS authority object and HR version 11
    /// (queued/identity/roleRevision 3/5/7 come from [`session`]).
    fn v1_session() -> PostingPrereqSession {
        let mut session = session();
        session.authority = Some(
            serde_json::json!({"sessionId": "s1", "revision": 2, "assignmentVersion": 1}),
        );
        session.hr_appointment_version = Some(11);
        session
    }

    #[test]
    fn authority_renders_in_ts_key_order() {
        // G1b: the `serde_json` map sorts keys alphabetically; the hash
        // path must emit TS insertion order `{sessionId,revision,
        // assignmentVersion}` regardless of the stored map order.
        let authority = v1_session().authority;
        assert_eq!(
            json_authority(&authority),
            "{\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":1}"
        );
        assert_eq!(
            authority_image(&v1_session()),
            "[\"u1\",\"a1\",\"accountant\",\"c1\",null,null,{\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":1},3,5,7,11]"
        );
    }

    #[test]
    fn context_key_matches_ts_v1_empty_company() {
        // OC268 V1, computed from the TS formula with an independent
        // SHA-256 over the literal preimage (never from Rust output).
        let state = empty_company_state();
        assert_eq!(
            state_json(&state),
            r#"{"configured":false,"history":false,"chartId":null,"inventoryAccountId":null,"productionEconomicImage":"[null,null,null]","mappingImage":"null","financialImage":"[[],[]]","documentImage":"[null,null,null,null,null,null,null,null,null]","stockImage":"[]","productionImage":"[null,null,null,null]","unsupportedExistingMapping":false,"image":"[null,\"[null,null,null,null,null,null,null,null,null]\",\"[null,null,null,null]\",\"[]\",null,null,false,\"[[],[]]\"]"}"#
        );
        assert_eq!(
            context_key(&v1_session(), &Refs::default().image(), &state),
            "85450efd17edcf32f9d1a5e5c59710cde057442e0b3d84f4ca828361cdb636ca"
        );
    }

    #[test]
    fn context_key_matches_ts_v1b_null_authority() {
        // OC268 V1b: same tuple as V1 with the authority nulled.
        let mut session = v1_session();
        session.authority = None;
        assert_eq!(
            context_key(&session, &Refs::default().image(), &empty_company_state()),
            "67ccf9b824567dece20b4f6bb2b55157c7b134053b938c0c02b99a0859a1e2f2"
        );
    }

    #[test]
    fn context_key_renders_null_tuple_when_authority_absent() {
        // OC268 V3: the pre-G1 bind shape (authority and every IAM version
        // null) must still render as the TS null tuple, byte for byte.
        let mut session = session();
        session.queued_assignment_version = None;
        session.identity_version = None;
        session.role_revision = None;
        assert_eq!(
            context_key(&session, &Refs::default().image(), &empty_company_state()),
            "d3ded11844ca465244b52cbf9df76131929c69d2ab5aba85b9b61ba516044148"
        );
    }

    #[test]
    fn unavailable_view_is_the_ts_shape() {
        let view = unavailable_view("c1", "authority-required");
        assert_eq!(view["companyId"], "c1");
        assert_eq!(view["available"], false);
        assert_eq!(view["configured"], Value::Null);
        assert_eq!(view["contextKey"], Value::Null);
        assert_eq!(view["canCreateChart"], false);
        assert_eq!(view["canCreateAccount"], false);
        assert_eq!(view["canCreatePeriod"], false);
        assert_eq!(view["canConfirmRate"], false);
        assert_eq!(view["functionalCurrency"], "THB");
        assert_eq!(view["unsupportedExistingMapping"], false);
        assert_eq!(view["charts"], serde_json::json!([]));
        assert_eq!(view["accounts"], serde_json::json!([]));
        assert_eq!(view["periods"], serde_json::json!([]));
        assert_eq!(view["rates"], serde_json::json!([]));
        assert_eq!(view["unavailableReason"], "authority-required");
    }

    #[test]
    fn precheck_accepts_approve_only_and_rejects_read_only() {
        // TS view permission: `finance.write` when held, else `finance.approve`
        // (`manufacturing-posting-prerequisites.ts:63-64` via the finance
        // session `authority_ready` shape).
        let mut approve_only = session();
        approve_only.permissions = vec!["finance.read".into(), "finance.approve".into()];
        assert!(approve_only.authority_ready());
        let mut read_only = session();
        read_only.permissions = vec!["finance.read".into()];
        assert!(!read_only.authority_ready());
        let mut narrowed = session();
        narrowed.actor.branch_id = Some("b1".into());
        assert!(!narrowed.authority_ready());
        assert_eq!(read_only.view_permission(), "finance.approve");
    }

    #[test]
    fn chart_and_account_views_filter_thb_active() {
        let refs = Refs {
            charts: vec![
                ChartRow {
                    id: "thb".into(),
                    name: "THB".into(),
                    base_currency: "THB".into(),
                    status: "active".into(),
                    version: 1,
                    source: "s1".into(),
                },
                ChartRow {
                    id: "usd".into(),
                    name: "USD".into(),
                    base_currency: "USD".into(),
                    status: "active".into(),
                    version: 1,
                    source: "s2".into(),
                },
                ChartRow {
                    id: "old".into(),
                    name: "Old".into(),
                    base_currency: "THB".into(),
                    status: "archived".into(),
                    version: 1,
                    source: "s3".into(),
                },
            ],
            accounts: vec![
                AccountRow {
                    id: "a-thb".into(),
                    chart_id: "thb".into(),
                    code: "1000".into(),
                    name: "Cash".into(),
                    category: "asset".into(),
                    currency: None,
                    control_kind: "none".into(),
                    status: "active".into(),
                    version: 1,
                    source: "sa".into(),
                },
                AccountRow {
                    id: "a-usd".into(),
                    chart_id: "usd".into(),
                    code: "1000".into(),
                    name: "Cash USD".into(),
                    category: "asset".into(),
                    currency: Some("USD".into()),
                    control_kind: "none".into(),
                    status: "active".into(),
                    version: 1,
                    source: "sb".into(),
                },
                AccountRow {
                    id: "a-old".into(),
                    chart_id: "old".into(),
                    code: "1000".into(),
                    name: "Old THB".into(),
                    category: "asset".into(),
                    currency: Some("THB".into()),
                    control_kind: "none".into(),
                    status: "active".into(),
                    version: 1,
                    source: "sc".into(),
                },
            ],
            ..Refs::default()
        };
        let charts = chart_views(&refs);
        assert_eq!(charts.as_array().unwrap().len(), 1);
        assert_eq!(charts[0]["id"], "thb");
        let accounts = account_views(&refs);
        // THB-chart accounts only (TS does not re-check chart status, so the
        // archived THB chart's account stays); NULL currency falls back to THB.
        let ids: Vec<&str> = accounts
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["a-thb", "a-old"]);
        assert_eq!(accounts[0]["currency"], "THB");
    }

    #[test]
    fn statements_match_the_retained_reads() {
        assert!(CHARTS_SQL.contains("FROM finance_charts c WHERE c.company_id=$1 ORDER BY c.id"));
        assert!(
            ACCOUNTS_SQL.contains("FROM finance_accounts a WHERE a.company_id=$1 ORDER BY a.id")
        );
        assert!(PERIODS_SQL.contains("p.close_version version,to_jsonb(p)::text source"));
        assert!(RATES_SQL.contains(
            "r.effective_date::text effective_date,r.currency_per_usd::text currency_per_usd"
        ));
        assert!(
            MONEY_SQL.contains("company_currency_scales s WHERE s.company_id=$1 ORDER BY kind")
        );
        assert!(PRODUCTION_STATE_SQL.contains(
            "FROM manufacturing_order_postings p,scope WHERE p.company_id=scope.company_id"
        ));
        assert!(PRODUCTION_STATE_SQL.contains("economic_image"));
        assert!(
            STOCK_STATE_SQL
                .contains("FROM inventory_counts WHERE company_id=$1 AND status='posted'")
        );
        assert!(SALES_HISTORY_SQL.contains("ORDER BY kind,source"));
        assert!(DOCUMENT_STATE_SQL.contains("commerce_goods_valuations"));
        assert!(EFFECTIVE_SQL.contains("WHERE s.company_id=$1"));
        // G3 fallback arm (`finance_rd_commerce_sales_defaults`).
        assert!(SALES_DEFAULTS_SQL.contains("d.tax_account_id output_tax_account_id"));
        assert!(
            SALES_DEFAULTS_SQL.contains("ORDER BY d.created_at DESC,d.id LIMIT 1")
        );
    }

    #[test]
    fn capabilities_are_the_ts_four() {
        assert_eq!(
            CAPABILITIES,
            [
                "manufacturing.materials",
                "manufacturing.costs",
                "inventory.stock-core",
                "finance.production-costing"
            ]
        );
    }

    struct FixedClock(erpx_platform_shared_server::public::TimestampMillis);

    impl Clock for FixedClock {
        fn now(&self) -> erpx_platform_shared_server::public::TimestampMillis {
            self.0
        }
    }

    struct FakeSessions(Result<PostingPrereqSession, BusinessError>);

    impl PostingPrereqSessionPort for FakeSessions {
        fn resolve<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> erpx_finance_server::public::native_r3_posting_prereq::PostingPrereqHttpFuture<
            'a,
            PostingPrereqSession,
        > {
            let result = self.0.clone();
            Box::pin(async move { result })
        }
    }

    struct FakePurchases;

    impl PostingPrereqPurchasePort for FakePurchases {
        fn read_purchased_accesses<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _mode: FinanceEnforcementMode,
            _company_id: &'a str,
            _capabilities: &'a [&'static str],
        ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<
            'a,
            BTreeMap<String, FinancePurchasedAccess>,
            BusinessError,
        > {
            panic!("purchases must not be read before database access")
        }
    }

    fn make_backend(
        sessions: Arc<dyn PostingPrereqSessionPort>,
    ) -> ManufacturingPostingPrereqBackend {
        let config =
            erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
                "postgres://unused.invalid/erpx",
            )
            .unwrap();
        let pool = erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
            &config,
            erpx_platform_runtime_server::public::postgres::PoolLimits {
                max_connections: 1,
                acquire_timeout: std::time::Duration::from_secs(1),
            },
        )
        .unwrap();
        ManufacturingPostingPrereqBackend::new(
            pool,
            Arc::new(FixedClock(
                erpx_platform_shared_server::public::TimestampMillis::new(1_800_000_000_000),
            )),
            sessions,
            Arc::new(FakePurchases),
        )
    }

    #[tokio::test]
    async fn prerequisites_denies_without_permission_before_database() {
        let mut denied = session();
        denied.permissions = vec!["finance.read".into()];
        let backend = make_backend(Arc::new(FakeSessions(Ok(denied))));
        let headers = HeaderMap::new();
        let view = backend
            .prerequisites(PrereqHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
            })
            .await
            .unwrap();
        assert_eq!(view["companyId"], "c1");
        assert_eq!(view["available"], false);
        assert_eq!(view["configured"], Value::Null);
        assert_eq!(view["contextKey"], Value::Null);
        assert_eq!(view["unavailableReason"], "authority-required");
    }

    #[tokio::test]
    async fn prerequisites_propagates_failed_session_before_database() {
        let backend = make_backend(Arc::new(FakeSessions(Err(BusinessError::new(
            FailureKind::Unauthenticated,
            "FINANCE_POSTING_PREREQUISITES_SESSION_REQUIRED",
            "Your session could not be confirmed for posting prerequisites.",
        )))));
        let headers = HeaderMap::new();
        let error = backend
            .prerequisites(PrereqHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "FINANCE_POSTING_PREREQUISITES_SESSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }
}
