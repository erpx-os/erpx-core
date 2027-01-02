use crate::application::posting_setup_family::{
    FamilyCommandRepository, FamilyFuture, FamilySnapshot,
};
use crate::domain::posting_setup_family::{
    FamilyReferences, FamilyState, PostingKind, validate_family_request,
};
use erpx_commerce_server::public::posting_setup::current_mapping;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{Column, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANUFACTURING_POSTING_FAMILY_UNAVAILABLE",
        "The Manufacturing posting setup is unavailable.",
    )
    .into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

pub const RECEIPT_RECORD_SQL: &str = "SELECT record_id FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4";
pub const RECEIPT_ROW_SQL: &str = "SELECT operation,request_hash,result_json FROM command_receipts WHERE command_id=$1 FOR UPDATE";
pub const RECEIPTS_INSERT_SQL: &str = "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING";
pub const AUDIT_INSERT_SQL: &str = "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$9,$4,$7,$8)";
pub const OUTBOX_INSERT_SQL: &str = "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$7,$5,$6)";
pub const CHART_EXISTS_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM finance_charts WHERE company_id=$1 AND name=$2)";
pub const CHART_INSERT_SQL: &str = "INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$7)";
pub const CHART_ROW_SQL: &str =
    "SELECT id,base_currency FROM finance_charts WHERE id=$1 AND company_id=$2 FOR SHARE";
pub const ACCOUNT_EXISTS_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM finance_accounts WHERE chart_id=$1 AND code=$2)";
pub const ACCOUNT_INSERT_SQL: &str = "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,is_control,control_kind,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$11)";
pub const PERIOD_EXISTS_SQL: &str = "SELECT EXISTS(SELECT 1 FROM finance_periods WHERE company_id=$1 AND start_date=$2 AND end_date=$3)";
pub const PERIOD_INSERT_SQL: &str = "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES($1,$2,$3,$4,$5,$6)";
pub const RATE_INSERT_SQL: &str = "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES($1,$2,$3,$4::date,$5::numeric,$6,$7,$8)";
pub const CHARTS_SQL: &str = "SELECT c.id,c.name,c.base_currency,c.status,c.version,to_jsonb(c)::text source FROM finance_charts c WHERE c.company_id=$1 ORDER BY c.id";
pub const ACCOUNTS_SQL: &str = "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.currency,a.control_kind,a.status,a.version,to_jsonb(a)::text source FROM finance_accounts a WHERE a.company_id=$1 ORDER BY a.id";
pub const PERIODS_SQL: &str = "SELECT p.id,p.name,p.start_date::text start_date,p.end_date::text end_date,p.state,p.close_version version,to_jsonb(p)::text source FROM finance_periods p WHERE p.company_id=$1 ORDER BY p.id";
pub const RATES_SQL: &str = "SELECT r.id,r.currency,r.effective_date::text effective_date,r.currency_per_usd::text currency_per_usd,r.confirmed_at,to_jsonb(r)::text source FROM company_fx_rates r WHERE r.company_id=$1 ORDER BY r.id";
pub const MONEY_SQL: &str = "SELECT 'settings' kind,to_jsonb(s)::text source FROM company_money_settings s WHERE s.company_id=$1 UNION ALL SELECT 'scale:'||s.currency kind,to_jsonb(s)::text source FROM company_currency_scales s WHERE s.company_id=$1 ORDER BY kind";
pub const APPROVED_DEFAULTS_SQL: &str = "SELECT d.id,d.version,d.status,d.chart_id,d.currency,d.receivable_account_id,d.revenue_account_id,d.tax_account_id,to_jsonb(d)::text source FROM finance_sales_defaults d WHERE d.company_id=$1 ORDER BY d.id";
pub const DOCUMENT_STATE_SQL: &str = r#"WITH scope AS(SELECT $1::text company_id),warehouses AS MATERIALIZED(SELECT w.id FROM commerce_warehouses w,scope WHERE w.company_id=scope.company_id),orders AS MATERIALIZED(SELECT o.* FROM commerce_orders o,scope WHERE o.company_id=scope.company_id),fulfillments AS MATERIALIZED(SELECT f.* FROM commerce_fulfillments f JOIN orders o ON o.id=f.order_id),lines AS MATERIALIZED(SELECT l.* FROM commerce_order_lines l JOIN orders o ON o.id=l.order_id)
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
pub const PRODUCTION_STATE_SQL: &str = "WITH scope AS(SELECT $1::text company_id),orders AS MATERIALIZED(SELECT o.* FROM manufacturing_orders o,scope WHERE o.company_id=scope.company_id),postings AS MATERIALIZED(SELECT p.* FROM manufacturing_order_postings p,scope WHERE p.company_id=scope.company_id),movements AS MATERIALIZED(SELECT m.* FROM manufacturing_cost_movements m,scope WHERE m.company_id=scope.company_id)\n SELECT EXISTS(SELECT 1 FROM postings) OR EXISTS(SELECT 1 FROM movements) OR EXISTS(SELECT 1 FROM orders WHERE material_cost_minor<>0 OR labor_cost_minor<>0 OR overhead_cost_minor<>0 OR reported_output_milli<>0 OR reported_scrap_milli<>0) economics,\n jsonb_build_array((SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM postings p),(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM movements m))::text economic_image,\n jsonb_build_array((SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM postings p),(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM movements m),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM manufacturing_accounting_profiles p,scope WHERE p.company_id=scope.company_id))::text image";
pub const STOCK_STATE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM inventory_counts WHERE company_id=$1 AND status='posted') economics,COALESCE((SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM inventory_counts c WHERE c.company_id=$2),'[]'::jsonb)::text image";
pub const EFFECTIVE_SQL: &str = "SELECT s.*,c.base_currency,d.id approved_sales_defaults_id,COALESCE(d.receivable_account_id,s.receivable_account_id) receivable_account_id,COALESCE(d.revenue_account_id,s.revenue_account_id) revenue_account_id,CASE WHEN d.id IS NOT NULL THEN d.tax_account_id ELSE s.output_tax_account_id END output_tax_account_id FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) s JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id AND c.status='active' LEFT JOIN finance_sales_defaults d ON d.company_id=s.company_id AND d.chart_id=s.chart_id AND d.currency=s.currency AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) WHERE s.company_id=$1";
pub const SALES_DEFAULTS_SQL: &str = "SELECT d.company_id,d.chart_id,d.currency,c.base_currency,d.id approved_sales_defaults_id,d.receivable_account_id,d.revenue_account_id,d.tax_account_id output_tax_account_id,NULL::text inventory_account_id,NULL::text cogs_account_id,NULL::text clearing_account_id,NULL::text payable_account_id,NULL::text input_tax_account_id,NULL::text cash_account_id FROM finance_sales_defaults d JOIN finance_charts c ON c.id=d.chart_id AND c.company_id=d.company_id AND c.status='active' WHERE d.company_id=$1 AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) ORDER BY d.created_at DESC,d.id LIMIT 1";
pub const SALES_HISTORY_SQL: &str = "WITH scope AS(SELECT $1::text company_id),fulfillments AS MATERIALIZED(SELECT actual.* FROM (SELECT f.id,f.invoice_id,o.company_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE o.kind='sales') actual WHERE actual.company_id=(SELECT company_id FROM scope)),invoices AS MATERIALIZED(SELECT invoice.* FROM finance_invoices invoice WHERE invoice.company_id=(SELECT company_id FROM scope) AND (EXISTS(SELECT 1 FROM fulfillments f WHERE f.invoice_id=invoice.id) OR invoice.source_type='commerce_fulfillment' AND EXISTS(SELECT 1 FROM fulfillments f WHERE f.id=invoice.source_id))),payments AS MATERIALIZED(SELECT p.* FROM finance_payments p WHERE p.company_id=(SELECT company_id FROM scope) AND EXISTS(SELECT 1 FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id WHERE a.payment_id=p.id AND a.company_id=p.company_id)),reversals AS MATERIALIZED(SELECT r.* FROM finance_payment_reversals r JOIN payments p ON p.id=r.payment_id),primary_journals AS MATERIALIZED(SELECT journal_id id FROM invoices WHERE journal_id IS NOT NULL UNION SELECT journal_id FROM payments WHERE journal_id IS NOT NULL UNION SELECT fx_journal_id FROM payments WHERE fx_journal_id IS NOT NULL UNION SELECT reversal_journal_id FROM reversals UNION SELECT fx_reversal_journal_id FROM reversals WHERE fx_reversal_journal_id IS NOT NULL),journals AS MATERIALIZED(SELECT id FROM primary_journals UNION SELECT b.secondary_journal_id FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id=(SELECT company_id FROM scope))\n SELECT 'invoice:'||i.id kind,to_jsonb(i)::text source FROM invoices i\n UNION ALL SELECT 'invoice-line:'||l.id,to_jsonb(l)::text FROM finance_invoice_line_versions l JOIN invoices i ON i.id=l.invoice_id AND i.company_id=l.company_id\n UNION ALL SELECT 'allocation:'||a.id,to_jsonb(a)::text FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id AND i.company_id=a.company_id\n UNION ALL SELECT 'payment:'||p.id,to_jsonb(p)::text FROM payments p\n UNION ALL SELECT 'reversal:'||r.id,to_jsonb(r)::text FROM reversals r\n UNION ALL SELECT 'receipt:'||r.id,to_jsonb(r)::text FROM finance_customer_receipts r JOIN payments p ON p.id=r.payment_id AND p.company_id=r.company_id\n UNION ALL SELECT 'journal:'||j.id,to_jsonb(j)::text FROM finance_journals j JOIN journals actual ON actual.id=j.id WHERE j.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'capture:'||c.id,to_jsonb(c)::text FROM finance_financial_events c JOIN journals actual ON actual.id=c.journal_id WHERE c.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'book:'||b.secondary_journal_id,to_jsonb(b)::text FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'line:'||l.id,to_jsonb(l)::text FROM finance_journal_lines l JOIN journals actual ON actual.id=l.journal_id\n UNION ALL SELECT 'money:'||m.source_type||':'||m.source_id||':'||m.amount_kind,to_jsonb(m)::text FROM money_transaction_snapshots m WHERE m.company_id=(SELECT company_id FROM scope) AND (m.source_id IN(SELECT id FROM invoices) OR m.source_id IN(SELECT id FROM payments) OR m.source_id IN(SELECT id FROM journals))\n UNION ALL SELECT 'integrity',jsonb_build_object(\n 'fulfillmentInvoice',EXISTS(SELECT 1 FROM fulfillments f WHERE f.invoice_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_invoices i WHERE i.id=f.invoice_id AND i.company_id=f.company_id AND i.kind='receivable')),\n 'invoiceLink',EXISTS(SELECT 1 FROM invoices i JOIN fulfillments f ON i.source_type='commerce_fulfillment' AND i.source_id=f.id WHERE f.invoice_id IS DISTINCT FROM i.id),\n 'invoiceJournal',EXISTS(SELECT 1 FROM invoices i WHERE i.journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=i.journal_id AND j.company_id=i.company_id)),\n 'invoiceLine',EXISTS(SELECT 1 FROM finance_invoice_line_versions l JOIN invoices i ON i.id=l.invoice_id WHERE l.company_id<>i.company_id),\n 'allocation',EXISTS(SELECT 1 FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id LEFT JOIN finance_payments p ON p.id=a.payment_id WHERE a.company_id<>i.company_id OR p.company_id IS DISTINCT FROM i.company_id),\n 'paymentJournal',EXISTS(SELECT 1 FROM payments p WHERE p.journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.journal_id AND j.company_id=p.company_id) OR p.fx_journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.fx_journal_id AND j.company_id=p.company_id)),\n 'reversalJournal',EXISTS(SELECT 1 FROM reversals r JOIN payments p ON p.id=r.payment_id WHERE NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.reversal_journal_id AND j.company_id=p.company_id) OR r.fx_reversal_journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.fx_reversal_journal_id AND j.company_id=p.company_id)),\n 'book',EXISTS(SELECT 1 FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id<>(SELECT company_id FROM scope) OR NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=b.secondary_journal_id AND j.company_id=b.company_id)),\n 'capture',EXISTS(SELECT 1 FROM finance_financial_events c JOIN journals actual ON actual.id=c.journal_id WHERE c.company_id<>(SELECT company_id FROM scope)))::text\n ORDER BY kind,source";

#[derive(Clone, Debug)]
pub struct FamilyActor {
    pub holding_id: String,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
    pub authority: Value,
    pub iam_json: String,
    pub queued_assignment_version: Option<i64>,
    pub identity_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub hr_appointment_version: Option<i64>,
    pub scope_kind: String,
    pub scope_node_id: String,
    pub now: i64,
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

fn field(name: &str, rendered: String) -> String {
    format!("\"{name}\":{rendered}")
}

fn array_json(parts: &[String]) -> String {
    format!("[{}]", parts.join(","))
}

fn json_authority(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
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
        Value::Null => "null".to_owned(),
        other => serde_json::to_string(other).unwrap_or_else(|_| "null".to_owned()),
    }
}

fn fingerprint_preimage(
    actor: &FamilyActor,
    operation: &str,
    record: &str,
    input_json: &str,
) -> String {
    let authority = format!(
        "{{\"sessionId\":{},\"revision\":{},\"assignmentVersion\":{}}}",
        json_str(&actor.session_id),
        actor.revision,
        actor.assignment_version
    );
    format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{},\"authority\":{},\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        authority,
        json_str(&actor.company_id),
        json_opt_str(&actor.branch_id),
        json_opt_str(&actor.department_id),
        json_str(operation),
        json_str(record),
        input_json
    )
}

fn authority_json(actor: &FamilyActor) -> String {
    let iam: Value = serde_json::from_str(&actor.iam_json).unwrap_or(Value::Null);
    json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "iam": iam,
        "sessionId": actor.session_id,
        "revision": actor.revision,
        "assignmentVersion": actor.assignment_version,
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "scopeKind": actor.scope_kind,
        "scopeNodeId": actor.scope_node_id,
    })
    .to_string()
}

fn record_id(kind: PostingKind, key: &str) -> String {
    match kind {
        PostingKind::Chart => format!("chart-{key}"),
        PostingKind::Account => format!("acct-{key}"),
        PostingKind::Period => format!("period-{key}"),
        PostingKind::Rate => format!("fx-{key}"),
    }
}

fn kind_for_operation(operation: &str) -> Option<PostingKind> {
    PostingKind::Chart
        .operation()
        .eq(operation)
        .then_some(PostingKind::Chart)
        .or_else(|| {
            PostingKind::Account
                .operation()
                .eq(operation)
                .then_some(PostingKind::Account)
        })
        .or_else(|| {
            PostingKind::Period
                .operation()
                .eq(operation)
                .then_some(PostingKind::Period)
        })
        .or_else(|| {
            PostingKind::Rate
                .operation()
                .eq(operation)
                .then_some(PostingKind::Rate)
        })
}

fn rate_is_zero(quote: &str) -> bool {
    !quote.is_empty() && quote.bytes().all(|byte| byte == b'0' || byte == b'.')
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

#[derive(Clone, Debug, Default)]
struct Refs {
    charts: Vec<ChartRow>,
    accounts: Vec<AccountRow>,
    periods: Vec<PeriodRow>,
    rates: Vec<RateRow>,
    money: Vec<KindSourceRow>,
}

impl Refs {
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

    fn references(&self) -> FamilyReferences {
        FamilyReferences {
            chart: self
                .charts
                .iter()
                .map(|row| serde_json::from_str(&chart_row_json(row)).unwrap_or(Value::Null))
                .collect(),
            account: self
                .accounts
                .iter()
                .map(|row| serde_json::from_str(&account_row_json(row)).unwrap_or(Value::Null))
                .collect(),
            period: self
                .periods
                .iter()
                .map(|row| serde_json::from_str(&period_row_json(row)).unwrap_or(Value::Null))
                .collect(),
            rate: self
                .rates
                .iter()
                .map(|row| serde_json::from_str(&rate_row_json(row)).unwrap_or(Value::Null))
                .collect(),
            money: self
                .money
                .iter()
                .map(|row| serde_json::from_str(&kind_source_json(row)).unwrap_or(Value::Null))
                .collect(),
        }
    }
}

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
    expected_sales_defaults: Option<(String, i64)>,
    service: String,
    history_invalid: bool,
    retained_image: String,
}

#[derive(Clone, Debug)]
struct DocumentState {
    goods: bool,
    image: String,
}

#[derive(Clone, Debug)]
struct ProductionState {
    economics: bool,
    economic_image: String,
    image: String,
}

#[derive(Clone, Debug)]
struct StockState {
    economics: bool,
    image: String,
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

fn context_preimage(actor: &FamilyActor, refs_image: &str, state: &PostingState) -> String {
    format!(
        "[{},{},{},{},{},{},{},{},{},{},{},{}]",
        json_str(&actor.holding_id),
        json_str(&actor.company_id),
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        json_authority(&actor.authority),
        json_opt_i64(actor.queued_assignment_version),
        json_opt_i64(actor.identity_version),
        json_opt_i64(actor.role_revision),
        json_opt_i64(actor.hr_appointment_version),
        json_str(refs_image),
        state_json(state),
    )
}

pub struct PgPostingFamilyCommand<'c> {
    connection: &'c mut PgConnection,
    actor: FamilyActor,
}

fn text(row: &sqlx::postgres::PgRow, key: &str) -> Result<String, Error> {
    row.try_get::<String, _>(key).map_err(|_| unavailable())
}

fn opt_text(row: &sqlx::postgres::PgRow, key: &str) -> Result<Option<String>, Error> {
    row.try_get::<Option<String>, _>(key)
        .map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, key: &str) -> Result<i64, Error> {
    row.try_get::<i64, _>(key).map_err(|_| unavailable())
}

fn row_value(row: &sqlx::postgres::PgRow) -> Result<Value, Error> {
    let mut map = serde_json::Map::new();
    for (index, column) in row.columns().iter().enumerate() {
        let value = match row.try_get::<Option<String>, _>(index) {
            Ok(Some(text)) => Value::String(text),
            Ok(None) => Value::Null,
            Err(_) => match row.try_get::<Option<i64>, _>(index) {
                Ok(Some(number)) => json!(number),
                _ => Value::Null,
            },
        };
        map.insert(column.name().to_owned(), value);
    }
    Ok(Value::Object(map))
}

pub struct PgPostingStateParts {
    pub references: FamilyReferences,
    pub refs_image: String,
    pub configured: bool,
    pub unsupported_existing_mapping: bool,
    pub chart_id: Option<String>,
    pub inventory_account_id: Option<String>,
    pub history_invalid: bool,
    pub service: String,
    pub expected_sales_defaults: Option<(String, i64)>,
    pub settings_image: Option<String>,
    pub finance_image: String,
    pub document_image: String,
    pub production_image: String,
    pub stock_image: String,
}

impl<'c> PgPostingFamilyCommand<'c> {
    pub fn new(connection: &'c mut PgConnection, actor: FamilyActor) -> Self {
        Self { connection, actor }
    }

    pub async fn state_parts(&mut self) -> Result<PgPostingStateParts, Error> {
        self.ready().await?;
        let configuration = current_mapping(&mut *self.connection, &self.actor.company_id)
            .await
            .map_err(|_| unavailable())?;
        let refs = self.read_refs().await?;
        let finance = self.read_finance_state().await?;
        let company = &self.actor.company_id;
        let document_row = sqlx::query(DOCUMENT_STATE_SQL)
            .bind(company)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(unavailable)?;
        let production_row = sqlx::query(PRODUCTION_STATE_SQL)
            .bind(company)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        let stock_row = sqlx::query(STOCK_STATE_SQL)
            .bind(company)
            .bind(company)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        let documents = DocumentState {
            goods: document_row
                .try_get::<bool, _>("goods")
                .map_err(|_| unavailable())?,
            image: text(&document_row, "image")?,
        };
        let production = ProductionState {
            economics: production_row
                .try_get::<bool, _>("economics")
                .map_err(|_| unavailable())?,
            economic_image: text(&production_row, "economic_image")?,
            image: text(&production_row, "image")?,
        };
        let stock = StockState {
            economics: stock_row
                .try_get::<bool, _>("economics")
                .map_err(|_| unavailable())?,
            image: text(&stock_row, "image")?,
        };
        let state = assemble_state(
            &configuration,
            &documents,
            &production,
            &stock,
            &finance,
            &refs,
        );
        let settings_image = sqlx::query_scalar::<_, Option<String>>(
            "SELECT to_jsonb(s)::text image FROM commerce_settings s WHERE company_id=$1",
        )
        .bind(&self.actor.company_id)
        .fetch_optional(&mut *self.connection)
        .await
        .map_err(|_| unavailable())?
        .flatten();
        Ok(PgPostingStateParts {
            references: refs.references(),
            refs_image: refs.image(),
            configured: state.configured,
            unsupported_existing_mapping: state.unsupported_existing_mapping,
            chart_id: state.chart_id,
            inventory_account_id: state.inventory_account_id,
            history_invalid: finance.history_invalid,
            service: finance.service,
            expected_sales_defaults: finance.expected_sales_defaults,
            settings_image,
            finance_image: finance.retained_image,
            document_image: documents.image,
            production_image: production.image,
            stock_image: stock.image,
        })
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("POSTING_FAMILY_TRANSACTION_REQUIRED").into());
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("POSTING_FAMILY_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    async fn hash(&mut self, preimage: &str) -> Result<String, Error> {
        Ok(
            sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                .bind(preimage)
                .fetch_one(&mut *self.connection)
                .await?,
        )
    }

    async fn read_kind_source(
        &mut self,
        sql: &'static str,
        binds: usize,
    ) -> Result<Vec<KindSourceRow>, Error> {
        let mut query = sqlx::query(sql).bind(&self.actor.company_id);
        if binds == 2 {
            query = query.bind(&self.actor.company_id);
        }
        let rows = query
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                Ok(KindSourceRow {
                    kind: text(row, "kind")?,
                    source: text(row, "source")?,
                })
            })
            .collect()
    }

    async fn read_refs(&mut self) -> Result<Refs, Error> {
        let company = &self.actor.company_id;
        let mut refs = Refs::default();
        for row in sqlx::query(CHARTS_SQL)
            .bind(company)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?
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
            .bind(company)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?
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
            .bind(company)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?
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
            .bind(company)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?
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
        refs.money = self.read_kind_source(MONEY_SQL, 2).await?;
        Ok(refs)
    }

    async fn read_finance_state(&mut self) -> Result<FinanceState, Error> {
        let company = &self.actor.company_id;
        let mut editions = Vec::new();
        for row in sqlx::query(APPROVED_DEFAULTS_SQL)
            .bind(company)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?
        {
            editions.push(EditionRow {
                id: text(&row, "id")?,
                version: integer(&row, "version")?,
                status: text(&row, "status")?,
                source: text(&row, "source")?,
            });
        }
        let mut effective_row = sqlx::query(EFFECTIVE_SQL)
            .bind(company)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        if effective_row.is_none() {
            effective_row = sqlx::query(SALES_DEFAULTS_SQL)
                .bind(company)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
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
        let history = self.read_kind_source(SALES_HISTORY_SQL, 1).await?;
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

    async fn snapshot(&mut self) -> Result<FamilySnapshot, Error> {
        self.ready().await?;
        let configuration = current_mapping(&mut *self.connection, &self.actor.company_id)
            .await
            .map_err(|_| unavailable())?;
        let refs = self.read_refs().await?;
        let finance = self.read_finance_state().await?;
        let company = &self.actor.company_id;
        let document_row = sqlx::query(DOCUMENT_STATE_SQL)
            .bind(company)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(unavailable)?;
        let documents = DocumentState {
            goods: document_row
                .try_get::<bool, _>("goods")
                .map_err(|_| unavailable())?,
            image: text(&document_row, "image")?,
        };
        let production_row = sqlx::query(PRODUCTION_STATE_SQL)
            .bind(company)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        let production = ProductionState {
            economics: production_row
                .try_get::<bool, _>("economics")
                .map_err(|_| unavailable())?,
            economic_image: text(&production_row, "economic_image")?,
            image: text(&production_row, "image")?,
        };
        let stock_row = sqlx::query(STOCK_STATE_SQL)
            .bind(company)
            .bind(company)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        let stock = StockState {
            economics: stock_row
                .try_get::<bool, _>("economics")
                .map_err(|_| unavailable())?,
            image: text(&stock_row, "image")?,
        };
        let state = assemble_state(
            &configuration,
            &documents,
            &production,
            &stock,
            &finance,
            &refs,
        );
        let preimage = context_preimage(&self.actor, &refs.image(), &state);
        let context_key = self.hash(&preimage).await?;
        Ok(FamilySnapshot {
            references: refs.references(),
            state: FamilyState {
                configured: state.configured,
                history: state.history,
                chart_id: state.chart_id.clone(),
                context_key,
            },
        })
    }

    async fn ledger(
        &mut self,
        kind: PostingKind,
        key: &str,
        id: &str,
        request_hash: &str,
    ) -> Result<(), Error> {
        let operation = kind.operation();
        let authority = authority_json(&self.actor);
        let result = json!({"id": id});
        let changed = sqlx::query(RECEIPTS_INSERT_SQL)
            .bind(key)
            .bind(operation)
            .bind(&self.actor.user_id)
            .bind(request_hash)
            .bind(id)
            .bind(result.to_string())
            .bind(self.actor.now)
            .bind(&authority)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?
            .rows_affected();
        if changed != 1 {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to a different request.",
            )
            .into());
        }
        let record_type = operation.split('.').take(2).collect::<Vec<_>>().join("_");
        let version: i64 = if kind == PostingKind::Period { 0 } else { 1 };
        sqlx::query(AUDIT_INSERT_SQL)
            .bind(key)
            .bind(&self.actor.user_id)
            .bind(&self.actor.assignment_id)
            .bind(operation)
            .bind(&record_type)
            .bind(id)
            .bind(self.actor.now)
            .bind(&authority)
            .bind(version)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        let payload = json!({
            "authority": serde_json::from_str::<Value>(&authority).unwrap_or(Value::Null),
            "id": id,
            "state": Value::Null,
            "companyId": self.actor.company_id,
            "branchId": self.actor.branch_id,
            "departmentId": self.actor.department_id,
            "version": version,
        });
        sqlx::query(OUTBOX_INSERT_SQL)
            .bind(key)
            .bind(operation)
            .bind(&record_type)
            .bind(id)
            .bind(payload.to_string())
            .bind(self.actor.now)
            .bind(version)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    fn input_text<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
        input.get(key).and_then(Value::as_str)
    }

    async fn create_chart(&mut self, input: &Value, id: &str) -> Result<(), Error> {
        let name = Self::input_text(input, "name").ok_or_else(unavailable)?;
        let exists: bool = sqlx::query_scalar(CHART_EXISTS_SQL)
            .bind(&self.actor.company_id)
            .bind(name)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        if exists {
            return Err(conflict(
                "CHART_EXISTS",
                "A chart with this name already exists in the Company.",
            ));
        }
        sqlx::query(CHART_INSERT_SQL)
            .bind(id)
            .bind(&self.actor.company_id)
            .bind(name)
            .bind(Self::input_text(input, "baseCurrency").ok_or_else(unavailable)?)
            .bind(Self::input_text(input, "accountingBasis").ok_or_else(unavailable)?)
            .bind(&self.actor.user_id)
            .bind(self.actor.now)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    async fn create_account(&mut self, input: &Value, id: &str) -> Result<(), Error> {
        let chart_id = Self::input_text(input, "chartId").ok_or_else(unavailable)?;
        let chart_row = sqlx::query(CHART_ROW_SQL)
            .bind(chart_id)
            .bind(&self.actor.company_id)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::NotFound,
                    "CHART_NOT_FOUND",
                    "Ledger not found in this Company.",
                )
            })?;
        let base_currency: String = chart_row
            .try_get("base_currency")
            .map_err(|_| unavailable())?;
        let code = Self::input_text(input, "code").ok_or_else(unavailable)?;
        let exists: bool = sqlx::query_scalar(ACCOUNT_EXISTS_SQL)
            .bind(chart_id)
            .bind(code)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        if exists {
            return Err(conflict(
                "ACCOUNT_CODE_EXISTS",
                "This account code already exists in the chart.",
            ));
        }
        let currency = Self::input_text(input, "currency")
            .unwrap_or(&base_currency)
            .to_owned();
        let control_kind = Self::input_text(input, "control_kind")
            .or_else(|| Self::input_text(input, "controlKind"))
            .ok_or_else(unavailable)?;
        let is_control = input
            .get("isControl")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || control_kind != "none";
        sqlx::query(ACCOUNT_INSERT_SQL)
            .bind(id)
            .bind(chart_id)
            .bind(&self.actor.company_id)
            .bind(code)
            .bind(Self::input_text(input, "name").ok_or_else(unavailable)?)
            .bind(Self::input_text(input, "category").ok_or_else(unavailable)?)
            .bind(Self::input_text(input, "parentId"))
            .bind(&currency)
            .bind(i64::from(is_control))
            .bind(control_kind)
            .bind(self.actor.now)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    async fn create_period(&mut self, input: &Value, id: &str) -> Result<(), Error> {
        let start = Self::input_text(input, "startDate").ok_or_else(unavailable)?;
        let end = Self::input_text(input, "endDate").ok_or_else(unavailable)?;
        if end < start {
            return Err(invalid(
                "INVALID_PERIOD",
                "Use a period name and a valid start/end date range.",
            ));
        }
        let exists: bool = sqlx::query_scalar(PERIOD_EXISTS_SQL)
            .bind(&self.actor.company_id)
            .bind(start)
            .bind(end)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        if exists {
            return Err(conflict(
                "PERIOD_EXISTS",
                "A period with this date range already exists.",
            ));
        }
        sqlx::query(PERIOD_INSERT_SQL)
            .bind(id)
            .bind(&self.actor.company_id)
            .bind(Self::input_text(input, "name").ok_or_else(unavailable)?)
            .bind(start)
            .bind(end)
            .bind(self.actor.now)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    async fn create_rate(&mut self, input: &Value, id: &str) -> Result<(), Error> {
        let quote = Self::input_text(input, "currencyPerUsd").ok_or_else(unavailable)?;
        if rate_is_zero(quote) {
            return Err(invalid(
                "INVALID_FX_RATE",
                "The manual rate must be positive.",
            ));
        }
        sqlx::query(RATE_INSERT_SQL)
            .bind(id)
            .bind(&self.actor.company_id)
            .bind(Self::input_text(input, "currency").ok_or_else(unavailable)?)
            .bind(Self::input_text(input, "effectiveDate").ok_or_else(unavailable)?)
            .bind(quote)
            .bind(&self.actor.user_id)
            .bind(self.actor.now)
            .bind(Self::input_text(input, "note").unwrap_or(""))
            .execute(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }
}

impl FamilyCommandRepository for PgPostingFamilyCommand<'_> {
    type Error = Error;

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
        operation: &'a str,
    ) -> FamilyFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            if operation == PostingKind::Rate.operation() {
                sqlx::query("LOCK TABLE company_fx_rates IN ROW EXCLUSIVE MODE")
                    .execute(&mut *self.connection)
                    .await?;
            }
            let record_id = sqlx::query_scalar::<_, String>(RECEIPT_RECORD_SQL)
                .bind(key)
                .bind(operation)
                .bind(&self.actor.user_id)
                .bind(&self.actor.company_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(record_id)
        })
    }

    fn snapshot<'a>(&'a mut self) -> FamilyFuture<'a, FamilySnapshot, Self::Error> {
        Box::pin(async move { self.snapshot().await })
    }

    fn create<'a>(
        &'a mut self,
        kind: PostingKind,
        input: &'a Value,
        key: &'a str,
    ) -> FamilyFuture<'a, String, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let id = record_id(kind, key);
            let input_json = input.to_string();
            let preimage = fingerprint_preimage(&self.actor, kind.operation(), &id, &input_json);
            let request_hash = self.hash(&preimage).await?;
            match kind {
                PostingKind::Chart => self.create_chart(input, &id).await?,
                PostingKind::Account => self.create_account(input, &id).await?,
                PostingKind::Period => self.create_period(input, &id).await?,
                PostingKind::Rate => self.create_rate(input, &id).await?,
            }
            self.ledger(kind, key, &id, &request_hash).await?;
            Ok(id)
        })
    }

    fn replay<'a>(
        &'a mut self,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        request: &'a Value,
    ) -> FamilyFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let kind = kind_for_operation(operation).ok_or_else(unavailable)?;
            let normalized = validate_family_request(kind, request).map_err(Error::from)?;
            let input_json = normalized.input.to_string();
            let preimage = fingerprint_preimage(&self.actor, operation, record_id, &input_json);
            let request_hash = self.hash(&preimage).await?;
            let row = sqlx::query(RECEIPT_ROW_SQL)
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let Some(row) = row else { return Ok(None) };
            let saved_operation: String = row.try_get("operation").map_err(|_| unavailable())?;
            let saved_hash: String = row.try_get("request_hash").map_err(|_| unavailable())?;
            if saved_operation != operation || saved_hash != request_hash {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "IDEMPOTENCY_CONFLICT",
                    "This command key belongs to a different request.",
                )
                .into());
            }
            let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
            match raw {
                Some(text) => Ok(Some(
                    serde_json::from_str(&text).map_err(|_| unavailable())?,
                )),
                None => Err(unavailable()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> FamilyActor {
        FamilyActor {
            holding_id: "h1".into(),
            company_id: "co1".into(),
            user_id: "u1".into(),
            assignment_id: "a1".into(),
            role: "admin".into(),
            branch_id: None,
            department_id: None,
            session_id: "s1".into(),
            revision: 3,
            assignment_version: 7,
            authority: json!({"sessionId": "s1", "revision": 3, "assignmentVersion": 7}),
            iam_json: "{}".into(),
            queued_assignment_version: Some(11),
            identity_version: None,
            role_revision: Some(5),
            hr_appointment_version: None,
            scope_kind: "holding".into(),
            scope_node_id: "h1".into(),
            now: 42,
        }
    }

    #[test]
    fn every_statement_is_company_scoped() {
        for sql in [
            RECEIPT_RECORD_SQL,
            CHARTS_SQL,
            ACCOUNTS_SQL,
            PERIODS_SQL,
            RATES_SQL,
            MONEY_SQL,
            APPROVED_DEFAULTS_SQL,
            EFFECTIVE_SQL,
            SALES_DEFAULTS_SQL,
            DOCUMENT_STATE_SQL,
            PRODUCTION_STATE_SQL,
            STOCK_STATE_SQL,
            SALES_HISTORY_SQL,
            CHART_ROW_SQL,
        ] {
            assert!(sql.contains("$1"), "{sql}");
        }
        assert!(RECEIPT_RECORD_SQL.contains("authority_json::jsonb->>'companyId'=$4"));
        assert!(CHART_INSERT_SQL.contains("finance_charts(id,company_id"));
        assert!(ACCOUNT_INSERT_SQL.contains("finance_accounts(id,chart_id,company_id"));
        assert!(PERIOD_INSERT_SQL.contains("finance_periods(id,company_id"));
        assert!(RATE_INSERT_SQL.contains("company_fx_rates(id,company_id"));
        assert!(CHART_EXISTS_SQL.contains("WHERE company_id=$1"));
        assert!(PERIOD_EXISTS_SQL.contains("WHERE company_id=$1"));
    }

    #[test]
    fn record_ids_follow_writer_minting() {
        assert_eq!(record_id(PostingKind::Chart, "k1"), "chart-k1");
        assert_eq!(record_id(PostingKind::Account, "k1"), "acct-k1");
        assert_eq!(record_id(PostingKind::Period, "k1"), "period-k1");
        assert_eq!(record_id(PostingKind::Rate, "k1"), "fx-k1");
        assert_eq!(
            kind_for_operation("finance.chart.create"),
            Some(PostingKind::Chart)
        );
        assert_eq!(
            kind_for_operation("money.rate.confirm"),
            Some(PostingKind::Rate)
        );
        assert_eq!(kind_for_operation("bogus"), None);
    }

    #[test]
    fn fingerprint_preimage_matches_writer_shape() {
        let preimage = fingerprint_preimage(
            &actor(),
            "finance.chart.create",
            "chart-k1",
            "{\"name\":\"Main\"}",
        );
        assert_eq!(
            preimage,
            "{\"actor\":\"u1\",\"assignment\":\"a1\",\"role\":\"admin\",\"authority\":{\"sessionId\":\"s1\",\"revision\":3,\"assignmentVersion\":7},\"company\":\"co1\",\"branch\":null,\"department\":null,\"operation\":\"finance.chart.create\",\"recordId\":\"chart-k1\",\"input\":{\"name\":\"Main\"}}"
        );
    }

    #[test]
    fn rate_zero_pins() {
        assert!(rate_is_zero("0"));
        assert!(rate_is_zero("0.000"));
        assert!(!rate_is_zero(""));
        assert!(!rate_is_zero("0.01"));
        assert!(!rate_is_zero("35.5"));
    }

    #[test]
    fn refs_image_matches_retained_rendering() {
        let mut refs = Refs::default();
        refs.charts.push(ChartRow {
            id: "c1".into(),
            name: "Main".into(),
            base_currency: "THB".into(),
            status: "active".into(),
            version: 1,
            source: "{\"id\":\"c1\"}".into(),
        });
        refs.money.push(KindSourceRow {
            kind: "settings".into(),
            source: "{}".into(),
        });
        assert_eq!(
            refs.image(),
            "[[{\"id\":\"c1\",\"name\":\"Main\",\"base_currency\":\"THB\",\"status\":\"active\",\"version\":1,\"source\":\"{\\\"id\\\":\\\"c1\\\"}\"}],[],[],[],[{\"kind\":\"settings\",\"source\":\"{}\"}]]"
        );
        let references = refs.references();
        assert_eq!(references.chart[0]["base_currency"], "THB");
        assert_eq!(references.money[0]["kind"], "settings");
    }

    #[test]
    fn context_preimage_matches_retained_shape() {
        let state = PostingState {
            configured: false,
            history: true,
            chart_id: None,
            inventory_account_id: None,
            production_economic_image: "[]".into(),
            mapping_image: "null".into(),
            financial_image: "[[]]".into(),
            document_image: "[]".into(),
            stock_image: "[]".into(),
            production_image: "[]".into(),
            unsupported_existing_mapping: false,
            image: "[null]".into(),
        };
        let preimage = context_preimage(&actor(), "[[],[],[],[],[]]", &state);
        assert_eq!(
            preimage,
            "[\"h1\",\"co1\",\"u1\",\"a1\",\"admin\",{\"sessionId\":\"s1\",\"revision\":3,\"assignmentVersion\":7},11,null,5,null,\"[[],[],[],[],[]]\",{\"configured\":false,\"history\":true,\"chartId\":null,\"inventoryAccountId\":null,\"productionEconomicImage\":\"[]\",\"mappingImage\":\"null\",\"financialImage\":\"[[]]\",\"documentImage\":\"[]\",\"stockImage\":\"[]\",\"productionImage\":\"[]\",\"unsupportedExistingMapping\":false,\"image\":\"[null]\"}]"
        );
    }

    #[test]
    fn assemble_state_derives_history_and_unsupported() {
        let refs = Refs {
            charts: vec![ChartRow {
                id: "c9".into(),
                name: "Other".into(),
                base_currency: "USD".into(),
                status: "active".into(),
                version: 1,
                source: "{}".into(),
            }],
            ..Default::default()
        };
        let configuration = Some(json!({"chartId": "c9", "inventoryAccountId": "acc1"}));
        let documents = DocumentState {
            goods: false,
            image: "[]".into(),
        };
        let production = ProductionState {
            economics: false,
            economic_image: "[]".into(),
            image: "[]".into(),
        };
        let stock = StockState {
            economics: true,
            image: "[]".into(),
        };
        let finance = FinanceState {
            expected_sales_defaults: None,
            service: "null".into(),
            history_invalid: false,
            retained_image: "[[]]".into(),
        };
        let state = assemble_state(
            &configuration,
            &documents,
            &production,
            &stock,
            &finance,
            &refs,
        );
        assert!(state.configured);
        assert!(state.history);
        assert_eq!(state.chart_id.as_deref(), Some("c9"));
        assert!(state.unsupported_existing_mapping);
    }
}
