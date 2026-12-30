//! Native standalone customer-receipt detail, export and issue. Field-owned
//! receipts retain their existing native Service interface; this slice handles
//! the remaining Company receipts and keeps the immutable issued copy.
use super::sales_invoice_create::{SalesInvoiceCommandActor, authority_json, fingerprint, receipt};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, CompanyId, FailureKind, RecordId,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SalesReceiptIssueInput {
    pub payment_id: String,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct SalesReceiptRead {
    pub sha256: String,
    #[cfg_attr(feature = "contracts", ts(type = "Record<string, unknown>"))]
    #[cfg_attr(feature = "contracts", schema(value_type = Object))]
    pub receipt: Value,
    #[cfg_attr(feature = "contracts", ts(type = "Record<string, unknown>"))]
    #[cfg_attr(feature = "contracts", schema(value_type = Object))]
    pub snapshot: Value,
    pub status: String,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct SalesReceiptExport {
    pub content: String,
    pub sha256: String,
    pub document_number: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct SalesReceiptIssueResult {
    pub id: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_SALES_RECEIPT_UNAVAILABLE",
        "The customer receipt is unavailable.",
    )
    .into()
}

fn not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "RECEIPT_NOT_FOUND",
        "Receipt not found in this workspace.",
    )
    .into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

pub async fn lock_sales_receipt_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_customer_receipts,finance_payments,finance_journals,\
         finance_allocations,finance_invoices,finance_parties,finance_periods,\
         finance_sales_number_sequences IN SHARE ROW EXCLUSIVE MODE",
    )
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Immutable copy plus the exact original Treasury and Commerce Sales proof.
/// The receipt image is opaque to callers and to diagnostic output.
#[derive(Clone, PartialEq, Eq)]
pub struct SalesReceiptOriginalSalesWitness {
    image: String,
    pub sales: bool,
}

/// Lock the additional source tables used by the original Sales witness.
/// This belongs in caller source preparation before the first snapshot.
pub async fn lock_sales_receipt_original_sales_sources(c: &mut PgConnection) -> Result<(), Error> {
    sqlx::query(
        "LOCK TABLE commerce_orders,commerce_fulfillments,finance_payment_reversals,\
         finance_financial_events,finance_journal_lines,finance_book_postings,\
         money_transaction_snapshots,command_receipts IN SHARE ROW EXCLUSIVE MODE",
    )
    .execute(&mut *c)
    .await?;
    sqlx::query("LOCK TABLE finance_book_rules,finance_book_account_mappings IN SHARE MODE")
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// Read on the caller's serializable Holding unit after source preparation.
/// A false Sales flag keeps the ordinary Finance Accounting path available.
pub async fn read_sales_receipt_original_sales_witness(
    c: &mut PgConnection,
    company: &CompanyId,
    receipt: &RecordId,
) -> Result<Option<SalesReceiptOriginalSalesWitness>, Error> {
    serializable(c).await?;
    let witness: Option<(String, bool)> = sqlx::query_as(ORIGINAL_SALES_WITNESS_SQL)
        .bind(company.as_str())
        .bind(receipt.as_str())
        .bind(Option::<&str>::None)
        .bind(Option::<&str>::None)
        .bind(true)
        .fetch_optional(&mut *c)
        .await?;
    Ok(witness.map(|(image, sales)| SalesReceiptOriginalSalesWitness { image, sales }))
}

/// Prove original Sales lineage in the proposed workspace before work selection.
/// The caller owns account, assignment, purchase and release checks.
pub async fn sales_receipt_is_original_sales_in_workspace(
    c: &mut PgConnection,
    company: &CompanyId,
    receipt: &RecordId,
    branch: Option<&RecordId>,
    department: Option<&RecordId>,
) -> Result<bool, Error> {
    serializable(c).await?;
    let result = sqlx::query(ORIGINAL_SALES_WITNESS_SQL)
        .bind(company.as_str())
        .bind(receipt.as_str())
        .bind(branch.map(RecordId::as_str))
        .bind(department.map(RecordId::as_str))
        .bind(false)
        .fetch_optional(&mut *c)
        .await?;
    let Some(row) = result else {
        return Ok(false);
    };
    Ok(row.try_get("sales")?)
}

// Keep the original settled Treasury source and the original-payment reversal
// guard together. Neither a caller source label nor a voided payment is proof.
const ORIGINAL_SALES_WITNESS_SQL: &str = r#"
WITH original_receipt AS (
  SELECT p.id, p.company_id, p.status, invoice.id AS invoice_id
  FROM finance_payments p JOIN finance_customer_receipts receipt ON receipt.payment_id=p.id AND receipt.company_id=p.company_id AND receipt.currency=p.currency AND receipt.amount_minor=p.amount_minor AND receipt.issued_by=p.created_by
  JOIN finance_allocations allocation ON allocation.payment_id=p.id AND allocation.company_id=p.company_id AND allocation.amount_minor=p.amount_minor
  JOIN finance_invoices invoice ON invoice.id=allocation.invoice_id AND invoice.company_id=p.company_id AND invoice.party_id=p.party_id AND invoice.currency=p.currency AND invoice.kind='receivable'
  JOIN command_receipts created ON created.record_id=invoice.id AND created.operation='commerce.invoice.settle' AND created.actor_id=p.created_by AND created.authority_json::jsonb->>'companyId'=p.company_id AND created.result_json::jsonb->>'paymentId'=p.id
  JOIN finance_journals journal ON journal.id=p.journal_id AND journal.company_id=p.company_id AND journal.source_type='commerce_payment' AND journal.source_id=p.id AND journal.currency=p.currency AND journal.status IN ('posted','reversed')
  JOIN finance_financial_events captured ON captured.journal_id=journal.id AND captured.company_id=p.company_id AND captured.source_type='commerce_payment' AND captured.source_id=p.id AND captured.legacy_snapshot=0
  JOIN money_transaction_snapshots money ON money.company_id=p.company_id AND money.source_type='finance_payment' AND money.source_id=p.id AND money.amount_kind='settled' AND money.currency=p.currency AND money.currency_scale=2 AND money.amount_units=p.amount_minor
  WHERE receipt.company_id=$1 AND receipt.id=$2 AND p.kind='receipt' AND p.amount_minor>0 AND ((p.status='settled' AND journal.status='posted') OR (p.status='voided' AND journal.status='reversed'))
  AND receipt.snapshot_json::jsonb->>'paymentId'=p.id AND receipt.snapshot_json::jsonb->>'journalId'=p.journal_id
  AND jsonb_array_length(receipt.snapshot_json::jsonb->'allocations')=1
  AND receipt.snapshot_json::jsonb->'allocations' @> jsonb_build_array(jsonb_build_object('invoiceId',invoice.id,'amountMinor',allocation.amount_minor::text))
  AND captured.evidence_json::jsonb->'lines'=(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM finance_journal_lines line WHERE line.journal_id=journal.id)
  AND NOT EXISTS(SELECT 1 FROM finance_allocations other WHERE other.payment_id=p.id AND other.id<>allocation.id)
)
SELECT CASE WHEN $5::boolean THEN to_jsonb(receipt)::text END AS image, EXISTS (
  SELECT 1 FROM original_receipt
  JOIN commerce_fulfillments f ON f.invoice_id=original_receipt.invoice_id
  JOIN commerce_orders o ON o.id=f.order_id
    AND o.company_id=original_receipt.company_id AND o.kind='sales'
    AND ($3::text IS NULL OR o.branch_id=$3)
    AND ($4::text IS NULL OR o.department_id=$4)
  WHERE original_receipt.status='settled' OR EXISTS (
      SELECT 1
      FROM finance_payments payment JOIN finance_payment_reversals reversal ON reversal.payment_id=payment.id
      JOIN command_receipts command ON command.operation='finance.payment.reverse' AND command.record_id=payment.id AND command.actor_id=reversal.reversed_by AND command.authority_json::jsonb->>'companyId'=payment.company_id AND command.result_json::jsonb->>'id'=payment.id AND command.result_json::jsonb->>'status'='voided' AND command.result_json::jsonb->>'reversalJournalId'=reversal.reversal_journal_id
      JOIN finance_journals original ON original.id=payment.journal_id AND original.company_id=payment.company_id AND original.status='reversed'
      JOIN finance_journals correction ON correction.id=reversal.reversal_journal_id AND correction.company_id=payment.company_id AND correction.chart_id=original.chart_id AND correction.currency=original.currency AND correction.source_type='payment_reversal' AND correction.source_id=payment.id AND correction.status='posted'
      JOIN finance_financial_events original_capture ON original_capture.journal_id=original.id AND original_capture.company_id=payment.company_id AND original_capture.source_type=original.source_type AND original_capture.source_id IS NOT DISTINCT FROM original.source_id AND original_capture.legacy_snapshot=0
      JOIN finance_financial_events correction_capture ON correction_capture.journal_id=correction.id AND correction_capture.company_id=payment.company_id AND correction_capture.source_type='payment_reversal' AND correction_capture.source_id=payment.id AND correction_capture.legacy_snapshot=0
      WHERE payment.id=original_receipt.id AND payment.company_id=original_receipt.company_id
      AND payment.status='voided' AND original.reversed_by=reversal.reversed_by AND original.reversed_at=reversal.reversed_at
      AND original_capture.evidence_json::jsonb->'lines'=(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM finance_journal_lines line WHERE line.journal_id=original.id)
      AND correction_capture.evidence_json::jsonb->'lines'=(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.ordinal) FROM finance_journal_lines line WHERE line.journal_id=correction.id)
      AND ((SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=original.id))>=2
      AND ((SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=original.id))=((SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=correction.id))
      AND NOT EXISTS(SELECT 1 FROM finance_journal_lines line LEFT JOIN finance_journal_lines mirror ON mirror.journal_id=correction.id AND mirror.ordinal=line.ordinal WHERE line.journal_id=original.id AND (mirror.id IS NULL OR mirror.account_id<>line.account_id OR (mirror.debit_minor,mirror.credit_minor,mirror.base_debit_minor,mirror.base_credit_minor,mirror.dimension_json) IS DISTINCT FROM (line.credit_minor,line.debit_minor,line.base_credit_minor,line.base_debit_minor,line.dimension_json)))
      AND NOT EXISTS(SELECT 1 FROM finance_book_postings original_book LEFT JOIN finance_book_postings correction_book ON correction_book.primary_journal_id=correction.id AND correction_book.rule_id=original_book.rule_id AND correction_book.company_id=payment.company_id
      LEFT JOIN finance_journals original_secondary ON original_secondary.id=original_book.secondary_journal_id LEFT JOIN finance_journals correction_secondary ON correction_secondary.id=correction_book.secondary_journal_id
      LEFT JOIN finance_book_rules rule ON rule.id=original_book.rule_id WHERE original_book.primary_journal_id=original.id AND (original_book.company_id<>payment.company_id OR correction_book.secondary_journal_id IS NULL OR original_secondary.company_id IS DISTINCT FROM payment.company_id OR original_secondary.chart_id IS DISTINCT FROM correction_secondary.chart_id OR original_secondary.source_type IS DISTINCT FROM 'book_projection' OR original_secondary.source_id IS DISTINCT FROM original.id OR original_secondary.status IS DISTINCT FROM 'reversed' OR original_secondary.reversed_by IS DISTINCT FROM original.reversed_by OR original_secondary.reversed_at IS DISTINCT FROM original.reversed_at OR correction_secondary.company_id IS DISTINCT FROM payment.company_id OR correction_secondary.source_type IS DISTINCT FROM 'book_projection' OR correction_secondary.source_id IS DISTINCT FROM correction.id OR correction_secondary.status IS DISTINCT FROM 'posted' OR rule.status IS DISTINCT FROM 'approved' OR rule.company_id IS DISTINCT FROM payment.company_id OR rule.primary_chart_id IS DISTINCT FROM original.chart_id OR rule.secondary_chart_id IS DISTINCT FROM original_secondary.chart_id OR rule.prepared_by IS NOT DISTINCT FROM rule.reviewed_by
      OR ((SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=original_secondary.id))<>((SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=correction_secondary.id))
      OR EXISTS(SELECT 1 FROM finance_journal_lines line LEFT JOIN finance_journal_lines mirror ON mirror.journal_id=correction_secondary.id AND mirror.ordinal=line.ordinal LEFT JOIN finance_book_account_mappings mapping ON mapping.rule_id=rule.id AND mapping.primary_account_id=(SELECT account_id FROM finance_journal_lines primary_line WHERE primary_line.journal_id=original.id AND primary_line.ordinal=line.ordinal)
      WHERE line.journal_id=original_secondary.id AND (mirror.id IS NULL OR mirror.account_id<>line.account_id OR mapping.secondary_account_id IS DISTINCT FROM line.account_id OR (mirror.debit_minor,mirror.credit_minor,mirror.base_debit_minor,mirror.base_credit_minor) IS DISTINCT FROM (line.credit_minor,line.debit_minor,line.base_credit_minor,line.base_debit_minor)))))
  )
) AS sales
FROM finance_customer_receipts receipt
WHERE receipt.company_id=$1 AND receipt.id=$2
"#;

fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

fn money(value: &str) -> Result<String, Error> {
    let units = value.parse::<i128>().map_err(|_| unavailable())?;
    let negative = units < 0;
    let absolute = units.abs();
    Ok(format!(
        "{}{}.{:02}",
        if negative { "-" } else { "" },
        absolute / 100,
        absolute % 100
    ))
}

fn render_receipt(snapshot: &Value) -> Result<String, Error> {
    let text = |key: &str| -> Result<&str, Error> {
        snapshot
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(unavailable)
    };
    let allocations = snapshot
        .get("allocations")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?;
    let mut rows = String::new();
    let mut allocated = 0i128;
    for allocation in allocations {
        let number = allocation
            .get("invoiceNumber")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?;
        let amount = allocation
            .get("amountMinor")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?;
        allocated = allocated
            .checked_add(amount.parse::<i128>().map_err(|_| unavailable())?)
            .ok_or_else(unavailable)?;
        rows.push_str(&format!(
            "<tr><td>{}</td><td>{}</td></tr>",
            escape_html(number),
            money(amount)?
        ));
    }
    let amount = text("amountMinor")?;
    let total = amount.parse::<i128>().map_err(|_| unavailable())?;
    if total > allocated {
        rows.push_str(&format!(
            "<tr><td>Unallocated customer receipt</td><td>{}</td></tr>",
            money(&(total - allocated).to_string())?
        ));
    }
    Ok(format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Receipt {}</title><style>body{{font-family:Arial,sans-serif;color:#172033;margin:40px}}header{{display:flex;justify-content:space-between}}h1{{font-size:30px}}p{{line-height:1.6}}table{{width:100%;border-collapse:collapse;margin:30px 0}}td,th{{padding:12px;border-bottom:1px solid #ddd;text-align:left}}td:last-child,th:last-child{{text-align:right}}.total{{text-align:right;font-size:22px}}footer{{font-size:12px;color:#555}}@page{{size:A4;margin:15mm}}@media print{{body{{margin:0}}}}</style></head><body><header><div><h2>{}</h2><p>Received from<br><strong>{}</strong><br>{}</p></div><div><h1>Receipt</h1><p>{}<br>{}</p></div></header><table><thead><tr><th>Invoice</th><th>Amount ({})</th></tr></thead><tbody>{}</tbody></table><p class=\"total\">Received {} {}</p><p>Payment reference: {}</p><footer>This receipt records posted customer money. VAT documents are issued separately. Issued copies retain their original contents; check the receipt record for subsequent cancellation.</footer></body></html>",
        escape_html(text("documentNumber")?),
        escape_html(text("companyName")?),
        escape_html(text("customerName")?),
        escape_html(text("customerCode")?),
        escape_html(text("documentNumber")?),
        escape_html(text("date")?),
        escape_html(text("currency")?),
        rows,
        escape_html(text("currency")?),
        money(amount)?,
        escape_html(text("bankReference")?),
    ))
}

const RECEIPT_SCOPE: &str = "NOT EXISTS(SELECT 1 FROM finance_allocations mixed WHERE mixed.payment_id=r.payment_id AND (mixed.company_id<>r.company_id OR (mixed.invoice_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_invoices linked WHERE linked.id=mixed.invoice_id AND linked.company_id=r.company_id)))) \
    AND (($3::text IS NULL AND $4::text IS NULL) OR (\
    EXISTS(SELECT 1 FROM finance_allocations a WHERE a.payment_id=r.payment_id AND a.company_id=r.company_id) \
    AND NOT EXISTS(SELECT 1 FROM finance_allocations a JOIN finance_invoices i ON i.id=a.invoice_id AND i.company_id=r.company_id \
      WHERE a.payment_id=r.payment_id AND a.company_id=r.company_id AND NOT (\
        EXISTS(SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id \
          WHERE f.invoice_id=i.id AND o.company_id=i.company_id AND o.kind='sales' \
            AND ($3::text IS NULL OR o.branch_id=$3) \
            AND ($4::text IS NULL OR o.department_id=$4))))))";

pub async fn read_customer_receipt(
    c: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    id: &str,
) -> Result<Option<SalesReceiptRead>, Error> {
    serializable(c).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT r.id,r.company_id,r.payment_id,r.document_number,r.receipt_date,r.currency,\
         r.amount_minor,r.snapshot_json,r.export_sha256,r.issued_by,r.issued_at,\
         p.status payment_status,p.version payment_version,\
         erpx_finance_field_payment_owned(r.payment_id) field_owned \
         FROM finance_customer_receipts r \
         JOIN finance_payments p ON p.id=r.payment_id AND p.company_id=r.company_id \
         WHERE r.id=$1 AND r.company_id=$2 AND ({RECEIPT_SCOPE})"
    )))
    .bind(id)
    .bind(company)
    .bind(branch)
    .bind(department)
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    if row.try_get::<bool, _>("field_owned")? {
        // The Field receipt workspace admits Company-scope Finance only.
        // Scoped callers receive the same result as an absent receipt.
        if branch.is_some() || department.is_some() {
            return Ok(None);
        }
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "NATIVE_FINANCE_RECEIPT_REQUIRED",
            "Use the native Field receipt interface. Native confirmation retains its issued copy.",
        )
        .into());
    }
    let snapshot_json: String = row.try_get("snapshot_json")?;
    let snapshot = serde_json::from_str(&snapshot_json).map_err(|_| unavailable())?;
    let payment_status: String = row.try_get("payment_status")?;
    let status = if matches!(payment_status.as_str(), "cancelled" | "reversed" | "voided") {
        "cancelled"
    } else {
        "issued"
    };
    let receipt = json!({
        "id": row.try_get::<String, _>("id")?,
        "company_id": row.try_get::<String, _>("company_id")?,
        "payment_id": row.try_get::<String, _>("payment_id")?,
        "document_number": row.try_get::<String, _>("document_number")?,
        "receipt_date": row.try_get::<String, _>("receipt_date")?,
        "currency": row.try_get::<String, _>("currency")?,
        "amount_minor": row.try_get::<i64, _>("amount_minor")?,
        "snapshot_json": snapshot_json,
        "export_sha256": row.try_get::<String, _>("export_sha256")?,
        "issued_by": row.try_get::<String, _>("issued_by")?,
        "issued_at": row.try_get::<i64, _>("issued_at")?,
        "payment_status": payment_status,
        "payment_version": row.try_get::<i64, _>("payment_version")?,
    });
    Ok(Some(SalesReceiptRead {
        sha256: row.try_get("export_sha256")?,
        receipt,
        snapshot,
        status: status.into(),
    }))
}

pub async fn export_customer_receipt(
    c: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    id: &str,
) -> Result<Option<SalesReceiptExport>, Error> {
    let Some(_) = read_customer_receipt(c, company, branch, department, id).await? else {
        return Ok(None);
    };
    let row = sqlx::query(
        "SELECT export_html,export_sha256,document_number FROM finance_customer_receipts \
         WHERE id=$1 AND company_id=$2",
    )
    .bind(id)
    .bind(company)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(not_found)?;
    Ok(Some(SalesReceiptExport {
        content: row.try_get("export_html")?,
        sha256: row.try_get("export_sha256")?,
        document_number: row.try_get("document_number")?,
    }))
}

fn replay_bound(
    operation: &str,
    actor_id: &str,
    record_id: &str,
    authority_json: &str,
    actor: &SalesInvoiceCommandActor,
    expected_operation: &str,
    payment_id: &str,
) -> bool {
    if operation != expected_operation
        || actor_id != actor.user_id
        || record_id != payment_id
    {
        return false;
    }
    let Ok(authority) = serde_json::from_str::<Value>(authority_json) else {
        return false;
    };
    let text = |key: &str| authority.get(key).and_then(Value::as_str);
    text("companyId") == Some(actor.company_id.as_str())
        && text("assignmentId") == Some(actor.assignment_id.as_str())
}

pub async fn issue_customer_receipt(
    c: &mut PgConnection,
    actor: &SalesInvoiceCommandActor,
    command: &CommandKey,
    payment_id: &str,
    now: i64,
) -> Result<SalesReceiptIssueResult, Error> {
    serializable(c).await?;
    if payment_id.is_empty()
        || payment_id.chars().count() > 200
        || actor.company_id.is_empty()
        || actor.user_id.is_empty()
        || actor.assignment_id.is_empty()
        || actor.branch_id.is_some()
        || actor.department_id.is_some()
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_SCOPE_REQUIRED",
            "Use a Company Finance assignment to issue a customer receipt.",
        )
        .into());
    }
    let field_owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_payments p WHERE p.id=$1 AND p.company_id=$2 \
         AND erpx_finance_field_payment_owned(p.id)) \
         OR EXISTS(SELECT 1 FROM finance_customer_receipts r WHERE r.payment_id=$1 AND r.company_id=$2 \
         AND erpx_finance_field_payment_owned(r.payment_id))",
    )
    .bind(payment_id)
    .bind(&actor.company_id)
    .fetch_one(&mut *c)
    .await?;
    if field_owned {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "NATIVE_FINANCE_RECEIPT_REQUIRED",
            "Use the native Field receipt interface.",
        )
        .into());
    }
    let input = SalesReceiptIssueInput {
        payment_id: payment_id.into(),
    };
    let input_json = serde_json::to_string(&input).map_err(|_| unavailable())?;
    let operation = "finance.customer-receipt.issue";
    let request_hash = fingerprint(actor, operation, payment_id, &input_json);
    let authority = authority_json(actor);
    let existing = sqlx::query(
        "SELECT operation,actor_id,record_id,authority_json,request_hash,result_json \
         FROM command_receipts WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    if let Some(row) = existing {
        let saved: String = row.try_get("request_hash")?;
        let bound = replay_bound(
            &row.try_get::<String, _>("operation")?,
            &row.try_get::<String, _>("actor_id")?,
            &row.try_get::<String, _>("record_id")?,
            &row.try_get::<String, _>("authority_json")?,
            actor,
            operation,
            payment_id,
        );
        if saved != request_hash || !bound {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to a different request.",
            )
            .into());
        }
        let raw: Option<String> = row.try_get("result_json")?;
        return raw
            .and_then(|value| serde_json::from_str::<SalesReceiptIssueResult>(&value).ok())
            .ok_or_else(unavailable);
    }
    let already: Option<String> = sqlx::query_scalar(
        "SELECT id FROM finance_customer_receipts WHERE payment_id=$1 AND company_id=$2",
    )
    .bind(payment_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *c)
    .await?;
    if let Some(id) = already {
        let result = SalesReceiptIssueResult { id };
        receipt(
            c,
            actor,
            &authority,
            command.as_str(),
            operation,
            &request_hash,
            payment_id,
            &serde_json::to_value(&result).map_err(|_| unavailable())?,
            1,
            now,
        )
        .await?;
        return Ok(result);
    }
    let payment = sqlx::query(
        "SELECT p.id,p.payment_number,p.payment_date,p.currency,p.amount_minor,p.version,p.journal_id,\
         party.name customer_name,party.code customer_code \
         FROM finance_payments p \
         JOIN finance_journals j ON j.id=p.journal_id AND j.company_id=p.company_id \
         JOIN finance_parties party ON party.id=p.party_id AND party.company_id=p.company_id \
         WHERE p.id=$1 AND p.company_id=$2 AND p.kind='receipt' AND p.status='settled' \
           AND j.status='posted' AND NOT erpx_finance_field_payment_owned(p.id) \
           AND NOT EXISTS(SELECT 1 FROM finance_allocations mixed WHERE mixed.payment_id=p.id AND (mixed.company_id<>p.company_id OR (mixed.invoice_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_invoices linked WHERE linked.id=mixed.invoice_id AND linked.company_id=p.company_id)))) \
         FOR UPDATE OF p",
    )
    .bind(payment_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| {
        BusinessError::new(
            FailureKind::Conflict,
            "POSTED_RECEIPT_REQUIRED",
            "A settled customer receipt with a posted journal is required.",
        )
    })?;
    let after_lock: Option<String> = sqlx::query_scalar(
        "SELECT id FROM finance_customer_receipts WHERE payment_id=$1 AND company_id=$2",
    )
    .bind(payment_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *c)
    .await?;
    if let Some(id) = after_lock {
        let result = SalesReceiptIssueResult { id };
        receipt(
            c,
            actor,
            &authority,
            command.as_str(),
            operation,
            &request_hash,
            payment_id,
            &serde_json::to_value(&result).map_err(|_| unavailable())?,
            1,
            now,
        )
        .await?;
        return Ok(result);
    }
    let payment_date: String = payment.try_get("payment_date")?;
    let currency: String = payment.try_get("currency")?;
    let amount_minor: i64 = payment.try_get("amount_minor")?;
    let payment_version: i64 = payment.try_get("version")?;
    let payment_number: String = payment.try_get("payment_number")?;
    let journal_id: String = payment.try_get("journal_id")?;
    let customer_name: String = payment.try_get("customer_name")?;
    let customer_code: String = payment.try_get("customer_code")?;
    let allocations = sqlx::query(
        "SELECT i.id invoice_id,i.invoice_number,a.amount_minor \
         FROM finance_allocations a JOIN finance_invoices i ON i.id=a.invoice_id AND i.company_id=a.company_id \
         WHERE a.payment_id=$1 AND a.company_id=$2 ORDER BY a.created_at,a.id",
    )
    .bind(payment_id)
    .bind(&actor.company_id)
    .fetch_all(&mut *c)
    .await?;
    let company_name: String = sqlx::query_scalar(
        "SELECT display_name FROM organization_nodes WHERE id=$1 AND kind='company'",
    )
    .bind(&actor.company_id)
    .fetch_optional(&mut *c)
    .await?
    .unwrap_or_else(|| actor.company_id.clone());
    let number: String = sqlx::query_scalar("SELECT erpx_sales_document_number($1,'RC',$2)")
        .bind(&actor.company_id)
        .bind(&payment_date)
        .fetch_one(&mut *c)
        .await?;
    let allocation_values = allocations
        .iter()
        .map(|row| {
            Ok(json!({
                "invoiceId": row.try_get::<String, _>("invoice_id")?,
                "invoiceNumber": row.try_get::<String, _>("invoice_number")?,
                "amountMinor": row.try_get::<i64, _>("amount_minor")?.to_string(),
            }))
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    let snapshot = json!({
        "schema": "finance.customer-receipt.v1",
        "documentNumber": number,
        "companyName": company_name,
        "customerName": customer_name,
        "customerCode": customer_code,
        "date": payment_date,
        "currency": currency,
        "amountMinor": amount_minor.to_string(),
        "paymentId": payment_id,
        "paymentVersion": payment_version,
        "bankReference": payment_number,
        "journalId": journal_id,
        "allocations": allocation_values,
    });
    let html = render_receipt(&snapshot)?;
    let sha256 = {
        let mut hasher = Sha256::new();
        hasher.update(html.as_bytes());
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let id = format!("customer-receipt-{payment_id}");
    sqlx::query(
        "INSERT INTO finance_customer_receipts(id,company_id,payment_id,document_number,receipt_date,\
         currency,amount_minor,snapshot_json,export_html,export_sha256,issued_by,issued_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    )
    .bind(&id)
    .bind(&actor.company_id)
    .bind(payment_id)
    .bind(&number)
    .bind(&payment_date)
    .bind(&currency)
    .bind(amount_minor)
    .bind(snapshot.to_string())
    .bind(&html)
    .bind(&sha256)
    .bind(&actor.user_id)
    .bind(now)
    .execute(&mut *c)
    .await?;
    let result = SalesReceiptIssueResult { id };
    receipt(
        c,
        actor,
        &authority,
        command.as_str(),
        operation,
        &request_hash,
        payment_id,
        &serde_json::to_value(&result).map_err(|_| unavailable())?,
        1,
        now,
    )
    .await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> SalesInvoiceCommandActor {
        SalesInvoiceCommandActor {
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            role: "finance".into(),
            session_id: "session-1".into(),
            revision: 1,
            assignment_version: 1,
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            scope_kind: "company".into(),
            scope_node_id: "company-1".into(),
            iam_json: "{}".into(),
        }
    }

    fn authority(company: &str, assignment: &str) -> String {
        json!({"companyId": company, "assignmentId": assignment}).to_string()
    }

    #[test]
    fn replay_bound_accepts_same_tenant_actor_operation_and_record() {
        assert!(replay_bound(
            "finance.customer-receipt.issue",
            "user-1",
            "pay-1",
            &authority("company-1", "assign-1"),
            &actor(),
            "finance.customer-receipt.issue",
            "pay-1",
        ));
    }

    #[test]
    fn replay_bound_rejects_mismatched_binding_or_legacy_authority() {
        let actor = actor();
        let good = authority("company-1", "assign-1");
        let op = "finance.customer-receipt.issue";
        assert!(!replay_bound("finance.other", "user-1", "pay-1", &good, &actor, op, "pay-1"));
        assert!(!replay_bound(op, "user-2", "pay-1", &good, &actor, op, "pay-1"));
        assert!(!replay_bound(op, "user-1", "pay-2", &good, &actor, op, "pay-1"));
        assert!(!replay_bound(
            op,
            "user-1",
            "pay-1",
            &authority("company-2", "assign-1"),
            &actor,
            op,
            "pay-1"
        ));
        assert!(!replay_bound(
            op,
            "user-1",
            "pay-1",
            &authority("company-1", "assign-2"),
            &actor,
            op,
            "pay-1"
        ));
        assert!(!replay_bound(op, "user-1", "pay-1", "{}", &actor, op, "pay-1"));
        assert!(!replay_bound(op, "user-1", "pay-1", "not-json", &actor, op, "pay-1"));
    }
}
