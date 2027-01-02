//! Finance-owned invoice workspace and original captured-money witness.
use crate::application::journal::FinanceActor;
type FinanceInvoiceRow = std::collections::BTreeMap<String, serde_json::Value>;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use futures_util::TryStreamExt;
use serde::Serialize;
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
const LIMIT: usize = 2 * 1024 * 1024;
fn denied() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "INVOICE_NOT_FOUND",
        "Invoice not found in this company.",
    )
    .into()
}
fn limited() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_INVOICE_READ_LIMIT",
        "The invoice workspace exceeds this bounded read.",
    )
    .into()
}
async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
pub async fn lock_service_invoice_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_TRANSACTION_REQUIRED").into());
    }
    sqlx::query("LOCK TABLE money_transaction_snapshots,finance_invoices,finance_allocations,finance_payments,finance_invoice_line_versions,finance_issued_thai_documents,finance_parties,finance_accounts,finance_charts,finance_periods,finance_journals,finance_journal_lines,finance_customer_receipts IN SHARE MODE").execute(c).await?;
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FinanceServiceInvoiceSource {
    pub release_id: String,
    pub order_id: String,
    pub command_key: String,
    pub actor_id: String,
    pub currency: String,
    pub amount_units: String,
    pub usd_units: String,
    pub fx_rate_id: Option<String>,
    pub used_latest_fallback: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FinanceInvoiceOptions {
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature="contracts",schema(value_type=Vec<Object>))]
    pub charts: Vec<FinanceInvoiceRow>,
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature="contracts",schema(value_type=Vec<Object>))]
    pub accounts: Vec<FinanceInvoiceRow>,
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature="contracts",schema(value_type=Vec<Object>))]
    pub periods: Vec<FinanceInvoiceRow>,
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature="contracts",schema(value_type=Vec<Object>))]
    pub parties: Vec<FinanceInvoiceRow>,
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature="contracts",schema(value_type=Vec<Object>))]
    pub invoices: Vec<FinanceInvoiceRow>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FinanceServiceInvoiceWorkspace {
    #[cfg_attr(feature = "contracts", ts(type = "Record<string, unknown>"))]
    #[cfg_attr(feature="contracts",schema(value_type=Object))]
    pub invoice: FinanceInvoiceRow,
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature="contracts",schema(value_type=Vec<Object>))]
    pub allocations: Vec<FinanceInvoiceRow>,
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature="contracts",schema(value_type=Vec<Object>))]
    pub lines: Vec<FinanceInvoiceRow>,
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature="contracts",schema(value_type=Vec<Object>))]
    pub line_history: Vec<FinanceInvoiceRow>,
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature="contracts",schema(value_type=Vec<Object>))]
    pub thai_documents: Vec<FinanceInvoiceRow>,
    #[cfg_attr(feature="contracts",ts(type="Array<Record<string, unknown>>"),schema(value_type=Vec<Object>))]
    pub customer_receipts: Vec<FinanceInvoiceRow>,
    pub options: FinanceInvoiceOptions,
    pub source: FinanceServiceInvoiceSource,
    #[cfg_attr(feature="contracts",ts(type="Record<string, unknown>"),schema(value_type=Object))]
    pub posting_preview: serde_json::Value,
}
async fn rows(
    c: &mut PgConnection,
    sql: &str,
    company: &str,
    id: &str,
    budget: &mut usize,
) -> Result<Vec<FinanceInvoiceRow>, Error> {
    let q = format!(
        "WITH requested AS MATERIALIZED ({sql}), measured AS (SELECT value,row_number() OVER () ordinal,octet_length(value)::bigint bytes FROM requested bounded(value)), admitted AS (SELECT value,ordinal,sum(bytes) OVER (ORDER BY ordinal) total FROM measured) SELECT CASE WHEN total>$3 THEN NULL ELSE value END FROM admitted ORDER BY ordinal"
    );
    let mut stream = sqlx::query_scalar::<_, Option<String>>(sqlx::AssertSqlSafe(q))
        .bind(company)
        .bind(id)
        .bind(i64::try_from(LIMIT.saturating_sub(*budget)).map_err(|_| limited())?)
        .fetch(c);
    let mut out = Vec::new();
    while let Some(value) = stream.try_next().await? {
        let raw = value.ok_or_else(limited)?;
        *budget = budget
            .checked_add(raw.len())
            .filter(|n| *n <= LIMIT)
            .ok_or_else(limited)?;
        if out.len() >= 10000 {
            return Err(limited());
        }
        let row: FinanceInvoiceRow = serde_json::from_str(&raw).map_err(|_| limited())?;
        if !row.values().all(safe_json) {
            return Err(limited());
        }
        out.push(row)
    }
    Ok(out)
}
fn safe_json(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Number(n) => n
            .as_f64()
            .is_some_and(|x| x.is_finite() && x.abs() <= 9_007_199_254_740_991.0),
        serde_json::Value::Array(a) => a.iter().all(safe_json),
        serde_json::Value::Object(m) => m.values().all(safe_json),
        _ => true,
    }
}
fn text<'a>(r: &'a FinanceInvoiceRow, k: &str) -> Result<&'a str, Error> {
    r.get(k).and_then(|v| v.as_str()).ok_or_else(denied)
}
fn require_listed_accounts<'a>(
    refs: impl Iterator<Item = &'a str>,
    listed: &std::collections::BTreeSet<String>,
) -> Result<(), Error> {
    if refs.into_iter().all(|r| listed.contains(r)) {
        Ok(())
    } else {
        Err(denied())
    }
}
fn invoice_key(id: &str) -> Result<String, Error> {
    let key = id
        .strip_prefix("field-invoice-")
        .filter(|x| !x.is_empty())
        .ok_or_else(denied)?;
    erpx_platform_shared_server::public::CommandKey::new(key.to_owned())?;
    Ok(key.to_owned())
}
fn terminal_posting_preview(status: Option<&str>) -> Option<serde_json::Value> {
    match status {
        Some("voided") => Some(serde_json::json!({"state":"voided"})),
        Some("no_charge_confirmed") => Some(serde_json::json!({"state":"no-charge-confirmed"})),
        _ => None,
    }
}
async fn read(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &str,
) -> Result<(FinanceServiceInvoiceWorkspace, String), Error> {
    let key = invoice_key(id)?;
    let company = actor.company_id.as_str();
    let mut budget = 0;
    let mut header=rows(c,"SELECT (to_jsonb(i)||jsonb_build_object('party_code',p.code,'party_name',p.name,'snapshot_usd_units',s.usd_units::text,'snapshot_source_units',s.amount_units::text,'snapshot_rate_id',s.fx_rate_id))::text FROM finance_invoices i JOIN finance_parties p ON p.id=i.party_id AND p.company_id=i.company_id LEFT JOIN money_transaction_snapshots s ON s.company_id=i.company_id AND s.source_type='finance_invoice' AND s.source_id=i.id AND s.amount_kind='total' WHERE i.company_id=$1 AND i.id=$2 AND i.kind='receivable' AND i.source_type='field_service' FOR SHARE OF i,p",company,id,&mut budget).await?;
    if header.len() != 1 {
        return Err(denied());
    }
    let invoice = header.remove(0);
    // Older positive Field invoices retain their original release quote but
    // predate draft:v1. Never re-rate them. A present copy must still match in
    // full, and zero/No-Charge sources still require their captured draft.
    // Lock an existing nullable-side row separately; the SERIALIZABLE source
    // read and retained digest also observe absence on this same owner unit.
    sqlx::query("SELECT 1 FROM money_transaction_snapshots WHERE company_id=$1 AND source_type='finance_invoice' AND source_id=$2 AND amount_kind='draft:v1' FOR SHARE").bind(company).bind(id).fetch_optional(&mut *c).await?;
    let money=sqlx::query("SELECT CASE WHEN b.bounded THEN m.source_id END release_id,CASE WHEN b.bounded THEN i.source_id END order_id,CASE WHEN b.bounded THEN i.created_by END actor_id,CASE WHEN b.bounded THEN m.currency END currency,CASE WHEN b.bounded THEN m.amount_units::text END amount_units,CASE WHEN b.bounded THEN m.usd_units::text END usd_units,CASE WHEN b.bounded THEN m.fx_rate_id END fx_rate_id,m.used_latest_fallback,b.bounded,encode(sha256(convert_to(jsonb_build_array(to_jsonb(i),to_jsonb(m),to_jsonb(copy))::text,'UTF8')),'hex') digest FROM finance_invoices i JOIN money_transaction_snapshots m ON m.company_id=i.company_id AND m.source_type='field_service_billing_release' AND m.source_id=$3 AND m.amount_kind='invoice_total' LEFT JOIN money_transaction_snapshots copy ON copy.company_id=i.company_id AND copy.source_type='finance_invoice' AND copy.source_id=i.id AND copy.amount_kind='draft:v1' CROSS JOIN LATERAL (SELECT octet_length(m.source_id)::bigint+octet_length(i.source_id)::bigint+octet_length(i.created_by)::bigint+octet_length(m.currency)::bigint+octet_length(m.amount_units::text)::bigint+octet_length(m.usd_units::text)::bigint+coalesce(octet_length(m.fx_rate_id),0)::bigint<=2097152 bounded) b WHERE i.company_id=$1 AND i.id=$2 AND i.kind='receivable' AND i.source_type='field_service' AND m.currency=i.currency AND m.amount_units=i.total_minor AND m.transaction_date::text=i.invoice_date AND m.currency_scale=2 AND m.original_source_type IS NULL AND m.original_source_id IS NULL AND m.original_amount_kind IS NULL AND m.carried_source_type IS NULL AND m.carried_source_id IS NULL AND m.carried_amount_kind IS NULL AND m.carried_allocation_offset_units IS NULL AND ((copy.source_id IS NULL AND m.amount_units>0) OR (copy.source_id IS NOT NULL AND copy.original_source_type IS NULL AND copy.original_source_id IS NULL AND copy.original_amount_kind IS NULL AND copy.carried_allocation_offset_units IS NULL AND (copy.transaction_date,copy.currency,copy.currency_scale,copy.amount_units,copy.usd_units,copy.fx_rate_id,copy.used_latest_fallback,copy.captured_at) IS NOT DISTINCT FROM (m.transaction_date,m.currency,m.currency_scale,m.amount_units,m.usd_units,m.fx_rate_id,m.used_latest_fallback,m.captured_at) AND ((m.amount_units>0 AND (copy.carried_source_type,copy.carried_source_id,copy.carried_amount_kind)=('field_service_billing_release',m.source_id,'invoice_total')) OR (m.amount_units=0 AND copy.carried_source_type IS NULL AND copy.carried_source_id IS NULL AND copy.carried_amount_kind IS NULL)))) FOR SHARE OF i,m").bind(company).bind(id).bind(format!("field-billing-{key}")).fetch_optional(&mut *c).await?.ok_or_else(denied)?;
    if !money.try_get::<bool, _>("bounded")? {
        return Err(limited());
    }
    let get = |name| -> Result<String, Error> {
        money.try_get::<Option<String>, _>(name)?.ok_or_else(denied)
    };
    let source = FinanceServiceInvoiceSource {
        release_id: get("release_id")?,
        order_id: get("order_id")?,
        command_key: key,
        actor_id: get("actor_id")?,
        currency: get("currency")?,
        amount_units: get("amount_units")?,
        usd_units: get("usd_units")?,
        fx_rate_id: money.try_get("fx_rate_id")?,
        used_latest_fallback: money.try_get("used_latest_fallback")?,
    };
    let chart = text(&invoice, "debit_account_id")?;
    let chart_rows=rows(c,"SELECT to_jsonb(ch)::text FROM finance_accounts a JOIN finance_charts ch ON ch.id=a.chart_id AND ch.company_id=a.company_id WHERE a.company_id=$1 AND a.id=$2 FOR SHARE OF a,ch",company,chart,&mut budget).await?;
    if chart_rows.len() != 1 {
        return Err(denied());
    }
    let chart_id = text(&chart_rows[0], "id")?;
    let accounts=rows(c,"SELECT to_jsonb(a)::text FROM finance_accounts a WHERE a.company_id=$1 AND a.chart_id=$2 ORDER BY a.code,a.id LIMIT 10001 FOR SHARE OF a",company,chart_id,&mut budget).await?;
    let periods=rows(c,"SELECT to_jsonb(p)::text FROM finance_periods p WHERE p.company_id=$1 AND $2::text IS NOT NULL ORDER BY p.start_date DESC,p.id LIMIT 10001 FOR SHARE OF p",company,id,&mut budget).await?;
    let parties=rows(c,"SELECT to_jsonb(p)::text FROM finance_parties p JOIN finance_invoices i ON i.party_id=p.id AND i.company_id=p.company_id WHERE i.company_id=$1 AND i.id=$2 ORDER BY p.name,p.id FOR SHARE OF p,i",company,id,&mut budget).await?;
    let allocations=rows(c,"SELECT jsonb_build_object('id',a.id,'payment_id',a.payment_id,'amount_minor',a.amount_minor,'created_at',a.created_at,'payment_number',p.payment_number,'status',p.status,'payment_slip_id',p.payment_slip_id)::text FROM finance_allocations a JOIN finance_payments p ON p.id=a.payment_id AND p.company_id=a.company_id WHERE a.company_id=$1 AND a.invoice_id=$2 ORDER BY a.created_at LIMIT 10001 FOR SHARE OF a,p",company,id,&mut budget).await?;
    let lines=rows(c,"SELECT to_jsonb(l)::text FROM finance_invoice_line_versions l JOIN finance_invoices i ON i.id=l.invoice_id AND i.company_id=l.company_id AND i.line_revision=l.source_version WHERE l.company_id=$1 AND l.invoice_id=$2 ORDER BY l.ordinal LIMIT 10001 FOR SHARE OF l,i",company,id,&mut budget).await?;
    let line_history=rows(c,"SELECT jsonb_build_object('source_version',l.source_version,'origin_kind',l.origin_kind,'line_count',count(*),'subtotal_minor',sum(l.subtotal_minor),'tax_minor',sum(l.tax_minor),'created_at',min(l.created_at))::text FROM finance_invoice_line_versions l WHERE l.company_id=$1 AND l.invoice_id=$2 GROUP BY l.source_version,l.origin_kind ORDER BY l.source_version LIMIT 10001",company,id,&mut budget).await?;
    let thai_documents=rows(c,"SELECT jsonb_build_object('id',d.id,'document_number',d.document_number,'document_kind',d.document_kind,'edition',d.edition,'issue_date',d.issue_date)::text FROM finance_issued_thai_documents d WHERE d.company_id=$1 AND d.invoice_id=$2 ORDER BY d.edition LIMIT 10001 FOR SHARE OF d",company,id,&mut budget).await?;
    let customer_receipts=rows(c,"SELECT jsonb_build_object('id',r.id,'document_number',r.document_number,'currency',r.currency,'amount_minor',a.amount_minor,'payment_status',p.status)::text FROM finance_customer_receipts r JOIN finance_payments p ON p.id=r.payment_id AND p.company_id=r.company_id JOIN finance_allocations a ON a.payment_id=p.id AND a.company_id=p.company_id JOIN finance_invoices i ON i.id=a.invoice_id AND i.company_id=a.company_id WHERE i.id=$2 AND i.company_id=$1 ORDER BY r.issued_at,r.id FOR SHARE OF r,p,a,i",company,id,&mut budget).await?;
    let listed: std::collections::BTreeSet<String> = accounts
        .iter()
        .filter_map(|a| a.get("id").and_then(|v| v.as_str()).map(str::to_owned))
        .collect();
    let posting_preview = match terminal_posting_preview(
        invoice.get("status").and_then(|v| v.as_str()),
    ) {
        Some(preview) => preview,
        None => {
            let posted = invoice.get("journal_id").and_then(|v| v.as_str());
            let preview_lines = if let Some(journal) = posted {
                rows(c,"SELECT jsonb_build_object('id',l.account_id,'debit',l.debit_minor,'credit',l.credit_minor)::text FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id=$1 AND l.journal_id=$2 ORDER BY l.ordinal,l.id FOR SHARE OF l,j",company,journal,&mut budget).await?
            } else {
                let amount = |name: &str| {
                    invoice
                        .get(name)
                        .and_then(|v| v.as_i64())
                        .ok_or_else(denied)
                };
                let facts = crate::domain::service_invoice_posting::ServiceInvoicePostFacts {
                    version: amount("version")?,
                    subtotal: amount("subtotal_minor")?,
                    tax: amount("tax_minor")?,
                    total: amount("total_minor")?,
                    debit_account: text(&invoice, "debit_account_id")?,
                    credit_account: text(&invoice, "credit_account_id")?,
                    tax_account: invoice.get("tax_account_id").and_then(|v| v.as_str()),
                };
                crate::domain::service_invoice_posting::service_invoice_preview_lines(&facts)?
                    .into_iter()
                    .map(|(id, debit, credit)| {
                        std::collections::BTreeMap::from([
                            ("id".into(), serde_json::json!(id)),
                            ("debit".into(), serde_json::json!(debit)),
                            ("credit".into(), serde_json::json!(credit)),
                        ])
                    })
                    .collect()
            };
            require_listed_accounts(
                preview_lines
                    .iter()
                    .map(|line| text(line, "id"))
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter(),
                &listed,
            )?;
            let sum = |key: &str| {
                preview_lines
                    .iter()
                    .try_fold(0i64, |total, line| {
                        total.checked_add(line.get(key).and_then(|v| v.as_i64())?)
                    })
                    .ok_or_else(limited)
            };
            serde_json::json!({"state":"ready","posted":posted.is_some(),"accounts":accounts,"lines":preview_lines,"debit":sum("debit")?,"credit":sum("credit")?})
        }
    };
    let full_digest:String=sqlx::query_scalar("SELECT encode(sha256(convert_to(jsonb_build_array(to_jsonb(i),to_jsonb(p),to_jsonb(a),to_jsonb(ch),(SELECT coalesce(jsonb_agg(to_jsonb(x) ORDER BY x.id),'[]'::jsonb) FROM finance_accounts x WHERE x.company_id=i.company_id AND x.chart_id=ch.id),(SELECT coalesce(jsonb_agg(to_jsonb(x) ORDER BY x.id),'[]'::jsonb) FROM finance_periods x WHERE x.company_id=i.company_id),(SELECT coalesce(jsonb_agg(jsonb_build_array(to_jsonb(x),to_jsonb(pay)) ORDER BY x.id),'[]'::jsonb) FROM finance_allocations x JOIN finance_payments pay ON pay.id=x.payment_id AND pay.company_id=x.company_id WHERE x.company_id=i.company_id AND x.invoice_id=i.id),(SELECT coalesce(jsonb_agg(to_jsonb(x) ORDER BY x.id),'[]'::jsonb) FROM finance_invoice_line_versions x WHERE x.company_id=i.company_id AND x.invoice_id=i.id),(SELECT coalesce(jsonb_agg(to_jsonb(x) ORDER BY x.id),'[]'::jsonb) FROM finance_issued_thai_documents x WHERE x.company_id=i.company_id AND x.invoice_id=i.id),to_jsonb(m),to_jsonb(copy))::text,'UTF8')),'hex') FROM finance_invoices i JOIN finance_parties p ON p.id=i.party_id AND p.company_id=i.company_id JOIN finance_accounts a ON a.id=i.debit_account_id AND a.company_id=i.company_id JOIN finance_charts ch ON ch.id=a.chart_id AND ch.company_id=a.company_id JOIN money_transaction_snapshots m ON m.company_id=i.company_id AND m.source_type='field_service_billing_release' AND m.source_id=$3 AND m.amount_kind='invoice_total' LEFT JOIN money_transaction_snapshots copy ON copy.company_id=i.company_id AND copy.source_type='finance_invoice' AND copy.source_id=i.id AND copy.amount_kind='draft:v1' WHERE i.company_id=$1 AND i.id=$2").bind(company).bind(id).bind(&source.release_id).fetch_one(&mut *c).await?;
    Ok((
        FinanceServiceInvoiceWorkspace {
            posting_preview,
            customer_receipts,
            invoice,
            allocations,
            lines,
            line_history,
            thai_documents,
            options: FinanceInvoiceOptions {
                charts: chart_rows,
                accounts,
                periods,
                parties,
                invoices: Vec::new(),
            },
            source,
        },
        full_digest,
    ))
}
pub struct CurrentFinanceServiceInvoiceWorkspace {
    actor: FinanceActor,
    id: String,
    unit: Unit,
    data: FinanceServiceInvoiceWorkspace,
    digest: String,
}
impl CurrentFinanceServiceInvoiceWorkspace {
    pub fn data(&self) -> &FinanceServiceInvoiceWorkspace {
        &self.data
    }
    /// Invoice-payment evidence belongs to supplier bills. This decision uses
    /// the owning, source-qualified invoice rather than a caller's target label.
    pub fn require_payment_evidence(&self) -> Result<(), BusinessError> {
        if self
            .data
            .invoice
            .get("kind")
            .and_then(serde_json::Value::as_str)
            != Some("payable")
        {
            return Err(BusinessError::invalid(
                "PAYABLE_REQUIRED",
                "Payment slips belong to supplier bills.",
            ));
        }
        Ok(())
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || read(c, &self.actor, &self.id).await? != (self.data.clone(), self.digest.clone())
        {
            return Err(denied());
        }
        Ok(())
    }
}
pub async fn read_service_invoice_workspace(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &str,
) -> Result<CurrentFinanceServiceInvoiceWorkspace, Error> {
    let unit = unit(c).await?;
    let (data, digest) = read(c, actor, id).await?;
    Ok(CurrentFinanceServiceInvoiceWorkspace {
        actor: actor.clone(),
        id: id.into(),
        unit,
        data,
        digest,
    })
}

/// Finance owns the current journal author exclusion; Workflow never queries
/// journal tables. Callers re-read this projection before completing the unit.
pub async fn service_invoice_flow_excluded(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &str,
) -> Result<Vec<String>, Error> {
    unit(c).await?;
    let row:Option<(String,Option<String>,Option<String>)>=sqlx::query_as("SELECT i.created_by,i.approved_by,(SELECT j.posted_by FROM finance_journals j WHERE j.id=i.journal_id AND j.company_id=i.company_id) FROM finance_invoices i WHERE i.id=$1 AND i.company_id=$2 AND i.source_type='field_service' FOR SHARE OF i").bind(id).bind(actor.company_id.as_str()).fetch_optional(c).await?;
    let (creator, approved, posted) = row.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "INVOICE_NOT_FOUND",
            "Invoice not found in this company.",
        )
    })?;
    Ok([Some(creator), approved, posted]
        .into_iter()
        .flatten()
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};

    fn business(error: Error) -> BusinessError {
        match error {
            PgTransactionError::Business(e) => e,
            PgTransactionError::Persistence(_) => panic!("expected business error"),
        }
    }
    fn workspace(kind: &str) -> CurrentFinanceServiceInvoiceWorkspace {
        let mut invoice = FinanceInvoiceRow::new();
        invoice.insert("kind".into(), serde_json::json!(kind));
        CurrentFinanceServiceInvoiceWorkspace {
            actor: FinanceActor {
                user_id: UserId::new("user-1").unwrap(),
                holding_id: HoldingId::new("holding-1").unwrap(),
                company_id: CompanyId::new("company").unwrap(),
                assignment_id: AssignmentId::new("assignment-1").unwrap(),
            },
            id: "field-invoice-billing-key-1".into(),
            unit: ("database".into(), 7, "42".into(), "start".into()),
            data: FinanceServiceInvoiceWorkspace {
                invoice,
                allocations: Vec::new(),
                lines: Vec::new(),
                line_history: Vec::new(),
                thai_documents: Vec::new(),
                customer_receipts: Vec::new(),
                options: FinanceInvoiceOptions {
                    charts: Vec::new(),
                    accounts: Vec::new(),
                    periods: Vec::new(),
                    parties: Vec::new(),
                    invoices: Vec::new(),
                },
                source: FinanceServiceInvoiceSource {
                    release_id: "field-billing-billing-key-1".into(),
                    order_id: "order-1".into(),
                    command_key: "billing-key-1".into(),
                    actor_id: "author".into(),
                    currency: "THB".into(),
                    amount_units: "10000".into(),
                    usd_units: "10000".into(),
                    fx_rate_id: None,
                    used_latest_fallback: false,
                },
                posting_preview: serde_json::Value::Null,
            },
            digest: "digest".into(),
        }
    }

    #[test]
    fn field_service_invoice_denied_and_limited_pin_wire_codes() {
        // Foreign, unsupported and malformed sources share one hidden 404.
        let denied = business(denied());
        assert_eq!(denied.kind, FailureKind::NotFound);
        assert_eq!(denied.code, "INVOICE_NOT_FOUND");
        assert_eq!(denied.message, "Invoice not found in this company.");
        let limited = business(limited());
        assert_eq!(limited.kind, FailureKind::Unavailable);
        assert_eq!(limited.code, "FINANCE_INVOICE_READ_LIMIT");
        assert_eq!(
            limited.message,
            "The invoice workspace exceeds this bounded read."
        );
        assert_eq!(LIMIT, 2 * 1024 * 1024);
    }

    #[test]
    fn field_service_invoice_key_requires_prefix_and_valid_command_key() {
        assert_eq!(
            invoice_key("field-invoice-billing-key-1").unwrap(),
            "billing-key-1"
        );
        // Missing prefix or empty remainder is hidden as not found.
        for id in ["field-invoice-", "invoice-billing-key-1", "billing-key-1"] {
            let error = business(invoice_key(id).unwrap_err());
            assert_eq!(error.code, "INVOICE_NOT_FOUND", "{id}");
        }
        // The retained CommandKey bounds (8..=180, restricted alphabet) apply.
        for id in ["field-invoice-short", "field-invoice-bad key!!"] {
            let error = business(invoice_key(id).unwrap_err());
            assert_eq!(error.code, "COMMAND_KEY_REQUIRED", "{id}");
        }
    }

    #[test]
    fn field_service_invoice_safe_json_pins_max_safe_integer() {
        // Retained TS transport bound: Number.MAX_SAFE_INTEGER, checked
        // exactly for integers rather than through a rounding f64 cast.
        let max = 9_007_199_254_740_991i64;
        assert!(safe_json(&serde_json::json!(max)));
        assert!(safe_json(&serde_json::json!(-max)));
        assert!(safe_json(&serde_json::json!(0)));
        assert!(!safe_json(&serde_json::json!(max + 1)));
        assert!(!safe_json(&serde_json::json!(-max - 1)));
        assert!(!safe_json(&serde_json::Value::Number(
            serde_json::Number::from(9_007_199_254_740_992u64)
        )));
        assert!(!safe_json(&serde_json::Value::Number(
            serde_json::Number::from(9_007_199_254_740_993u64)
        )));
        assert!(!safe_json(&serde_json::Value::Number(
            serde_json::Number::from(u64::MAX)
        )));
        assert!(!safe_json(&serde_json::json!(i64::MIN)));
        // Fractional owner facts inside the bound stay readable.
        assert!(safe_json(&serde_json::json!(13.75)));
        assert!(!safe_json(&serde_json::json!(1e20)));
        // The bound applies recursively to every nested number.
        assert!(safe_json(
            &serde_json::json!({"a": [1, "x", true, null, {"b": max}]})
        ));
        assert!(!safe_json(&serde_json::json!({"a": [max + 1]})));
        assert!(!safe_json(&serde_json::json!([{"b": -max - 1}])));
        assert!(safe_json(&serde_json::json!("text")));
        assert!(safe_json(&serde_json::Value::Null));
    }

    #[test]
    fn field_service_invoice_terminal_preview_matches_ts_states() {
        // Retained TS document preview: voided and no-charge-confirmed are
        // terminal states decided before any posted or draft line reads.
        assert_eq!(
            terminal_posting_preview(Some("voided")),
            Some(serde_json::json!({"state":"voided"}))
        );
        assert_eq!(
            terminal_posting_preview(Some("no_charge_confirmed")),
            Some(serde_json::json!({"state":"no-charge-confirmed"}))
        );
        for status in [None, Some("draft"), Some("posted"), Some("paid")] {
            assert_eq!(terminal_posting_preview(status), None, "{status:?}");
        }
    }

    #[test]
    fn field_service_invoice_text_hides_missing_and_non_string_fields() {
        let mut row = FinanceInvoiceRow::new();
        row.insert("id".into(), serde_json::json!("chart-1"));
        row.insert("version".into(), serde_json::json!(3));
        assert_eq!(text(&row, "id").unwrap(), "chart-1");
        for key in ["missing", "version"] {
            let error = business(text(&row, key).unwrap_err());
            assert_eq!(error.code, "INVOICE_NOT_FOUND", "{key}");
        }
    }

    #[test]
    fn field_service_invoice_payment_evidence_requires_payable_kind() {
        // Field workspaces are owned receivables, so supplier payment
        // evidence is refused with the retained 422 decision.
        let error = workspace("receivable")
            .require_payment_evidence()
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "PAYABLE_REQUIRED");
        assert_eq!(error.message, "Payment slips belong to supplier bills.");
        assert!(workspace("payable").require_payment_evidence().is_ok());
        assert!(workspace("Receivable").require_payment_evidence().is_err());
    }

    #[test]
    fn field_service_invoice_preview_accounts_must_be_listed_in_chart() {
        let listed: std::collections::BTreeSet<String> = ["acct-debit", "acct-credit"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert!(require_listed_accounts(
            ["acct-debit", "acct-credit", "acct-debit"].into_iter(),
            &listed
        )
        .is_ok());
        assert!(require_listed_accounts(
            std::iter::empty::<&str>(),
            &listed
        )
        .is_ok());
        for refs in [
            vec!["acct-debit", "acct-foreign"],
            vec!["acct-cross-chart"],
            vec!["acct-credit", ""],
        ] {
            let error = business(
                require_listed_accounts(refs.iter().copied(), &listed).unwrap_err(),
            );
            assert_eq!(error.code, "INVOICE_NOT_FOUND", "{refs:?}");
        }
    }
}
