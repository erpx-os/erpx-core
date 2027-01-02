use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseSourceState {
    pub configured: bool,
    pub mapping_valid: bool,
    pub chart_id: Option<String>,
    pub currency: Option<String>,
    pub defaults_json: String,
    pub history: bool,
    pub defaults_required: bool,
    pub image: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseChartRow {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseAccountRow {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: Option<String>,
    pub control_kind: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesDefaultsIdentity {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovedDefaultsRow {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub tax_account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ServiceFields {
    pub chart_id: Option<String>,
    pub currency: Option<String>,
    pub receivable_account_id: Option<String>,
    pub revenue_account_id: Option<String>,
    pub output_tax_account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseFinanceState {
    pub charts: Vec<ExpenseChartRow>,
    pub accounts: Vec<ExpenseAccountRow>,
    pub defaults: Option<ApprovedDefaultsRow>,
    pub expected_sales_defaults: Option<SalesDefaultsIdentity>,
    pub service: Option<ServiceFields>,
    pub defaults_blocked: bool,
    pub history_invalid: bool,
    pub expense_economics: bool,
    pub image: String,
    pub retained_financial_image: String,
    pub retained_expense_image: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExpenseMappingConfig {
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub payable_account_id: String,
    pub revenue_account_id: String,
    pub inventory_account_id: String,
    pub clearing_account_id: String,
    pub cogs_account_id: String,
    pub input_tax_account_id: String,
    pub output_tax_account_id: String,
    pub cash_account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseMappingInput {
    pub context_key: String,
    pub reason: String,
    pub config: ExpenseMappingConfig,
    pub expected_sales_defaults: Option<Option<SalesDefaultsIdentity>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseMappingSnapshot {
    pub configured: bool,
    pub version: i64,
    pub can_configure: bool,
    pub context_key: String,
    pub configuration: Option<ExpenseMappingConfig>,
    pub charts: Vec<ExpenseChartRow>,
    pub accounts: Vec<ExpenseAccountRow>,
    pub expected_sales_defaults: Option<SalesDefaultsIdentity>,
    pub approved_sales_defaults: Option<ApprovedDefaultsRow>,
    pub unavailable_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseMappingOutcome {
    pub id: String,
    pub status: String,
    pub version: i64,
}

const SETTINGS_ROW_SQL: &str =
    "SELECT to_jsonb(s)::text FROM commerce_settings s WHERE s.company_id=$1";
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
const INVENTORY_STATE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM inventory_counts WHERE company_id=$1 AND status='posted') economics,COALESCE((SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM inventory_counts c WHERE c.company_id=$2),'[]'::jsonb)::text image";
const PRODUCTION_STATE_SQL: &str = "WITH scope AS(SELECT $1::text company_id),orders AS MATERIALIZED(SELECT o.* FROM manufacturing_orders o,scope WHERE o.company_id=scope.company_id),postings AS MATERIALIZED(SELECT p.* FROM manufacturing_order_postings p,scope WHERE p.company_id=scope.company_id),movements AS MATERIALIZED(SELECT m.* FROM manufacturing_cost_movements m,scope WHERE m.company_id=scope.company_id)\n SELECT EXISTS(SELECT 1 FROM postings) OR EXISTS(SELECT 1 FROM movements) OR EXISTS(SELECT 1 FROM orders WHERE material_cost_minor<>0 OR labor_cost_minor<>0 OR overhead_cost_minor<>0 OR reported_output_milli<>0 OR reported_scrap_milli<>0) economics,\n jsonb_build_array((SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM postings p),(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM movements m))::text economic_image,\n jsonb_build_array((SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM postings p),(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM movements m),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM manufacturing_accounting_profiles p,scope WHERE p.company_id=scope.company_id))::text image";
const PEOPLE_STATE_SQL: &str = r#"WITH scope AS(SELECT $1::text company_id),claims AS MATERIALIZED(SELECT e.* FROM finance_expenses e,scope WHERE e.company_id=scope.company_id),payments AS MATERIALIZED(SELECT p.* FROM expense_payment_drafts p,scope WHERE p.company_id=scope.company_id)
 SELECT EXISTS(SELECT 1 FROM claims WHERE invoice_id IS NOT NULL OR journal_id IS NOT NULL OR reversal_journal_id IS NOT NULL OR status IN('posted','paid')) OR EXISTS(SELECT 1 FROM payments WHERE payment_id IS NOT NULL OR status='confirmed') economics,
 jsonb_build_array((SELECT jsonb_agg(to_jsonb(e) ORDER BY e.id) FROM claims e),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM payments p))::text image"#;
const FINANCE_EXPENSE_STATE_SQL: &str = r#"WITH scope AS(SELECT $1::text company_id),claims AS MATERIALIZED(SELECT e.* FROM (SELECT id,company_id,invoice_id,journal_id,reversal_journal_id FROM finance_expenses) e,scope WHERE e.company_id=scope.company_id),invoices AS MATERIALIZED(SELECT i.* FROM finance_invoices i,scope WHERE i.company_id=scope.company_id AND (i.source_type='expense_claim' OR EXISTS(SELECT 1 FROM claims e WHERE e.invoice_id=i.id))),primary_journals AS MATERIALIZED(SELECT j.* FROM finance_journals j,scope WHERE j.company_id=scope.company_id AND (j.source_type IN('expense_claim','expense_claim_reversal') OR EXISTS(SELECT 1 FROM claims e WHERE e.journal_id=j.id OR e.reversal_journal_id=j.id) OR EXISTS(SELECT 1 FROM invoices i WHERE i.journal_id=j.id))),books AS MATERIALIZED(SELECT b.* FROM finance_book_postings b JOIN primary_journals j ON j.id=b.primary_journal_id,scope WHERE b.company_id=scope.company_id),journals AS MATERIALIZED(SELECT j.* FROM finance_journals j,scope WHERE j.company_id=scope.company_id AND (EXISTS(SELECT 1 FROM primary_journals p WHERE p.id=j.id) OR EXISTS(SELECT 1 FROM books b WHERE b.secondary_journal_id=j.id)))
  SELECT EXISTS(SELECT 1 FROM invoices WHERE journal_id IS NOT NULL OR status NOT IN('draft','void')) OR EXISTS(SELECT 1 FROM primary_journals WHERE status IN('posted','reversed')) economics,jsonb_build_array((SELECT jsonb_agg(to_jsonb(i) ORDER BY i.id) FROM invoices i),(SELECT jsonb_agg(to_jsonb(j) ORDER BY j.id) FROM journals j),(SELECT jsonb_agg(to_jsonb(b) ORDER BY b.primary_journal_id,b.secondary_journal_id) FROM books b),(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.journal_id,l.id) FROM finance_journal_lines l JOIN journals j ON j.id=l.journal_id))::text image"#;
const CHARTS_SQL: &str = "SELECT c.id,c.name,c.base_currency,c.status,to_jsonb(c)::text source FROM finance_charts c WHERE c.company_id=$1 ORDER BY c.id";
const ACCOUNTS_SQL: &str = "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.currency,a.control_kind,a.status,to_jsonb(a)::text source FROM finance_accounts a WHERE a.company_id=$1 ORDER BY a.id";
const APPROVED_DEFAULTS_SQL: &str = "SELECT d.id,d.version,d.status,d.chart_id,d.currency,d.receivable_account_id,d.revenue_account_id,d.tax_account_id,to_jsonb(d)::text source FROM finance_sales_defaults d WHERE d.company_id=$1 ORDER BY d.id";
const SETTINGS_IMAGE_SQL: &str = "SELECT 'settings' kind,to_jsonb(s)::text source FROM company_money_settings s WHERE s.company_id=$1 UNION ALL SELECT 'scale:'||s.currency,to_jsonb(s)::text FROM company_currency_scales s WHERE s.company_id=$2 UNION ALL SELECT 'rate:'||r.id,to_jsonb(r)::text FROM company_fx_rates r WHERE r.company_id=$3 ORDER BY kind";
const EFFECTIVE_SQL: &str = "SELECT s.*,c.base_currency,d.id approved_sales_defaults_id,COALESCE(d.receivable_account_id,s.receivable_account_id) receivable_account_id,COALESCE(d.revenue_account_id,s.revenue_account_id) revenue_account_id,CASE WHEN d.id IS NOT NULL THEN d.tax_account_id ELSE s.output_tax_account_id END output_tax_account_id FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) s JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id AND c.status='active' LEFT JOIN finance_sales_defaults d ON d.company_id=s.company_id AND d.chart_id=s.chart_id AND d.currency=s.currency AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) WHERE s.company_id=$1";
const SALES_DEFAULTS_SQL: &str = "SELECT d.company_id,d.chart_id,d.currency,c.base_currency,d.id approved_sales_defaults_id,d.receivable_account_id,d.revenue_account_id,d.tax_account_id output_tax_account_id,NULL::text inventory_account_id,NULL::text cogs_account_id,NULL::text clearing_account_id,NULL::text payable_account_id,NULL::text input_tax_account_id,NULL::text cash_account_id FROM finance_sales_defaults d JOIN finance_charts c ON c.id=d.chart_id AND c.company_id=d.company_id AND c.status='active' WHERE d.company_id=$1 AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) ORDER BY d.created_at DESC,d.id LIMIT 1";
const SALES_HISTORY_SQL: &str = "WITH scope AS(SELECT $1::text company_id),fulfillments AS MATERIALIZED(SELECT actual.* FROM (SELECT f.id,f.invoice_id,o.company_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE o.kind='sales') actual WHERE actual.company_id=(SELECT company_id FROM scope)),invoices AS MATERIALIZED(SELECT invoice.* FROM finance_invoices invoice WHERE invoice.company_id=(SELECT company_id FROM scope) AND (EXISTS(SELECT 1 FROM fulfillments f WHERE f.invoice_id=invoice.id) OR invoice.source_type='commerce_fulfillment' AND EXISTS(SELECT 1 FROM fulfillments f WHERE f.id=invoice.source_id))),payments AS MATERIALIZED(SELECT p.* FROM finance_payments p WHERE p.company_id=(SELECT company_id FROM scope) AND EXISTS(SELECT 1 FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id WHERE a.payment_id=p.id AND a.company_id=p.company_id)),reversals AS MATERIALIZED(SELECT r.* FROM finance_payment_reversals r JOIN payments p ON p.id=r.payment_id),primary_journals AS MATERIALIZED(SELECT journal_id id FROM invoices WHERE journal_id IS NOT NULL UNION SELECT journal_id FROM payments WHERE journal_id IS NOT NULL UNION SELECT fx_journal_id FROM payments WHERE fx_journal_id IS NOT NULL UNION SELECT reversal_journal_id FROM reversals UNION SELECT fx_reversal_journal_id FROM reversals WHERE fx_reversal_journal_id IS NOT NULL),journals AS MATERIALIZED(SELECT id FROM primary_journals UNION SELECT b.secondary_journal_id FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id=(SELECT company_id FROM scope))\n SELECT 'invoice:'||i.id kind,to_jsonb(i)::text source FROM invoices i\n UNION ALL SELECT 'invoice-line:'||l.id,to_jsonb(l)::text FROM finance_invoice_line_versions l JOIN invoices i ON i.id=l.invoice_id AND i.company_id=l.company_id\n UNION ALL SELECT 'allocation:'||a.id,to_jsonb(a)::text FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id AND i.company_id=a.company_id\n UNION ALL SELECT 'payment:'||p.id,to_jsonb(p)::text FROM payments p\n UNION ALL SELECT 'reversal:'||r.id,to_jsonb(r)::text FROM reversals r\n UNION ALL SELECT 'receipt:'||r.id,to_jsonb(r)::text FROM finance_customer_receipts r JOIN payments p ON p.id=r.payment_id AND p.company_id=r.company_id\n UNION ALL SELECT 'journal:'||j.id,to_jsonb(j)::text FROM finance_journals j JOIN journals actual ON actual.id=j.id WHERE j.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'capture:'||c.id,to_jsonb(c)::text FROM finance_financial_events c JOIN journals actual ON actual.id=c.journal_id WHERE c.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'book:'||b.secondary_journal_id,to_jsonb(b)::text FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'line:'||l.id,to_jsonb(l)::text FROM finance_journal_lines l JOIN journals actual ON actual.id=l.journal_id\n UNION ALL SELECT 'money:'||m.source_type||':'||m.source_id||':'||m.amount_kind,to_jsonb(m)::text FROM money_transaction_snapshots m WHERE m.company_id=(SELECT company_id FROM scope) AND (m.source_id IN(SELECT id FROM invoices) OR m.source_id IN(SELECT id FROM payments) OR m.source_id IN(SELECT id FROM journals))\n UNION ALL SELECT 'integrity',jsonb_build_object(\n 'fulfillmentInvoice',EXISTS(SELECT 1 FROM fulfillments f WHERE f.invoice_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_invoices i WHERE i.id=f.invoice_id AND i.company_id=f.company_id AND i.kind='receivable')),\n 'invoiceLink',EXISTS(SELECT 1 FROM invoices i JOIN fulfillments f ON i.source_type='commerce_fulfillment' AND i.source_id=f.id WHERE f.invoice_id IS DISTINCT FROM i.id),\n 'invoiceJournal',EXISTS(SELECT 1 FROM invoices i WHERE i.journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=i.journal_id AND j.company_id=i.company_id)),\n 'invoiceLine',EXISTS(SELECT 1 FROM finance_invoice_line_versions l JOIN invoices i ON i.id=l.invoice_id WHERE l.company_id<>i.company_id),\n 'allocation',EXISTS(SELECT 1 FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id LEFT JOIN finance_payments p ON p.id=a.payment_id WHERE a.company_id<>i.company_id OR p.company_id IS DISTINCT FROM i.company_id),\n 'paymentJournal',EXISTS(SELECT 1 FROM payments p WHERE p.journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.journal_id AND j.company_id=p.company_id) OR p.fx_journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.fx_journal_id AND j.company_id=p.company_id)),\n 'reversalJournal',EXISTS(SELECT 1 FROM reversals r JOIN payments p ON p.id=r.payment_id WHERE NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.reversal_journal_id AND j.company_id=p.company_id) OR r.fx_reversal_journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.fx_reversal_journal_id AND j.company_id=p.company_id)),\n 'book',EXISTS(SELECT 1 FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id<>(SELECT company_id FROM scope) OR NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=b.secondary_journal_id AND j.company_id=b.company_id)),\n 'capture',EXISTS(SELECT 1 FROM finance_financial_events c JOIN journals actual ON actual.id=c.journal_id WHERE c.company_id<>(SELECT company_id FROM scope)))::text\n ORDER BY kind,source";
const RECEIPT_SQL: &str = "SELECT to_jsonb(r)::text FROM command_receipts r WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND record_id=$4 AND authority_json::jsonb->>'companyId'=$4";

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_EXPENSE_POSTING_SETUP_UNAVAILABLE",
        "The Commerce expense posting setup is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn changed() -> Error {
    conflict(
        "EXPENSE_POSTING_SOURCE_CHANGED",
        "The original Company mapping, economic history, Finance references or approved Sales defaults changed.",
    )
}

fn accounts_invalid() -> Error {
    invalid(
        "COMMERCE_POSTING_ACCOUNTS_INVALID",
        "Every selected posting role must use an active Company account in the selected chart with its original category, control and currency meaning.",
    )
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCE_EXPENSE_SETUP_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("COMMERCE_EXPENSE_SETUP_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn opt_str(value: &Option<String>) -> String {
    value
        .as_deref()
        .map_or_else(|| "null".to_owned(), json_str)
}

fn sha256_hex(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn text(row: &sqlx::postgres::PgRow, key: &str) -> Result<String, Error> {
    row.try_get::<String, _>(key).map_err(|_| unavailable())
}

fn opt_text(row: &sqlx::postgres::PgRow, key: &str) -> Result<Option<String>, Error> {
    row.try_get::<Option<String>, _>(key)
        .map_err(|_| unavailable())
}

fn flag(row: &sqlx::postgres::PgRow, key: &str) -> Result<bool, Error> {
    row.try_get::<bool, _>(key).map_err(|_| unavailable())
}

fn strings_array(values: &[String]) -> String {
    let parts: Vec<String> = values.iter().map(|v| json_str(v)).collect();
    format!("[{}]", parts.join(","))
}

fn kind_source_array(rows: &[(String, String)]) -> String {
    let parts: Vec<String> = rows
        .iter()
        .map(|(kind, source)| format!("{{\"kind\":{},\"source\":{}}}", json_str(kind), json_str(source)))
        .collect();
    format!("[{}]", parts.join(","))
}

fn expected_json(expected: &Option<SalesDefaultsIdentity>) -> String {
    match expected {
        Some(identity) => format!(
            "{{\"id\":{},\"version\":{}}}",
            json_str(&identity.id),
            identity.version
        ),
        None => "null".to_owned(),
    }
}

fn service_json(service: &Option<ServiceFields>) -> String {
    match service {
        Some(fields) => format!(
            "{{\"chart_id\":{},\"currency\":{},\"receivable_account_id\":{},\"revenue_account_id\":{},\"output_tax_account_id\":{}}}",
            opt_str(&fields.chart_id),
            opt_str(&fields.currency),
            opt_str(&fields.receivable_account_id),
            opt_str(&fields.revenue_account_id),
            opt_str(&fields.output_tax_account_id),
        ),
        None => "null".to_owned(),
    }
}

async fn lock_sql(c: &mut PgConnection, sql: &str) -> Result<(), Error> {
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

pub async fn expense_source_locks(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    lock_sql(
        c,
        "LOCK TABLE commerce_settings,commerce_orders,commerce_order_lines,commerce_fulfillments,commerce_fulfillment_lines,commerce_goods_valuations,commerce_stock_moves,commerce_stock,commerce_warehouses,commerce_products IN SHARE MODE",
    )
    .await?;
    lock_sql(
        c,
        "LOCK TABLE inventory_counts,inventory_ledger,inventory_lot_balances IN SHARE MODE",
    )
    .await?;
    lock_sql(
        c,
        "LOCK TABLE planning_scenarios,planning_recommendations,planning_scenario_events,planning_resource_allocations,production_resources,production_resource_calendar IN SHARE MODE",
    )
    .await?;
    lock_sql(
        c,
        "LOCK TABLE commerce_warehouses,commerce_products IN SHARE MODE",
    )
    .await?;
    lock_sql(
        c,
        "LOCK TABLE manufacturing_specifications,manufacturing_specification_lines,manufacturing_specification_operations,manufacturing_orders,manufacturing_order_events,manufacturing_accounting_profiles,manufacturing_order_postings,manufacturing_cost_movements IN SHARE MODE",
    )
    .await?;
    lock_sql(
        c,
        "LOCK TABLE finance_expenses,expense_payment_drafts IN SHARE MODE",
    )
    .await?;
    lock_sql(
        c,
        "LOCK TABLE finance_charts,finance_accounts,finance_sales_defaults,finance_periods,finance_book_postings,finance_invoices,finance_invoice_line_versions,finance_allocations,finance_payments,finance_payment_reversals,finance_customer_receipts,finance_journals,finance_journal_lines,finance_financial_events,company_money_settings,company_currency_scales,company_fx_rates,money_transaction_snapshots IN SHARE MODE",
    )
    .await
}

pub async fn expense_source_write_locks(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    lock_sql(
        c,
        "LOCK TABLE command_receipts,commerce_settings IN SHARE ROW EXCLUSIVE MODE",
    )
    .await?;
    expense_source_locks(c).await
}

struct Documents {
    history: bool,
    goods: bool,
    image: String,
}

async fn read_documents(c: &mut PgConnection, company_id: &str) -> Result<Documents, Error> {
    let row = sqlx::query(DOCUMENT_STATE_SQL)
        .bind(company_id)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(Documents {
        history: flag(&row, "history")?,
        goods: flag(&row, "goods")?,
        image: text(&row, "image")?,
    })
}

async fn read_inventory(c: &mut PgConnection, company_id: &str) -> Result<(bool, String), Error> {
    let row = sqlx::query(INVENTORY_STATE_SQL)
        .bind(company_id)
        .bind(company_id)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok((flag(&row, "economics")?, text(&row, "image")?))
}

async fn read_production(c: &mut PgConnection, company_id: &str) -> Result<(bool, String), Error> {
    let row = sqlx::query(PRODUCTION_STATE_SQL)
        .bind(company_id)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok((flag(&row, "economics")?, text(&row, "image")?))
}

async fn read_people(c: &mut PgConnection, company_id: &str) -> Result<(bool, String), Error> {
    let row = sqlx::query(PEOPLE_STATE_SQL)
        .bind(company_id)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok((flag(&row, "economics")?, text(&row, "image")?))
}

async fn read_settings_row(c: &mut PgConnection, company_id: &str) -> Result<Option<Value>, Error> {
    let row: Option<String> = sqlx::query_scalar(SETTINGS_ROW_SQL)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    match row {
        Some(text) => Ok(serde_json::from_str(&text).ok()),
        None => Ok(None),
    }
}

fn row_text(row: &Value, column: &str) -> String {
    match row.get(column) {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Null) | None => "null".to_owned(),
        Some(other) => other.to_string(),
    }
}

fn config_from_row(row: &Value) -> ExpenseMappingConfig {
    ExpenseMappingConfig {
        chart_id: row_text(row, "chart_id"),
        currency: row_text(row, "currency"),
        receivable_account_id: row_text(row, "receivable_account_id"),
        payable_account_id: row_text(row, "payable_account_id"),
        revenue_account_id: row_text(row, "revenue_account_id"),
        inventory_account_id: row_text(row, "inventory_account_id"),
        clearing_account_id: row_text(row, "clearing_account_id"),
        cogs_account_id: row_text(row, "cogs_account_id"),
        input_tax_account_id: row_text(row, "input_tax_account_id"),
        output_tax_account_id: row_text(row, "output_tax_account_id"),
        cash_account_id: row_text(row, "cash_account_id"),
    }
}

pub async fn expense_finance_state(
    c: &mut PgConnection,
    company_id: &str,
) -> Result<ExpenseFinanceState, Error> {
    let mut charts = Vec::new();
    let mut chart_sources = Vec::new();
    for row in sqlx::query(CHARTS_SQL)
        .bind(company_id)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
    {
        chart_sources.push(text(&row, "source")?);
        charts.push(ExpenseChartRow {
            id: text(&row, "id")?,
            name: text(&row, "name")?,
            base_currency: text(&row, "base_currency")?,
            status: text(&row, "status")?,
        });
    }
    let mut accounts = Vec::new();
    let mut account_sources = Vec::new();
    for row in sqlx::query(ACCOUNTS_SQL)
        .bind(company_id)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
    {
        account_sources.push(text(&row, "source")?);
        accounts.push(ExpenseAccountRow {
            id: text(&row, "id")?,
            chart_id: text(&row, "chart_id")?,
            code: text(&row, "code")?,
            name: text(&row, "name")?,
            category: text(&row, "category")?,
            currency: opt_text(&row, "currency")?,
            control_kind: text(&row, "control_kind")?,
            status: text(&row, "status")?,
        });
    }
    let references_image = format!(
        "[{},{}]",
        strings_array(&chart_sources),
        strings_array(&account_sources)
    );
    let mut editions = Vec::new();
    let mut edition_sources = Vec::new();
    for row in sqlx::query(APPROVED_DEFAULTS_SQL)
        .bind(company_id)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
    {
        edition_sources.push(text(&row, "source")?);
        editions.push(ApprovedDefaultsRow {
            id: text(&row, "id")?,
            version: row
                .try_get::<i64, _>("version")
                .map_err(|_| unavailable())?,
            status: text(&row, "status")?,
            chart_id: text(&row, "chart_id")?,
            currency: text(&row, "currency")?,
            receivable_account_id: text(&row, "receivable_account_id")?,
            revenue_account_id: text(&row, "revenue_account_id")?,
            tax_account_id: opt_text(&row, "tax_account_id")?,
        });
    }
    let effective = sqlx::query(EFFECTIVE_SQL)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let effective_row = match effective {
        Some(row) => Some(row),
        None => sqlx::query(SALES_DEFAULTS_SQL)
            .bind(company_id)
            .fetch_optional(&mut *c)
            .await
            .map_err(|_| unavailable())?,
    };
    let (service, approved_id) = match &effective_row {
        Some(row) => (
            Some(ServiceFields {
                chart_id: opt_text(row, "chart_id")?,
                currency: opt_text(row, "currency")?,
                receivable_account_id: opt_text(row, "receivable_account_id")?,
                revenue_account_id: opt_text(row, "revenue_account_id")?,
                output_tax_account_id: opt_text(row, "output_tax_account_id")?,
            }),
            opt_text(row, "approved_sales_defaults_id")?,
        ),
        None => (None, None),
    };
    let defaults = editions
        .iter()
        .find(|edition| {
            edition.status == "approved" && Some(edition.id.clone()) == approved_id
        })
        .cloned();
    let expected_sales_defaults = defaults.as_ref().map(|edition| SalesDefaultsIdentity {
        id: edition.id.clone(),
        version: edition.version,
    });
    let defaults_blocked = defaults.is_none()
        && editions.iter().any(|edition| edition.status == "approved");
    let mut money = Vec::new();
    for row in sqlx::query(SETTINGS_IMAGE_SQL)
        .bind(company_id)
        .bind(company_id)
        .bind(company_id)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
    {
        money.push((text(&row, "kind")?, text(&row, "source")?));
    }
    let mut history_rows = Vec::new();
    for row in sqlx::query(SALES_HISTORY_SQL)
        .bind(company_id)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?
    {
        history_rows.push((text(&row, "kind")?, text(&row, "source")?));
    }
    let history_invalid = history_rows.iter().any(|(kind, source)| {
        kind == "integrity"
            && serde_json::from_str::<Value>(source)
                .ok()
                .and_then(|value| value.as_object().cloned())
                .is_some_and(|fields| fields.values().any(|v| *v == Value::Bool(true)))
    });
    let expense_row = sqlx::query(FINANCE_EXPENSE_STATE_SQL)
        .bind(company_id)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let expense_economics = flag(&expense_row, "economics")?;
    let retained_expense_image = text(&expense_row, "image")?;
    let retained_financial_image = format!(
        "[{},{}]",
        strings_array(&edition_sources),
        kind_source_array(&history_rows)
    );
    let original_image = format!(
        "[{},{},{},{}]",
        json_str(&references_image),
        strings_array(&edition_sources),
        kind_source_array(&money),
        kind_source_array(&history_rows)
    );
    let image = format!(
        "[{},{},{}]",
        json_str(&original_image),
        expected_json(&expected_sales_defaults),
        json_str(&retained_expense_image)
    );
    Ok(ExpenseFinanceState {
        charts,
        accounts,
        defaults,
        expected_sales_defaults,
        service,
        defaults_blocked,
        history_invalid,
        expense_economics,
        image,
        retained_financial_image,
        retained_expense_image,
    })
}

async fn require_money_scale(
    c: &mut PgConnection,
    company_id: &str,
    currency: &str,
) -> Result<(), Error> {
    let configured: Option<i64> = sqlx::query_scalar(
        "SELECT scale FROM company_currency_scales WHERE company_id=$1 AND currency=$2",
    )
    .bind(company_id)
    .bind(currency)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    let catalogue: Value = serde_json::from_str(include_str!(
        "../../../../../platform/catalogue/src/iso-4217-current.json"
    ))
    .map_err(|_| unavailable())?;
    let entry = catalogue
        .get("currencies")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("code").and_then(Value::as_str) == Some(currency))
        });
    let iso = entry
        .and_then(|row| row.get("scale"))
        .and_then(Value::as_i64);
    let scale = match entry {
        None => None,
        Some(_) => match (iso, configured) {
            (Some(value), _) => Some(value),
            (None, Some(value)) => Some(value),
            (None, None) => None,
        },
    };
    match scale {
        None => Err(invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Configure the currency's minor units.",
        )),
        Some(value) if value != 2 => Err(invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        )),
        Some(_) => Ok(()),
    }
}

async fn validate_references(
    c: &mut PgConnection,
    company_id: &str,
    finance: &ExpenseFinanceState,
    config: &ExpenseMappingConfig,
) -> Result<(), Error> {
    let chart = finance
        .charts
        .iter()
        .find(|row| row.id == config.chart_id && row.status == "active");
    let Some(chart) = chart else {
        return Err(invalid(
            "COMMERCE_POSTING_ACCOUNTS_INVALID",
            "Choose an active chart belonging to this Company.",
        ));
    };
    let rules: [(&str, &str); 9] = [
        (&config.receivable_account_id, "asset"),
        (&config.payable_account_id, "liability"),
        (&config.revenue_account_id, "revenue"),
        (&config.inventory_account_id, "asset"),
        (&config.clearing_account_id, "liability"),
        (&config.cogs_account_id, "expense"),
        (&config.input_tax_account_id, "asset"),
        (&config.output_tax_account_id, "liability"),
        (&config.cash_account_id, "asset"),
    ];
    let controls: [&str; 9] = [
        "receivable", "payable", "none", "none", "none", "none", "none", "none", "bank",
    ];
    for ((account_id, category), control) in rules.into_iter().zip(controls) {
        let account = finance.accounts.iter().find(|row| row.id == *account_id);
        let valid = account.is_some_and(|row| {
            row.status == "active"
                && row.chart_id == chart.id
                && row.category == category
                && row.control_kind == control
                && row.currency.as_deref().is_some_and(|currency| {
                    currency == config.currency || currency == chart.base_currency
                })
        });
        if !valid {
            return Err(accounts_invalid());
        }
    }
    require_money_scale(c, company_id, &config.currency).await?;
    require_money_scale(c, company_id, &chart.base_currency).await
}

fn is_invalid(error: &Error) -> bool {
    matches!(
        error,
        PgTransactionError::Business(error) if error.kind == FailureKind::InvalidInput
    )
}

pub async fn expense_prerequisite_source(
    c: &mut PgConnection,
    company_id: &str,
) -> Result<ExpenseSourceState, Error> {
    let raw = read_settings_row(c, company_id).await?;
    let documents = read_documents(c, company_id).await?;
    let (inventory_economics, inventory_image) = read_inventory(c, company_id).await?;
    let (production_economics, production_image) = read_production(c, company_id).await?;
    let (expense_economics, expense_image) = read_people(c, company_id).await?;
    let finance = expense_finance_state(c, company_id).await?;
    let mapping = raw.as_ref().map(config_from_row);
    let mapping_valid = match &mapping {
        Some(config) => match validate_references(c, company_id, &finance, config).await {
            Ok(()) => true,
            Err(error) if is_invalid(&error) => false,
            Err(error) => return Err(error),
        },
        None => true,
    };
    let history = documents.goods
        || inventory_economics
        || production_economics
        || expense_economics
        || finance.expense_economics
        || finance.history_invalid;
    let defaults_required = finance.defaults_blocked
        || (documents.history && finance.defaults.is_none());
    let raw_json = match &raw {
        Some(value) => value.to_string(),
        None => "null".to_owned(),
    };
    let image = format!(
        "[{},{},{},{},{},{},{},{},{},{},{},{}]",
        raw_json,
        json_str(&documents.image),
        json_str(&inventory_image),
        json_str(&production_image),
        json_str(&expense_image),
        json_str(&finance.retained_financial_image),
        json_str(&finance.retained_expense_image),
        expected_json(&finance.expected_sales_defaults),
        service_json(&finance.service),
        finance.defaults_blocked,
        finance.history_invalid,
        finance.expense_economics,
    );
    Ok(ExpenseSourceState {
        configured: mapping.is_some(),
        mapping_valid,
        chart_id: mapping
            .as_ref()
            .map(|config| config.chart_id.clone())
            .or_else(|| {
                finance
                    .defaults
                    .as_ref()
                    .map(|defaults| defaults.chart_id.clone())
            }),
        currency: mapping
            .as_ref()
            .map(|config| config.currency.clone())
            .or_else(|| {
                finance
                    .defaults
                    .as_ref()
                    .map(|defaults| defaults.currency.clone())
            }),
        defaults_json: expected_json(&finance.expected_sales_defaults),
        history,
        defaults_required,
        image,
    })
}

struct MappingState {
    mapping: Option<Value>,
    documents: Documents,
    history: bool,
    image: String,
}

async fn read_mapping_state(
    c: &mut PgConnection,
    company_id: &str,
) -> Result<MappingState, Error> {
    let mapping = read_settings_row(c, company_id).await?;
    let documents = read_documents(c, company_id).await?;
    let (inventory_economics, inventory_image) = read_inventory(c, company_id).await?;
    let (production_economics, production_image) = read_production(c, company_id).await?;
    let (expense_economics, expense_image) = read_people(c, company_id).await?;
    let history = documents.goods
        || inventory_economics
        || production_economics
        || expense_economics;
    let image = format!(
        "[{},{},{},{}]",
        json_str(&documents.image),
        json_str(&inventory_image),
        json_str(&production_image),
        json_str(&expense_image)
    );
    Ok(MappingState {
        mapping,
        documents,
        history,
        image,
    })
}

fn mapping_state_json(state: &MappingState) -> String {
    let mapping_json = match &state.mapping {
        Some(value) => value.to_string(),
        None => "null".to_owned(),
    };
    format!(
        "{{\"mapping\":{},\"documents\":{{\"history\":{},\"goods\":{},\"image\":{}}},\"history\":{},\"image\":{}}}",
        mapping_json,
        state.documents.history,
        state.documents.goods,
        json_str(&state.documents.image),
        state.history,
        json_str(&state.image),
    )
}

fn context_key(identity: &str, state: &MappingState, finance: &ExpenseFinanceState) -> String {
    sha256_hex(&format!(
        "[{},{},{},{}]",
        json_str(identity),
        mapping_state_json(state),
        json_str(&finance.image),
        service_json(&finance.service),
    ))
}

pub async fn expense_mapping_snapshot(
    c: &mut PgConnection,
    company_id: &str,
    identity: &str,
    can_write: bool,
    new_work: bool,
) -> Result<ExpenseMappingSnapshot, Error> {
    serializable(c).await?;
    expense_source_locks(c).await?;
    let before = read_mapping_state(c, company_id).await?;
    let finance = expense_finance_state(c, company_id).await?;
    let mapping = before.mapping.as_ref().map(config_from_row);
    let mapping_valid = match &mapping {
        Some(config) => match validate_references(c, company_id, &finance, config).await {
            Ok(()) => true,
            Err(error) if is_invalid(&error) => false,
            Err(error) => return Err(error),
        },
        None => true,
    };
    let history = before.history || finance.expense_economics || finance.history_invalid;
    let defaults_required =
        finance.defaults_blocked || (before.documents.history && finance.defaults.is_none());
    let key = context_key(identity, &before, &finance);
    let after = read_mapping_state(c, company_id).await?;
    let final_finance = expense_finance_state(c, company_id).await?;
    if mapping_state_json(&before) != mapping_state_json(&after)
        || finance.image != final_finance.image
        || service_json(&finance.service) != service_json(&final_finance.service)
    {
        return Err(changed());
    }
    let configured = mapping.is_some();
    Ok(ExpenseMappingSnapshot {
        configured,
        version: if configured { 1 } else { 0 },
        can_configure: !configured
            && !history
            && !defaults_required
            && can_write
            && new_work,
        context_key: key,
        configuration: mapping,
        charts: finance
            .charts
            .into_iter()
            .filter(|row| row.status == "active")
            .collect(),
        accounts: finance
            .accounts
            .into_iter()
            .filter(|row| row.status == "active" && row.currency.is_some())
            .collect(),
        expected_sales_defaults: finance.expected_sales_defaults.clone(),
        approved_sales_defaults: finance.defaults.clone(),
        unavailable_reason: if configured && !mapping_valid {
            Some("invalid-existing-mapping".to_owned())
        } else if !configured && history {
            Some("history-requires-review".to_owned())
        } else if !configured && defaults_required {
            Some("sales-defaults-required".to_owned())
        } else {
            None
        },
    })
}

fn canonical_input(input: &ExpenseMappingInput) -> String {
    let mut map = serde_json::Map::new();
    map.insert("expectedVersion".into(), serde_json::json!(0));
    map.insert("contextKey".into(), serde_json::json!(input.context_key));
    map.insert("chartId".into(), serde_json::json!(input.config.chart_id));
    map.insert("currency".into(), serde_json::json!(input.config.currency));
    map.insert("reason".into(), serde_json::json!(input.reason));
    map.insert(
        "receivableAccountId".into(),
        serde_json::json!(input.config.receivable_account_id),
    );
    map.insert(
        "payableAccountId".into(),
        serde_json::json!(input.config.payable_account_id),
    );
    map.insert(
        "revenueAccountId".into(),
        serde_json::json!(input.config.revenue_account_id),
    );
    map.insert(
        "inventoryAccountId".into(),
        serde_json::json!(input.config.inventory_account_id),
    );
    map.insert(
        "clearingAccountId".into(),
        serde_json::json!(input.config.clearing_account_id),
    );
    map.insert("cogsAccountId".into(), serde_json::json!(input.config.cogs_account_id));
    map.insert(
        "inputTaxAccountId".into(),
        serde_json::json!(input.config.input_tax_account_id),
    );
    map.insert(
        "outputTaxAccountId".into(),
        serde_json::json!(input.config.output_tax_account_id),
    );
    map.insert("cashAccountId".into(), serde_json::json!(input.config.cash_account_id));
    match &input.expected_sales_defaults {
        None => {}
        Some(None) => {
            map.insert("expectedSalesDefaults".into(), serde_json::Value::Null);
        }
        Some(Some(identity)) => {
            map.insert(
                "expectedSalesDefaults".into(),
                serde_json::json!({"id": identity.id, "version": identity.version}),
            );
        }
    }
    Value::Object(map).to_string()
}

pub const EXPENSE_MAPPING_OPERATION: &str = "commerce.expense-posting-setup.initialize";

async fn read_receipt(
    c: &mut PgConnection,
    key: &str,
    actor_id: &str,
    company_id: &str,
) -> Result<Option<Value>, Error> {
    let text: Option<String> = sqlx::query_scalar(RECEIPT_SQL)
        .bind(key)
        .bind(EXPENSE_MAPPING_OPERATION)
        .bind(actor_id)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    match text {
        Some(value) => Ok(serde_json::from_str(&value).ok()),
        None => Ok(None),
    }
}

pub async fn expense_receipt_exists(
    c: &mut PgConnection,
    key: &str,
    actor_id: &str,
    company_id: &str,
) -> Result<bool, Error> {
    Ok(read_receipt(c, key, actor_id, company_id).await?.is_some())
}

fn mapping_matches(row: &Value, input: &ExpenseMappingInput, company_id: &str) -> bool {
    row.get("company_id").and_then(Value::as_str) == Some(company_id)
        && row_text(row, "chart_id") == input.config.chart_id
        && row_text(row, "currency") == input.config.currency
        && row_text(row, "receivable_account_id") == input.config.receivable_account_id
        && row_text(row, "payable_account_id") == input.config.payable_account_id
        && row_text(row, "revenue_account_id") == input.config.revenue_account_id
        && row_text(row, "inventory_account_id") == input.config.inventory_account_id
        && row_text(row, "clearing_account_id") == input.config.clearing_account_id
        && row_text(row, "cogs_account_id") == input.config.cogs_account_id
        && row_text(row, "input_tax_account_id") == input.config.input_tax_account_id
        && row_text(row, "output_tax_account_id") == input.config.output_tax_account_id
        && row_text(row, "cash_account_id") == input.config.cash_account_id
}

fn defaults_match(
    defaults: &Option<ApprovedDefaultsRow>,
    config: &ExpenseMappingConfig,
) -> bool {
    match defaults {
        None => true,
        Some(row) => {
            row.chart_id == config.chart_id
                && row.currency == config.currency
                && row.receivable_account_id == config.receivable_account_id
                && row.revenue_account_id == config.revenue_account_id
                && (row.tax_account_id.is_none()
                    || row.tax_account_id.as_deref() == Some(config.output_tax_account_id.as_str()))
        }
    }
}

pub async fn initialize_expense_mapping(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    identity: &str,
    key: &str,
    input: &ExpenseMappingInput,
    now: i64,
) -> Result<ExpenseMappingOutcome, Error> {
    serializable(c).await?;
    expense_source_write_locks(c).await?;
    let receipt = read_receipt(c, key, actor_id, company_id).await?;
    let before = read_mapping_state(c, company_id).await?;
    let finance = expense_finance_state(c, company_id).await?;
    let request_hash = sha256_hex(&canonical_input(input));
    let outcome: ExpenseMappingOutcome;
    if let Some(saved) = &receipt {
        let saved_hash = saved.get("request_hash").and_then(Value::as_str);
        let replayed = saved
            .get("result_json")
            .and_then(Value::as_str)
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        let valid = saved_hash == Some(request_hash.as_str())
            && replayed.as_ref().is_some_and(|value| {
                value.get("id").and_then(Value::as_str) == Some(company_id)
                    && value.get("status").and_then(Value::as_str) == Some("configured")
                    && value.get("version").and_then(Value::as_i64) == Some(1)
            })
            && before.mapping.is_some();
        if !valid {
            return Err(changed());
        }
        outcome = ExpenseMappingOutcome {
            id: company_id.to_owned(),
            status: "configured".to_owned(),
            version: 1,
        };
    } else {
        if input.context_key != context_key(identity, &before, &finance) {
            return Err(conflict(
                "EXPENSE_POSTING_CONTEXT_CHANGED",
                "Refresh the original Company mapping, Finance references and approved defaults.",
            ));
        }
        if before.mapping.is_some() {
            return Err(conflict(
                "COMMERCE_POSTING_ALREADY_CONFIGURED",
                "Retain the actual Company mapping; initial Expense setup never overwrites it.",
            ));
        }
        if before.history || finance.expense_economics || finance.history_invalid {
            return Err(conflict(
                "EXPENSE_POSTING_HISTORY_REQUIRES_REVIEW",
                "Reconcile original goods, Stock, production or Expense economic history before initial setup.",
            ));
        }
        validate_references(c, company_id, &finance, &input.config).await?;
        if finance.defaults_blocked
            || (before.documents.history && finance.defaults.is_none())
        {
            return Err(conflict(
                "SALES_DEFAULTS_REQUIRED",
                "Restore or independently approve current Sales defaults before adding posting roles to existing documents.",
            ));
        }
        let expected: Option<SalesDefaultsIdentity> = match &input.expected_sales_defaults {
            None | Some(None) => None,
            Some(Some(identity)) => Some(identity.clone()),
        };
        if expected != finance.expected_sales_defaults {
            return Err(conflict(
                "EXPENSE_POSTING_DEFAULTS_CHANGED",
                "Retain the independently approved Sales chart, currency, receivable, revenue and VAT meaning.",
            ));
        }
        if !defaults_match(&finance.defaults, &input.config) {
            return Err(conflict(
                "EXPENSE_POSTING_DEFAULTS_CHANGED",
                "Retain the independently approved Sales chart, currency, receivable, revenue and VAT meaning.",
            ));
        }
        let inserted = sqlx::query(
            "INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id, \
             payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id, \
             cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT(company_id) DO NOTHING",
        )
        .bind(company_id)
        .bind(&input.config.chart_id)
        .bind(&input.config.currency)
        .bind(&input.config.receivable_account_id)
        .bind(&input.config.payable_account_id)
        .bind(&input.config.revenue_account_id)
        .bind(&input.config.inventory_account_id)
        .bind(&input.config.clearing_account_id)
        .bind(&input.config.cogs_account_id)
        .bind(&input.config.input_tax_account_id)
        .bind(&input.config.output_tax_account_id)
        .bind(&input.config.cash_account_id)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .rows_affected();
        if inserted != 1 {
            return Err(changed());
        }
        outcome = ExpenseMappingOutcome {
            id: company_id.to_owned(),
            status: "configured".to_owned(),
            version: 1,
        };
        let result_json = format!(
            "{{\"id\":{},\"status\":\"configured\",\"version\":1}}",
            json_str(company_id)
        );
        let authority_json = format!("{{\"companyId\":{}}}", json_str(company_id));
        let receipt_rows = sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
        )
        .bind(key)
        .bind(EXPENSE_MAPPING_OPERATION)
        .bind(actor_id)
        .bind(&request_hash)
        .bind(company_id)
        .bind(result_json)
        .bind(authority_json)
        .bind(now)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .rows_affected();
        if receipt_rows != 1 {
            return Err(changed());
        }
    }
    let created = read_mapping_state(c, company_id).await?;
    let created_finance = expense_finance_state(c, company_id).await?;
    if before.image != created.image || finance.image != created_finance.image {
        return Err(changed());
    }
    let mapping_ok = match (&receipt, &created.mapping) {
        (Some(_), Some(_)) => before.mapping == created.mapping,
        (Some(_), None) => false,
        (None, Some(row)) => mapping_matches(row, input, company_id),
        (None, None) => false,
    };
    if !mapping_ok {
        return Err(changed());
    }
    if (receipt.is_some() || finance.defaults.is_some())
        && service_json(&finance.service) != service_json(&created_finance.service)
    {
        return Err(changed());
    }
    let expected_receipt = read_receipt(c, key, actor_id, company_id).await?;
    if expected_receipt.is_none() {
        return Err(changed());
    }
    let final_state = read_mapping_state(c, company_id).await?;
    let final_finance = expense_finance_state(c, company_id).await?;
    if mapping_state_json(&created) != mapping_state_json(&final_state)
        || created_finance.image != final_finance.image
        || service_json(&created_finance.service) != service_json(&final_finance.service)
    {
        return Err(changed());
    }
    Ok(outcome)
}






