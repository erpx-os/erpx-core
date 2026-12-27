//! Composition backend for the native Manufacturing posting-setup
//! (`GET|POST /production/posting-setup`, N305 Option A).
//!
//! Clone-adapted from `commerce_posting_setup.rs` sales-goods arm plus
//! `manufacturing_posting_prereq.rs`: D1 session/purchase binds reused
//! as-is, finance state cloned from the commerce finance state, document
//! state cloned, production/stock economics cloned from the
//! prerequisites backend. The owner write core is commerce
//! `initialize_manufacturing_posting_setup` (same `commerce_settings`
//! row, operation `commerce.manufacturing-posting-setup.initialize`).
//!
//! Manufacturing divergences from the sales-goods arm (deleted TS
//! `manufacturing-posting-setup.ts` at 58dac1c709^):
//! - modules `[manufacturing, inventory, finance]`, capabilities
//!   `[manufacturing.materials, manufacturing.costs, inventory.stock-core,
//!   finance.production-costing]`;
//! - refusal `documents.goods || production.economics ||
//!   stock.economics || finance.historyInvalid` ->
//!   `history-requires-review`, else defaults-blocked or
//!   history-without-defaults -> `sales-defaults-required`;
//! - view charts/accounts restricted to active THB charts;
//!   `unsupportedExistingMapping` = configured chart base_currency != THB
//!   (a missing chart counts as unsupported, prerequisites precedent);
//! - `contextKey` is the TS 4-tuple `[authorityImage, sourcesImage,
//!   expectedSalesDefaults, configuration]` where the first two elements
//!   are JSON strings (sources image = `[finance.image, documents.image,
//!   production.image, stock.image]`), not the sales-goods 6-tuple;
//! - write errors `MANUFACTURING_POSTING_CONTEXT_CHANGED` /
//!   `MANUFACTURING_POSTING_HISTORY_REQUIRES_REVIEW` /
//!   `MANUFACTURING_POSTING_SOURCE_CHANGED`; already-configured reuses
//!   `COMMERCE_POSTING_ALREADY_CONFIGURED`; finance-validate clauses
//!   keep their TS `SALES_GOODS_*` / `SALES_DEFAULTS_REQUIRED` codes.
//!
//! Recorded parity gaps (precedents in place):
//! - D3 receipt hash: owner `canonical()` does not byte-match the TS
//!   `nativePostingCommit` fingerprint; TS-issued receipts replay as
//!   source-changed (OC39 section 4 precedent).
//! - Beta actor: TS pre-checks reject `actor.beta`; the reused session
//!   port exposes no beta fact (prerequisites backend precedent).
//! - Parse errors are `SALES_GOODS_POSTING_SETUP_INVALID` (schema alias).
//! - Owner economics probe is goods-only; the wider TS refusal is
//!   enforced by this backend before the call (see owner wrapper doc).
use erpx_commerce_server::public::posting_setup::{
    MANUFACTURING_OPERATION, PostingSetupInput, SalesGoodsPostingSetupInput, current_mapping,
    initialize_manufacturing_posting_setup, parse_sales_goods_posting_setup,
};
use erpx_finance_server::public::document_history::{
    FinanceCapabilityPurpose, FinanceEnforcementMode, FinancePurchasedAccess,
};
use erpx_finance_server::public::embedded_currency_rules;
use erpx_finance_server::public::finance_setup::lock_finance_setup_sources;
use erpx_finance_server::public::native_r3_posting_prereq::{
    PostingPrereqPurchasePort, PostingPrereqSession, PostingPrereqSessionPort, PurchaseVerdict,
};
#[cfg(feature = "private-field-api")]
use erpx_identity_access_server::public::AccountPolicy;
#[cfg(feature = "private-field-api")]
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
#[cfg(feature = "private-field-api")]
use erpx_manufacturing_server::public::production_subtrees::{
    PgPostingSubtreeBackend, PurchaseFlags, SubtreeActor, SubtreePurchasePort,
    SubtreeSessionPort,
};
#[cfg(feature = "private-field-api")]
use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
#[cfg(feature = "private-field-api")]
use erpx_platform_shared_server::public::{HoldingId, TimestampMillis};
#[cfg(feature = "private-field-api")]
use std::future::Future;
#[cfg(feature = "private-field-api")]
use std::pin::Pin;
use erpx_manufacturing_server::public::native_r3_posting_setup::{
    PostingSetupHttpBackend, PostingSetupHttpFuture, PostingSetupHttpRequest,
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

#[cfg(test)]
#[path = "../../../tests/support/rust-postgres.rs"]
mod fixture;

/// TS purchased capabilities (deleted `manufacturing-posting-setup.ts`).
const CAPABILITIES: [&str; 4] = [
    "manufacturing.materials",
    "manufacturing.costs",
    "inventory.stock-core",
    "finance.production-costing",
];
/// TS production-module gate (`requireManufacturingPostingFinanceAuthority`).
const MODULES: [&str; 3] = ["manufacturing", "inventory", "finance"];

const CHARTS_SQL: &str = "SELECT c.id,c.name,c.base_currency,c.status,c.version,to_jsonb(c)::text source FROM finance_charts c WHERE c.company_id=$1 ORDER BY c.id";
const ACCOUNTS_SQL: &str = "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.currency,a.control_kind,a.status,a.version,to_jsonb(a)::text source FROM finance_accounts a WHERE a.company_id=$1 ORDER BY a.id";
const RECEIPT_SQL: &str = "SELECT record_id FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4";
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
const PRODUCTION_STATE_SQL: &str = "WITH scope AS(SELECT $1::text company_id),orders AS MATERIALIZED(SELECT o.* FROM manufacturing_orders o,scope WHERE o.company_id=scope.company_id),postings AS MATERIALIZED(SELECT p.* FROM manufacturing_order_postings p,scope WHERE p.company_id=scope.company_id),movements AS MATERIALIZED(SELECT m.* FROM manufacturing_cost_movements m,scope WHERE m.company_id=scope.company_id)\n SELECT EXISTS(SELECT 1 FROM postings) OR EXISTS(SELECT 1 FROM movements) OR EXISTS(SELECT 1 FROM orders WHERE material_cost_minor<>0 OR labor_cost_minor<>0 OR overhead_cost_minor<>0 OR reported_output_milli<>0 OR reported_scrap_milli<>0) economics,\n jsonb_build_array((SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM postings p),(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM movements m))::text economic_image,\n jsonb_build_array((SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM postings p),(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM movements m),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM manufacturing_accounting_profiles p,scope WHERE p.company_id=scope.company_id))::text image";
const STOCK_STATE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM inventory_counts WHERE company_id=$1 AND status='posted') economics,COALESCE((SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM inventory_counts c WHERE c.company_id=$2),'[]'::jsonb)::text image";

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
        "MANUFACTURING_POSTING_SETUP_UNAVAILABLE",
        "The Manufacturing posting setup is unavailable.",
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

/// TS GET pre-check: holding scope, no branch/department narrowing,
/// `finance.read` + `finance.write` (beta clause unrepresentable, see
/// module doc).
fn authority_ready(session: &PostingPrereqSession) -> bool {
    let actor = &session.actor;
    actor.scope_kind == "holding"
        && actor.branch_id.is_none()
        && actor.department_id.is_none()
        && session.has_permission("finance.read")
        && session.has_permission("finance.write")
}

/// TS POST authority throw order (`requireManufacturingPostingFinanceAuthority`):
/// permissions, then Company scope (`COMPANY_FINANCE_REQUIRED`). Module
/// enablement runs in-unit beside it.
fn require_post_authority_manufacturing(
    session: &PostingPrereqSession,
) -> Result<(), BusinessError> {
    if !session.has_permission("finance.read") || !session.has_permission("finance.write") {
        return Err(permission_required());
    }
    let actor = &session.actor;
    if actor.scope_kind != "holding" || actor.branch_id.is_some() || actor.department_id.is_some()
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_FINANCE_REQUIRED",
            "Use a current Company Finance assignment for initial production posting configuration.",
        ));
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

/// TS effective joined Sales service: `chart_id,currency,
/// receivable_account_id,revenue_account_id,output_tax_account_id`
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

#[derive(Clone, Debug)]
struct ProductionState {
    economics: bool,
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
    text(&row, "economic_image")?;
    Ok(ProductionState {
        economics: row
            .try_get::<bool, _>("economics")
            .map_err(|_| PgTransactionError::Business(unavailable()))?,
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

/// TS manufacturing `authorityImage`: the JSON string whose last element
/// is the whole IAM projection object (identical render to sales-goods).
fn manufacturing_authority_image(session: &PostingPrereqSession) -> String {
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

/// TS `sources().image`: JSON array of the four source image strings.
fn sources_image(
    finance: &FinanceState,
    documents: &DocumentState,
    production: &ProductionState,
    stock: &StockState,
) -> String {
    format!(
        "[{},{},{},{}]",
        json_str(&finance.image),
        json_str(&documents.image),
        json_str(&production.image),
        json_str(&stock.image)
    )
}

/// TS manufacturing `contextKey` (deleted adapter): sha256 of
/// `[authorityImage, sourcesImage, expectedSalesDefaults, configuration]`.
fn manufacturing_context_key(
    session: &PostingPrereqSession,
    sources_image: &str,
    expected: &Option<(String, i64)>,
    configuration: &Option<Value>,
) -> String {
    sha256_hex(&format!(
        "[{},{},{},{}]",
        json_str(&manufacturing_authority_image(session)),
        json_str(sources_image),
        expected_sales_defaults_json(expected),
        configuration_json(configuration),
    ))
}

/// TS view charts: active THB charts only.
fn chart_views_thb(refs: &Refs) -> Value {
    Value::Array(
        refs.charts
            .iter()
            .filter(|row| row.status == "active" && row.base_currency == "THB")
            .map(|row| {
                serde_json::json!({"id": row.id, "name": row.name, "baseCurrency": row.base_currency})
            })
            .collect(),
    )
}

/// TS view accounts: active accounts on active THB charts only.
fn account_views_thb(refs: &Refs) -> Value {
    let thb_chart_ids: Vec<&str> = refs
        .charts
        .iter()
        .filter(|row| row.status == "active" && row.base_currency == "THB")
        .map(|row| row.id.as_str())
        .collect();
    let base_currency: BTreeMap<String, String> = refs
        .charts
        .iter()
        .map(|c| (c.id.clone(), c.base_currency.clone()))
        .collect();
    Value::Array(
        refs.accounts
            .iter()
            .filter(|row| row.status == "active" && thb_chart_ids.contains(&row.chart_id.as_str()))
            .map(|row| {
                // Legacy rows may carry a NULL currency meaning the chart
                // base currency (commerce account-view precedent).
                let currency = row.currency.clone().or_else(|| base_currency.get(&row.chart_id).cloned()).unwrap_or_default();
                serde_json::json!({"id": row.id, "chartId": row.chart_id, "code": row.code, "name": row.name, "category": row.category, "currency": currency, "controlKind": row.control_kind})
            })
            .collect(),
    )
}

fn manufacturing_unavailable(company_id: &str, reason: &'static str) -> Value {
    serde_json::json!({"companyId": company_id, "available": false, "configured": null, "version": null, "canConfigure": false, "contextKey": null, "configuration": null, "charts": [], "accounts": [], "expectedSalesDefaults": null, "requiresApprovedDefaults": false, "unsupportedExistingMapping": false, "unavailableReason": reason})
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
/// array, so the authority image (whole iam verbatim) can cover
/// permission drift. Empty/invalid iam reads `null` on both sides in
/// the image, and a bare `{}` carries no permissions at all.
fn iam_known(session: &PostingPrereqSession) -> bool {
    serde_json::from_str::<Value>(&session.actor.iam_json)
        .is_ok_and(|value| value.get("permissions").is_some_and(Value::is_array))
}

/// Drift-only compare (G5, sales-goods arm clone): the authority image
/// plus `queued_assignment_version`, with a permissions/person fallback
/// when either iam is not known. Preimage stays byte-identical. The
/// `manufacturing` flag is kept for signature parity with the clone
/// source; only the true arm is used here.
fn drift_changed(
    session: &PostingPrereqSession,
    current: &PostingPrereqSession,
    manufacturing: bool,
) -> bool {
    if manufacturing {
        manufacturing_authority_image(session) != manufacturing_authority_image(current)
            || json_opt_i64(session.queued_assignment_version)
                != json_opt_i64(current.queued_assignment_version)
            || ((!iam_known(session) || !iam_known(current))
                && (session.permissions != current.permissions
                    || session.person_user_ids != current.person_user_ids))
    } else {
        manufacturing_authority_image(session) != manufacturing_authority_image(current)
            || emergency_until(session) != emergency_until(current)
    }
}

/// TS `refusal(state)` (deleted adapter), evaluated only when the
/// Company is not configured.
fn manufacturing_reason(
    documents: &DocumentState,
    production: &ProductionState,
    stock: &StockState,
    finance: &FinanceState,
) -> Option<&'static str> {
    if documents.goods || production.economics || stock.economics || finance.history_invalid {
        Some("history-requires-review")
    } else if finance.defaults_blocked || (documents.history && finance.defaults.is_none()) {
        Some("sales-defaults-required")
    } else {
        None
    }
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

/// TS `validateManufacturingPostingFinanceState` over already-read
/// finance state (the shared sales-goods finance validator).
async fn validate_manufacturing_references(
    connection: &mut PgConnection,
    company_id: &str,
    finance: &FinanceState,
    requires_approved_defaults: bool,
    input: &SalesGoodsPostingSetupInput,
) -> PgResult<()> {
    if finance.history_invalid {
        return Err(conflict(
            "SALES_GOODS_POSTING_HISTORY_REQUIRES_REVIEW",
            "The existing Sales financial source has a missing or foreign owner relationship. Reconcile the original source before initial goods setup.",
        )
        .into());
    }
    validate_references(connection, company_id, &finance.refs, &input.base).await?;
    if finance.defaults_blocked || (requires_approved_defaults && finance.defaults.is_none()) {
        return Err(conflict(
            "SALES_DEFAULTS_REQUIRED",
            "Restore or independently approve current Sales defaults before adding goods posting to existing documents.",
        )
        .into());
    }
    if input.expected_sales_defaults != finance.expected_sales_defaults {
        return Err(conflict(
            "SALES_GOODS_POSTING_DEFAULTS_CHANGED",
            "The reviewed Sales defaults edition changed. Keep the mapping draft and review the current edition.",
        )
        .into());
    }
    if !approved_default_matches(&finance.defaults, &input.base) {
        return Err(conflict(
            "SALES_GOODS_POSTING_DEFAULTS_CHANGED",
            "Retain the current independently approved Sales ledger, currency, receivable, revenue and VAT settings.",
        )
        .into());
    }
    Ok(())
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
    assert_modules(connection, &company_id, &MODULES).await?;
    let accesses = purchases
        .read_purchased_accesses(
            connection,
            FinanceEnforcementMode::Enforced,
            &company_id,
            &CAPABILITIES,
        )
        .await?;
    if !every_allowed(
        &accesses,
        &CAPABILITIES,
        FinanceCapabilityPurpose::History,
    )? {
        return Ok(manufacturing_unavailable(&company_id, "purchase-required"));
    }
    let configuration = current_mapping(connection, &company_id).await?;
    let finance = read_finance_state(connection, &company_id).await?;
    let documents = read_document_state(connection, &company_id).await?;
    let production = read_production_state(connection, &company_id).await?;
    let stock = read_stock_state(connection, &company_id).await?;
    let configured = configuration.is_some();
    let reason: Option<&'static str> = if configured {
        None
    } else {
        manufacturing_reason(&documents, &production, &stock, &finance)
    };
    let chart_id = configuration
        .as_ref()
        .and_then(|c| c.get("chartId"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let unsupported_existing_mapping = configured
        && finance
            .refs
            .charts
            .iter()
            .find(|row| Some(row.id.as_str()) == chart_id.as_deref())
            .map(|row| row.base_currency.as_str())
            != Some("THB");
    let current = resolve_drift(sessions, &host, &holding_slug, &headers).await?;
    if drift_changed(&session, &current, true) {
        return Err(conflict(
            "MANUFACTURING_POSTING_CONTEXT_CHANGED",
            "Current Company Finance authority changed while reading production posting setup.",
        )
        .into());
    }
    if !authority_ready(&current) {
        return Ok(manufacturing_unavailable(
            &current.actor.company_id.clone(),
            "authority-required",
        ));
    }
    assert_modules(connection, &current.actor.company_id, &MODULES).await?;
    purchase_verdict(
        &accesses,
        &CAPABILITIES,
        FinanceCapabilityPurpose::History,
    )?
    .require()
    .map_err(PgTransactionError::Business)?;
    let new_work = every_allowed(
        &accesses,
        &CAPABILITIES,
        FinanceCapabilityPurpose::NewWork,
    )?;
    let sources = sources_image(&finance, &documents, &production, &stock);
    Ok(serde_json::json!({
        "companyId": company_id,
        "available": true,
        "configured": configured,
        "version": if configured { 1 } else { 0 },
        "unsupportedExistingMapping": unsupported_existing_mapping,
        "canConfigure": !configured && reason.is_none() && new_work,
        "contextKey": manufacturing_context_key(&current, &sources, &finance.expected_sales_defaults, &configuration),
        "configuration": configuration,
        "expectedSalesDefaults": match &finance.expected_sales_defaults {
            Some((id, version)) => serde_json::json!({"id": id, "version": version}),
            None => Value::Null,
        },
        "requiresApprovedDefaults": documents.history,
        "charts": chart_views_thb(&finance.refs),
        "accounts": account_views_thb(&finance.refs),
        "unavailableReason": reason,
    }))
}

struct InitUnit<'a> {
    purchases: &'a Arc<dyn PostingPrereqPurchasePort>,
    sessions: &'a Arc<dyn PostingPrereqSessionPort>,
    host: String,
    holding_slug: String,
    headers: HeaderMap,
    session: PostingPrereqSession,
    raw: Value,
    input: SalesGoodsPostingSetupInput,
    key: String,
    now: i64,
}

async fn init_unit(connection: &mut PgConnection, unit: InitUnit<'_>) -> PgResult<Value> {
    let InitUnit {
        purchases,
        sessions,
        host,
        holding_slug,
        headers,
        session,
        raw,
        input,
        key,
        now,
    } = unit;
    lock_finance_setup_sources(connection).await?;
    let company_id = session.actor.company_id.clone();
    let user_id = session.actor.user_id.clone();
    require_post_authority_manufacturing(&session).map_err(PgTransactionError::Business)?;
    assert_modules(connection, &company_id, &MODULES).await?;
    let replay = receipt_exists(
        connection,
        &key,
        MANUFACTURING_OPERATION,
        &user_id,
        &company_id,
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
    let purpose = if replay {
        FinanceCapabilityPurpose::History
    } else {
        FinanceCapabilityPurpose::NewWork
    };
    purchase_verdict(&accesses, &CAPABILITIES, purpose)?
        .require()
        .map_err(PgTransactionError::Business)?;
    let configuration = current_mapping(connection, &company_id).await?;
    let finance = read_finance_state(connection, &company_id).await?;
    let documents = read_document_state(connection, &company_id).await?;
    let production = read_production_state(connection, &company_id).await?;
    let stock = read_stock_state(connection, &company_id).await?;
    let sources_before = sources_image(&finance, &documents, &production, &stock);
    let computed_context =
        manufacturing_context_key(&session, &sources_before, &finance.expected_sales_defaults, &configuration);
    if !replay {
        if configuration.is_some() {
            return Err(conflict("COMMERCE_POSTING_ALREADY_CONFIGURED", "The existing Company posting mapping is retained. Initial setup cannot replace it.").into());
        }
        if input.base.context_key != computed_context {
            return Err(conflict("MANUFACTURING_POSTING_CONTEXT_CHANGED", "The selected Company authority, reviewed defaults or original posting references changed. Keep the draft and review current setup.").into());
        }
        if manufacturing_reason(&documents, &production, &stock, &finance)
            == Some("history-requires-review")
        {
            return Err(conflict("MANUFACTURING_POSTING_HISTORY_REQUIRES_REVIEW", "Original Stock/production economics or invalid financial lineage require their original owner reconciliation. Initial setup cannot rebind them.").into());
        }
        validate_manufacturing_references(connection, &company_id, &finance, documents.history, &input).await?;
    }
    let expected_context = if replay {
        String::new()
    } else {
        computed_context
    };
    let result = initialize_manufacturing_posting_setup(
        connection,
        &company_id,
        &user_id,
        &raw,
        &key,
        now,
        &expected_context,
    )
    .await?;
    let current = resolve_drift(sessions, &host, &holding_slug, &headers).await?;
    if drift_changed(&session, &current, true) {
        return Err(conflict(
            "MANUFACTURING_POSTING_CONTEXT_CHANGED",
            "Current Company Finance authority changed before initial posting setup completed.",
        )
        .into());
    }
    require_post_authority_manufacturing(&current).map_err(PgTransactionError::Business)?;
    assert_modules(connection, &current.actor.company_id, &MODULES).await?;
    if !same_mapping(
        &current_mapping(connection, &company_id).await?,
        &input.base,
    ) {
        return Err(conflict(
            "MANUFACTURING_POSTING_SOURCE_CHANGED",
            "The original Company posting mapping changed before completion.",
        )
        .into());
    }
    let final_finance = read_finance_state(connection, &company_id).await?;
    let final_documents = read_document_state(connection, &company_id).await?;
    let final_production = read_production_state(connection, &company_id).await?;
    let final_stock = read_stock_state(connection, &company_id).await?;
    let sources_after =
        sources_image(&final_finance, &final_documents, &final_production, &final_stock);
    if sources_before != sources_after
        || (!replay
            && manufacturing_reason(
                &final_documents,
                &final_production,
                &final_stock,
                &final_finance,
            ) == Some("history-requires-review"))
    {
        return Err(conflict(
            "MANUFACTURING_POSTING_SOURCE_CHANGED",
            "Original production/Stock/Finance sources changed after initial setup effects.",
        )
        .into());
    }
    if !replay {
        validate_manufacturing_references(
            connection,
            &company_id,
            &final_finance,
            documents.history,
            &input,
        )
        .await?;
        if finance.service != "null" && finance.service != final_finance.service {
            return Err(conflict(
                "MANUFACTURING_POSTING_SOURCE_CHANGED",
                "Initial production setup cannot alter the original reviewed service posting semantics.",
            )
            .into());
        }
    }
    purchase_verdict(&accesses, &CAPABILITIES, purpose)?
        .require()
        .map_err(PgTransactionError::Business)?;
    Ok(result)
}

/// Postgres Manufacturing posting-setup backend for one Holding pool.
pub(crate) struct ManufacturingPostingSetupBackend {
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    sessions: Arc<dyn PostingPrereqSessionPort>,
    purchases: Arc<dyn PostingPrereqPurchasePort>,
}

impl ManufacturingPostingSetupBackend {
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

impl PostingSetupHttpBackend for ManufacturingPostingSetupBackend {
    fn read<'a>(
        &'a self,
        request: PostingSetupHttpRequest<'a>,
    ) -> PostingSetupHttpFuture<'a, Value> {
        Box::pin(async move {
            let session = self.resolve(&request).await?;
            if !authority_ready(&session) {
                return Ok(manufacturing_unavailable(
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

    fn initialize<'a>(
        &'a self,
        request: PostingSetupHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSetupHttpFuture<'a, Value> {
        Box::pin(async move {
            // Parse first, before session/purchase work (TS route precedence).
            let parsed = parse_sales_goods_posting_setup(&input)?;
            let key = key.to_owned();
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
                    let raw = input.clone();
                    let parsed = parsed.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        init_unit(
                            connection,
                            InitUnit {
                                purchases: &purchases,
                                sessions: &sessions,
                                host,
                                holding_slug,
                                headers,
                                session,
                                raw,
                                input: parsed,
                                key,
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

#[cfg(feature = "private-field-api")]
pub(crate) fn manufacturing_posting_setup_backend(
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: erpx_platform_shared_server::public::HoldingId,
) -> Arc<ManufacturingPostingSetupBackend> {
    Arc::new(ManufacturingPostingSetupBackend::new(
        pool,
        clock,
        // D1: reuse the finance prerequisites session/purchase binds as-is.
        Arc::new(crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(authorizer, policy)),
        Arc::new(crate::posting_prereq_bind::PostingPrereqPurchaseAdapter::new(holding)),
    ))
}

#[cfg(feature = "private-field-api")]
struct SubtreeSessionAdapter {
    inner: crate::posting_prereq_bind::PostingPrereqSessionAdapter,
}

#[cfg(feature = "private-field-api")]
impl SubtreeSessionPort for SubtreeSessionAdapter {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> Pin<Box<dyn Future<Output = Result<SubtreeActor, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            let session = self.inner.resolve(host, holding_slug, headers).await?;
            let actor = session.actor;
            Ok(SubtreeActor {
                holding_id: session.holding_id,
                company_id: actor.company_id,
                user_id: actor.user_id,
                assignment_id: actor.assignment_id,
                role: actor.role,
                branch_id: actor.branch_id,
                department_id: actor.department_id,
                scope_kind: actor.scope_kind,
                scope_node_id: actor.scope_node_id,
                session_id: actor.session_id,
                revision: actor.revision,
                assignment_version: actor.assignment_version,
                authority: session.authority,
                iam_json: actor.iam_json,
                queued_assignment_version: session.queued_assignment_version,
                identity_version: session.identity_version,
                role_revision: session.role_revision,
                hr_appointment_version: session.hr_appointment_version,
                permissions: session.permissions,
                person_user_ids: session.person_user_ids,
            })
        })
    }
}

#[cfg(feature = "private-field-api")]
struct SubtreePurchaseAdapter(crate::posting_prereq_bind::PostingPrereqPurchaseAdapter);

#[cfg(feature = "private-field-api")]
impl SubtreePurchasePort for SubtreePurchaseAdapter {
    fn accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        capabilities: &'a [&'a str],
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, PurchaseFlags>, BusinessError> {
        Box::pin(async move {
            let accesses = self
                .0
                .read_at(
                    connection,
                    FinanceEnforcementMode::Enforced,
                    company_id,
                    capabilities,
                    now,
                )
                .await?;
            Ok(accesses
                .into_iter()
                .map(|(capability, access)| {
                    let flags = PurchaseFlags {
                        history: access.history,
                        new_work: access.new_work,
                        settle_existing: access.settle_existing,
                    };
                    (capability, flags)
                })
                .collect())
        })
    }
}

#[cfg(feature = "private-field-api")]
pub(crate) fn manufacturing_posting_subtree_backend(
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
) -> Arc<PgPostingSubtreeBackend> {
    Arc::new(PgPostingSubtreeBackend::new(
        pool,
        clock,
        Arc::new(SubtreeSessionAdapter {
            inner: crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(
                authorizer, policy,
            ),
        }),
        Arc::new(SubtreePurchaseAdapter(
            crate::posting_prereq_bind::PostingPrereqPurchaseAdapter::new(holding),
        )),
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

    fn session_with_authority() -> PostingPrereqSession {
        let mut session = session();
        session.authority =
            Some(serde_json::json!({"sessionId": "s1", "revision": 2, "assignmentVersion": 1}));
        session
    }

    const SOURCES_IMAGE: &str = "[\"FIN\",\"DOC\",\"PROD\",\"STOCK\"]";

    #[test]
    fn context_key_matches_ts_four_tuple_golden_vectors() {
        // Independently computed from the TS formula
        // sha256(JSON.stringify([authorityImage, sourcesImage,
        // expectedSalesDefaults, configuration])) over literal preimages
        // with this fixture's authority image, never from Rust output.
        assert_eq!(
            manufacturing_context_key(&session(), SOURCES_IMAGE, &None, &None),
            "72ff1841a166adde202fe1b10dc4e08987c0b026334c0b6ca28908bb7e1551a5"
        );
        let configuration = Some(serde_json::json!({
            "chartId": "chart-1", "currency": "THB",
            "receivableAccountId": "a1", "payableAccountId": "a2",
            "revenueAccountId": "a3", "inventoryAccountId": "a4",
            "clearingAccountId": "a5", "cogsAccountId": "a6",
            "inputTaxAccountId": "a7", "outputTaxAccountId": "a8",
            "cashAccountId": "a9"
        }));
        assert_eq!(
            manufacturing_context_key(
                &session(),
                SOURCES_IMAGE,
                &Some(("d1".into(), 2)),
                &configuration,
            ),
            "f5c774212c670660d032ce69e9bb6176ee6fcb79021611f0e7888330e4964dbe"
        );
    }

    #[test]
    fn authority_image_carries_whole_iam_object() {
        assert_eq!(
            manufacturing_authority_image(&session()),
            "[\"h1\",\"c1\",null,null,\"u1\",\"a1\",\"accountant\",null,{\"personUserIds\":[\"u1\"],\"permissions\":[\"finance.read\",\"finance.write\"]}]"
        );
        assert_eq!(
            manufacturing_authority_image(&session_with_authority()),
            "[\"h1\",\"c1\",null,null,\"u1\",\"a1\",\"accountant\",{\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":1},{\"personUserIds\":[\"u1\"],\"permissions\":[\"finance.read\",\"finance.write\"]}]"
        );
    }

    #[test]
    fn unavailable_view_is_the_ts_shape() {
        let view = manufacturing_unavailable("c1", "authority-required");
        assert_eq!(view["available"], false);
        assert_eq!(view["configured"], Value::Null);
        assert_eq!(view["version"], Value::Null);
        assert_eq!(view["canConfigure"], false);
        assert_eq!(view["contextKey"], Value::Null);
        assert_eq!(view["configuration"], Value::Null);
        assert_eq!(view["expectedSalesDefaults"], Value::Null);
        assert_eq!(view["requiresApprovedDefaults"], false);
        assert_eq!(view["unsupportedExistingMapping"], false);
        assert_eq!(view["unavailableReason"], "authority-required");
    }

    fn finance() -> FinanceState {
        FinanceState {
            refs: Refs::default(),
            defaults: None,
            expected_sales_defaults: None,
            service: "null".into(),
            history_invalid: false,
            defaults_blocked: false,
            image: "fin".into(),
        }
    }

    #[test]
    fn reason_precedence_matches_ts_refusal() {
        let documents = DocumentState { history: false, goods: false, image: "doc".into() };
        let production = ProductionState { economics: false, image: "prod".into() };
        let stock = StockState { economics: false, image: "stock".into() };
        let finance = finance();
        assert_eq!(manufacturing_reason(&documents, &production, &stock, &finance), None);

        let mut goods = documents.clone();
        goods.goods = true;
        assert_eq!(
            manufacturing_reason(&goods, &production, &stock, &finance),
            Some("history-requires-review")
        );
        let mut econ = production.clone();
        econ.economics = true;
        assert_eq!(
            manufacturing_reason(&documents, &econ, &stock, &finance),
            Some("history-requires-review")
        );
        let mut stocked = stock.clone();
        stocked.economics = true;
        assert_eq!(
            manufacturing_reason(&documents, &production, &stocked, &finance),
            Some("history-requires-review")
        );
        let mut invalid = finance.clone();
        invalid.history_invalid = true;
        assert_eq!(
            manufacturing_reason(&documents, &production, &stock, &invalid),
            Some("history-requires-review")
        );
        let mut blocked = finance.clone();
        blocked.defaults_blocked = true;
        assert_eq!(
            manufacturing_reason(&documents, &production, &stock, &blocked),
            Some("sales-defaults-required")
        );
        let mut history = documents.clone();
        history.history = true;
        assert_eq!(
            manufacturing_reason(&history, &production, &stock, &finance),
            Some("sales-defaults-required")
        );
    }

    #[test]
    fn drift_compare_covers_fields_excluded_from_preimage() {
        let base = session();
        assert!(!drift_changed(&base, &base.clone(), true));

        // Image excludes queued_assignment_version.
        let mut queued = base.clone();
        queued.queued_assignment_version = Some(4);
        assert_eq!(
            manufacturing_authority_image(&base),
            manufacturing_authority_image(&queued)
        );
        assert!(drift_changed(&base, &queued, true));
        // Whole-iam image already covers iam permission flips.
        let mut iam_flip = base.clone();
        iam_flip.actor.iam_json =
            "{\"personUserIds\":[\"u1\"],\"permissions\":[\"finance.read\"]}".into();
        assert_ne!(
            manufacturing_authority_image(&base),
            manufacturing_authority_image(&iam_flip)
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
    fn thb_views_filter_non_thb_and_inactive_charts() {
        let chart = |id: &str, base_currency: &str, status: &str| ChartRow {
            id: id.into(),
            name: id.into(),
            base_currency: base_currency.into(),
            status: status.into(),
            source: format!("src-{id}"),
        };
        let account = |id: &str, chart_id: &str, status: &str| AccountRow {
            id: id.into(),
            chart_id: chart_id.into(),
            code: id.into(),
            name: id.into(),
            category: "asset".into(),
            currency: Some("THB".into()),
            control_kind: "none".into(),
            status: status.into(),
            source: format!("src-{id}"),
        };
        let refs = Refs {
            charts: vec![
                chart("thb-1", "THB", "active"),
                chart("usd-1", "USD", "active"),
                chart("thb-2", "THB", "inactive"),
            ],
            accounts: vec![
                account("a-thb", "thb-1", "active"),
                account("a-usd", "usd-1", "active"),
                account("a-inactive", "thb-1", "inactive"),
                account("a-thb2", "thb-2", "active"),
            ],
            image: String::new(),
        };
        let charts = chart_views_thb(&refs);
        assert_eq!(charts.as_array().unwrap().len(), 1);
        assert_eq!(charts[0]["id"], "thb-1");
        let accounts = account_views_thb(&refs);
        assert_eq!(accounts.as_array().unwrap().len(), 1);
        assert_eq!(accounts[0]["id"], "a-thb");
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

    struct FixedClock(erpx_platform_shared_server::public::TimestampMillis);

    impl Clock for FixedClock {
        fn now(&self) -> erpx_platform_shared_server::public::TimestampMillis {
            self.0
        }
    }

    struct FakeSessions(PostingPrereqSession);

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
            let session = self.0.clone();
            Box::pin(async move { Ok(session) })
        }
    }

    struct FakePurchases;

    impl PostingPrereqPurchasePort for FakePurchases {
        fn read_purchased_accesses<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _mode: FinanceEnforcementMode,
            _company_id: &'a str,
            capabilities: &'a [&'static str],
        ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<
            'a,
            BTreeMap<String, FinancePurchasedAccess>,
            BusinessError,
        > {
            let granted = FinancePurchasedAccess {
                new_work: true,
                settle_existing: true,
                history: true,
                revision: "test".into(),
                codes: erpx_finance_server::public::document_history::FinancePurchaseCodes {
                    new_work: "OK".into(),
                    settle_existing: "OK".into(),
                    history: "OK".into(),
                },
            };
            let accesses = capabilities
                .iter()
                .map(|capability| ((*capability).to_owned(), granted.clone()))
                .collect();
            Box::pin(async move { Ok(accesses) })
        }
    }

    async fn seed_company(pool: &DatabasePool, company: &str, chart_id: &str) -> Vec<(&'static str, String)> {
        sqlx::query("INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) VALUES($1,$2,$3,'THB','IFRS',$4,1,1)")
            .bind(chart_id)
            .bind(company)
            .bind("Actual chart")
            .bind("u1")
            .execute(pool.raw())
            .await
            .unwrap();
        let roles: [(&str, &str, &str); 9] = [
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
        let mut seeded = Vec::new();
        for (field, category, control) in roles {
            let account_id = format!("acct-{company}-{field}");
            sqlx::query("INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,'THB',$7,$8,1,1)")
                .bind(&account_id)
                .bind(chart_id)
                .bind(company)
                .bind(format!("CODE-{field}"))
                .bind(format!("Actual {field}"))
                .bind(category)
                .bind(i64::from(control != "none"))
                .bind(control)
                .execute(pool.raw())
                .await
                .unwrap();
            seeded.push((field, account_id));
        }
        seeded
    }

    fn make_backend(pool: DatabasePool, session: PostingPrereqSession) -> Arc<ManufacturingPostingSetupBackend> {
        Arc::new(ManufacturingPostingSetupBackend::new(
            pool,
            Arc::new(FixedClock(
                erpx_platform_shared_server::public::TimestampMillis::new(1_800_000_000_000),
            )),
            Arc::new(FakeSessions(session)),
            Arc::new(FakePurchases),
        ))
    }

    /// Postgres parity for the mounted backend (N305 A6a): view shape and
    /// THB filter, context-changed guard, initialize + receipt operation,
    /// replay, already-configured, and the stock-economics refusal.
    /// Env-gated like the PMS in-crate precedent: no-op without
    /// `ERPX_TEST_ADMIN_URL`; assumes non-production `NODE_ENV` so the
    /// module gate admits (production assert path is PDA-covered).
    #[tokio::test]
    async fn posting_setup_view_initialize_replay_and_refusals_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        super::fixture::with_database(2, |pool| async move {
            use erpx_platform_runtime_server::public::postgres::{
                MigrationTrack, load_migrations, migrate_database,
            };
            let root = std::path::Path::new("/nonexistent/erpx-migration-root-absent");
            let files = load_migrations(root, MigrationTrack::HoldingWrite)
                .await
                .unwrap();
            migrate_database(&pool, MigrationTrack::HoldingWrite, &files)
                .await
                .unwrap();

            let headers = HeaderMap::new();
            fn setup_request<'a>(headers: &'a HeaderMap) -> PostingSetupHttpRequest<'a> {
                PostingSetupHttpRequest {
                    host: "acme.example.test",
                    holding_slug: "acme",
                    headers,
                }
            }

            let accounts = seed_company(&pool, "c1", "chart-c1").await;
            let backend = make_backend(pool.clone(), session());

            let view = backend.read(setup_request(&headers)).await.unwrap();
            assert_eq!(view["available"], true);
            assert_eq!(view["configured"], false);
            assert_eq!(view["canConfigure"], true);
            assert_eq!(view["expectedSalesDefaults"], Value::Null);
            assert_eq!(view["unsupportedExistingMapping"], false);
            assert_eq!(view["unavailableReason"], Value::Null);
            assert_eq!(view["charts"].as_array().unwrap().len(), 1);
            assert_eq!(view["accounts"].as_array().unwrap().len(), 9);
            let context_key = view["contextKey"].as_str().unwrap().to_owned();

            let body = |context_key: &str| {
                let mut body = serde_json::json!({
                    "expectedVersion": 0,
                    "contextKey": context_key,
                    "reason": "Actual Manufacturing-only initial owner mapping",
                    "expectedSalesDefaults": null,
                    "chartId": "chart-c1",
                    "currency": "THB",
                });
                for (field, account_id) in &accounts {
                    body[field] = serde_json::json!(account_id);
                }
                body
            };

            let wrong = backend
                .initialize(setup_request(&headers), body(&"0".repeat(64)), "key-wrong")
                .await
                .unwrap_err();
            assert_eq!(wrong.code, "MANUFACTURING_POSTING_CONTEXT_CHANGED");

            let mapped = backend
                .initialize(setup_request(&headers), body(&context_key), "key-1")
                .await
                .unwrap();
            assert_eq!(mapped, serde_json::json!({"id": "c1", "status": "configured", "version": 1}));
            let replay = backend
                .initialize(setup_request(&headers), body(&context_key), "key-1")
                .await
                .unwrap();
            assert_eq!(replay, mapped);

            let again = backend
                .initialize(setup_request(&headers), body(&context_key), "key-2")
                .await
                .unwrap_err();
            assert_eq!(again.code, "COMMERCE_POSTING_ALREADY_CONFIGURED");
            let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id='key-2'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(receipts, 0);
            let operation: String = sqlx::query_scalar(
                "SELECT operation FROM command_receipts WHERE command_id='key-1'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(operation, MANUFACTURING_OPERATION);

            let configured_view = backend.read(setup_request(&headers)).await.unwrap();
            assert_eq!(configured_view["configured"], true);
            assert_eq!(configured_view["canConfigure"], false);

            // Stock-economics refusal on a second Company: a posted count
            // is prior Stock economics with no mapping to bind.
            let accounts2 = seed_company(&pool, "c2", "chart-c2").await;
            sqlx::query("INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES('c2','company','c2','Fixture company','c2')")
                .execute(pool.raw())
                .await
                .unwrap();
            sqlx::query("INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES('branch-1','branch','branch-1','Fixture branch','c2')")
                .execute(pool.raw())
                .await
                .unwrap();
            sqlx::query("INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('warehouse-1','c2','branch-1','W1','Fixture warehouse')")
                .execute(pool.raw())
                .await
                .unwrap();
            sqlx::query("INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,created_by,prepared_by,created_at,updated_at) VALUES('count-c2','c2','branch-1','warehouse-1','C-1','2026-09-06','fixture posted count','posted','u1','u1',1,1)")
                .execute(pool.raw())
                .await
                .unwrap();
            let mut session2 = session();
            session2.actor.company_id = "c2".into();
            session2.actor.scope_node_id = "c2".into();
            let backend2 = make_backend(pool.clone(), session2);
            let view2 = backend2.read(setup_request(&headers)).await.unwrap();
            assert_eq!(view2["unavailableReason"], "history-requires-review");
            assert_eq!(view2["canConfigure"], false);
            let context2 = view2["contextKey"].as_str().unwrap().to_owned();
            let mut body2 = serde_json::json!({
                "expectedVersion": 0,
                "contextKey": context2,
                "reason": "Actual Manufacturing-only initial owner mapping",
                "expectedSalesDefaults": null,
                "chartId": "chart-c2",
                "currency": "THB",
            });
            for (field, account_id) in &accounts2 {
                body2[field] = serde_json::json!(account_id);
            }
            let refused = backend2
                .initialize(setup_request(&headers), body2, "key-c2")
                .await
                .unwrap_err();
            assert_eq!(refused.code, "MANUFACTURING_POSTING_HISTORY_REQUIRES_REVIEW");
            let settings: i64 = sqlx::query_scalar("SELECT count(*) FROM commerce_settings WHERE company_id='c2'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(settings, 0);
        })
        .await;
    }
}
