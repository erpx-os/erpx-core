//! Native Finance tax workspace reads for the seven TsOnly GET arms of
//! the finance catch-all: `tax-identities`, `withholding`,
//! `thai-documents/{id}`, `tax-register`, `tax-entries/{id}`,
//! `vat-corrections/{id}` and `vat-packages/{id}`.
//!
//! Owner successors of the TS chains in `adapters/finance-tax-identities.ts`,
//! `adapters/finance-withholding.ts`, `adapters/finance-thai-documents.ts`
//! and `adapters/finance-tax-register.ts`. Each reader re-executes the
//! registered `native_finance_read_sql` plans the TS repository ports bind,
//! in the TS order and with the TS binds, and applies the TS application
//! shaping (document without `export_html`, parsed snapshots, correction
//! `previous` split, withholding invoice-line enrichment, VAT
//! reconciliation). Application-only shaping that needs no SQL (the Thai
//! rule pack, month dates, the register digest) is ported beside the reads.
//!
//! Gates mirror the TS wrappers: `withFinancePurchasedRead` on
//! `finance.tax` (history purpose; the shared-configuration reference read
//! for tax identities) plus `finance.read`, and Company tax authority
//! (no branch/department assignment) where the TS application requires it
//! (`requireCompanyTaxAuthority`); the VAT register family requires only
//! `finance.read`. The composition backend witnesses those facts through
//! [`FinanceTaxReadFacts`] and this module rechecks them before reading.
//! The tax-identities `signatures` list is Files-owned (the TS
//! `taxSignatureWorkspace` native transport), so the caller supplies that
//! already-read value; every other field is read here.
//!
//! Each plan executes verbatim on the caller's serializable unit; only
//! the `?` placeholder is renumbered to Postgres `$n` form (the plans
//! used here carry no `?` inside string literals).
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    FINANCE_RD_TAX_SOURCE_VERSION_BILLING, FINANCE_RD_TAX_SOURCE_VERSION_INVOICE,
    FINANCE_RD_WITHHOLDING_WORKSPACE_ACCOUNTS, FINANCE_RD_WITHHOLDING_WORKSPACE_ASSESSMENTS,
    FINANCE_RD_WITHHOLDING_WORKSPACE_ASSESSMENTS_PAYMENT,
    FINANCE_RD_WITHHOLDING_WORKSPACE_DOCUMENTS, FINANCE_RD_WITHHOLDING_WORKSPACE_DOCUMENTS_PAYMENT,
    RD_FIN4_PAYMENT_ROW, RD_TAX_CHART, RD_TAX_CORRECTION, RD_TAX_CURRENT_ENTRY, RD_TAX_ENTRY,
    RD_TAX_IDENTITY_LIST, RD_TAX_IDENTITY_PARTY_LIST, RD_TAX_PACKAGE,
    RD_TAX_PENDING_CORRECTION_COUNT, RD_TAX_PROFILES, RD_TAX_REGISTER_CORRECTION_DETAIL_ROWS,
    RD_TAX_REGISTER_ENTRY_HISTORY, RD_TAX_REGISTER_JSON, RD_TAX_REGISTER_MISSING_SOURCES,
    RD_TAX_REGISTER_PACKAGE_EVENTS, RD_TAX_REGISTER_RECONCILIATION_ROWS,
    RD_TAX_REGISTER_WORKSPACE_CANDIDATES, RD_TAX_REGISTER_WORKSPACE_CORRECTIONS,
    RD_TAX_REGISTER_WORKSPACE_ENTRIES, RD_TAX_REGISTER_WORKSPACE_PACKAGES,
    RD_THAI_DOCUMENT_CHANGES, RD_THAI_DOCUMENT_EVENTS, RD_THAI_DOCUMENT_IDENTITIES,
    RD_THAI_DOCUMENT_POINT, RD_THAI_PARTY_FROM_INVOICE, RD_THAI_PARTY_FROM_PAYMENT,
    RD_WITHHOLDING_WORKSPACE_IDENTITIES, RD_WITHHOLDING_WORKSPACE_INVOICES, read_statement,
};
use erpx_commerce_server::public::native_commerce_read_sql::read_statement as commerce_read_statement;

/// Commerce-owned return-version read kind (commerce
/// `adapters::native_commerce_read_sql::RD_RETURN_VERSION_BY_COMPANY` is not
/// re-exported through commerce's public module; resolve by kind string).
const RD_RETURN_VERSION_BY_COMPANY: &str = "commerce_rd_return_version_by_company";

type Error = PgTransactionError<BusinessError>;

/// Permission, purchase and Company-scope facts for the tax reads.
/// `company_scoped` is the TS `requireCompanyTaxAuthority` witness: the
/// assignment carries neither a branch nor a department. For tax
/// identities `read.purchased` witnesses the shared-configuration
/// reference read (any Finance reference capability), exactly like the
/// TS `withFinancePurchasedRead(..., "finance.accounting", true)` gate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceTaxReadFacts {
    pub read: ReadFacts,
    pub company_scoped: bool,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_TAX_WORKSPACE_UNAVAILABLE",
        "The Finance tax workspace is unavailable.",
    )
    .into()
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn invalid(message: &'static str) -> Error {
    BusinessError::invalid("FINANCE_TAX_WORKSPACE_QUERY_INVALID", message).into()
}

fn not_found(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::NotFound, code, message).into()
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

/// Snapshot lock for the tables the tax workspace plans scan. SHARE mode
/// matches the sibling owner reads (no writer ownership is taken).
pub async fn lock_finance_tax_workspace_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_tax_identities,finance_parties,finance_withholding_assessments,finance_payments,finance_issued_thai_documents,finance_thai_document_events,finance_thai_document_changes,finance_accounts,finance_charts,finance_invoices,finance_journals,finance_journal_lines,finance_invoice_line_versions,finance_accounting_profiles,finance_current_tax_entries,finance_tax_entries,finance_vat_corrections,finance_statutory_packages,finance_statutory_package_events,finance_billing_corrections,commerce_returns IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn valid_company(company: &str) -> Result<(), Error> {
    if company.is_empty() || company.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

fn valid_id(id: &str) -> Result<(), Error> {
    if id.is_empty() || id.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

/// TS gate order shared by the tax family: `finance.read`, then the
/// purchased read (history purpose). When package enforcement is
/// disabled the purchase fact is ignored, exactly like
/// `withFinancePurchasedRead` in the TypeScript adapter.
fn read_authorized(facts: &FinanceTaxReadFacts) -> Result<(), Error> {
    if !facts.read.has_permission {
        return Err(forbidden(
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    if !facts.read.enforcement_disabled && !facts.read.purchased {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "An accounting product or included foundation is required.",
        ));
    }
    Ok(())
}

/// Company tax authority on top of the read gate: the TS
/// `requireCompanyTaxAuthority` scope check.
fn company_authorized(facts: &FinanceTaxReadFacts) -> Result<(), Error> {
    read_authorized(facts)?;
    if !facts.company_scoped {
        return Err(forbidden(
            "COMPANY_TAX_AUTHORITY_REQUIRED",
            "Use a Company Finance assignment for statutory identities and documents.",
        ));
    }
    Ok(())
}

/// The `thaiFinanceTaxPack` constant ported from
/// `modules/finance/ui/src/lib/thai-finance-tax-pack.ts`.
fn rule_pack() -> Value {
    serde_json::json!({
        "adapter": "thai-domestic-nonpayroll-wht-v1",
        "version": "TH-WHT-2026-10-03-r1",
        "effectiveFrom": "2026-01-01",
        "effectiveTo": "2026-12-31",
        "currency": "THB",
        "filingMode": "ordinary",
        "certified": false,
        "sources": [
            {"kind": "ordinary_rates", "url": "https://www.rd.go.th/3479.html", "sha256": "fc34cd223117287b961d06f48d0115748b8dd7133b0fbe1d12f5517083ef2d46"},
            {"kind": "certificate_timing", "url": "https://www.rd.go.th/5937.html", "sha256": "7c4b70b52f97b39e371284cdfdcab9f75b56a44b27cadd549bdf9934221e882a"},
            {"kind": "certificate_form", "url": "https://www.rd.go.th/3171.html", "sha256": "7c0d649d21615722f9a749183ce124bfd21a633c36b701a97c6921d7935e8731"},
            {"kind": "tax_invoice", "url": "https://www.rd.go.th/5208.html", "sha256": "2ea37b8583d096e90dea6d56290bd24e1ec8eb4dbb40f8f972a73f06cff2ad56"},
            {"kind": "vat_rate_through_2026", "url": "https://www.rd.go.th/fileadmin/user_upload/kormor/newlaw/dc799.pdf", "sha256": "796b9aff527081720587dcf5b378833eb09bac731c3cc941fea382ce18302ba3"},
            {"kind": "vat_rate_extension_2027", "url": "https://www.rd.go.th/fileadmin/user_upload/kormor/newlaw/dc807.pdf", "sha256": "a4e0c55a2324397af4079317d2a5138fa075fcd87eb9348771742ed7ad6dab70"}
        ],
        "ordinaryVat": {"effectiveFrom": "2025-10-01", "effectiveTo": "2027-09-30", "rateBps": 700},
        "rates": {
            "service": {"label": "ค่าบริการอื่น", "section": "40(8)", "rateBps": 300, "orderClause": "12/1"},
            "hire_of_work": {"label": "ค่าจ้างทำของ", "section": "40(7)/(8)", "rateBps": 300, "orderClause": "8"},
            "professional": {"label": "ค่าวิชาชีพอิสระ", "section": "40(6)", "rateBps": 300, "orderClause": "7"},
            "rent": {"label": "ค่าเช่าทรัพย์สิน", "section": "40(5)", "rateBps": 500, "orderClause": "6"},
            "advertising": {"label": "ค่าโฆษณา", "section": "40(8)", "rateBps": 200, "orderClause": "10"},
            "transport": {"label": "ค่าขนส่งที่มิใช่ค่าโดยสารสาธารณะ", "section": "40(8)", "rateBps": 100, "orderClause": "12/4"},
            "non_life_insurance": {"label": "เบี้ยประกันวินาศภัย", "section": "40(8)", "rateBps": 100, "orderClause": "12/3"},
            "goods": {"label": "ซื้อสินค้าทั่วไปที่ไม่เข้ารายการเฉพาะตามคำสั่ง", "section": "40(8)", "rateBps": 0, "orderClause": "ordinary_goods_outside_list"},
            "hotel_restaurant": {"label": "ค่าบริการโรงแรมหรือภัตตาคาร", "section": "40(8)", "rateBps": 0, "orderClause": "12/1_exclusion"},
            "public_transport": {"label": "ค่าโดยสารสำหรับการขนส่งสาธารณะ", "section": "40(8)", "rateBps": 0, "orderClause": "12/4_exclusion"}
        }
    })
}

/// Renumber plan `?` placeholders to Postgres `$n`. The plans used here
/// carry no `?` inside string literals, so a positional rewrite is exact.
fn postgres_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut position = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            position += 1;
            out.push('$');
            out.push_str(&position.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse(value: String) -> Result<Value, Error> {
    serde_json::from_str(&value).map_err(|_| unavailable())
}

/// Execute one registered plan SQL text whose binds are all text (or null).
async fn json_rows_sql(
    c: &mut PgConnection,
    sql: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let wrapped = format!("SELECT to_jsonb(t)::text FROM ({}) t", postgres_sql(sql));
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(wrapped));
    for bind in binds {
        statement = statement.bind(*bind);
    }
    statement
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse)
        .collect()
}

/// Execute a Finance read plan whose binds are all text (or null).
async fn json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    json_rows_sql(c, plan.sql, binds).await
}

async fn json_first(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Option<Value>, Error> {
    Ok(json_rows(c, kind, binds).await?.into_iter().next())
}

fn text_field<'a>(row: &'a Value, field: &str) -> Result<&'a str, Error> {
    row.get(field)
        .and_then(Value::as_str)
        .ok_or_else(unavailable)
}

fn text_field_opt<'a>(row: &'a Value, field: &str) -> Option<&'a str> {
    row.get(field).and_then(Value::as_str)
}

fn number_field(row: &Value, field: &str) -> Result<i64, Error> {
    match row.get(field) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value as i64))
            .ok_or_else(unavailable),
        Some(Value::String(text)) => text.parse().map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

/// Lowercase hex SHA-256 of the JSON text, exactly like the TS
/// `digest`/`taxSourceDigest` helper over `JSON.stringify(value)`
/// (the same reserialization the sibling period-close port uses).
fn json_digest(value: &Value) -> String {
    let text = serde_json::to_string(value).unwrap_or_default();
    let digest = Sha256::digest(text.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// The TS `month` zod shape: `YYYY-MM` with a real month.
pub fn valid_month(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && bytes[..4].iter().all(|byte| byte.is_ascii_digit())
        && bytes[5].is_ascii_digit()
        && bytes[6].is_ascii_digit()
        && matches!(
            &value[5..],
            "01" | "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "10" | "11" | "12"
        )
}

/// The TS `monthDates` port: first and last calendar day of the month.
pub fn month_dates(value: &str) -> Result<(String, String), Error> {
    if !valid_month(value) {
        return Err(invalid("filingMonth must be a YYYY-MM month."));
    }
    let year: i64 = value[..4].parse().map_err(|_| unavailable())?;
    let month: u32 = value[5..].parse().map_err(|_| unavailable())?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        _ => 28,
    };
    Ok((format!("{value}-01"), format!("{value}-{days:02}")))
}

/// Tax-identity workspace: the Company's statutory identities, its active
/// legal parties and the Files-owned signature workspace supplied by the
/// caller, plus the Thai rule pack, exactly as the TS
/// `taxIdentityWorkspace` returned them.
pub async fn read_finance_tax_identity_workspace(
    c: &mut PgConnection,
    company: &str,
    facts: &FinanceTaxReadFacts,
    signatures: Value,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    company_authorized(facts)?;
    let identities = json_rows(c, RD_TAX_IDENTITY_LIST, &[Some(company)]).await?;
    let parties = json_rows(c, RD_TAX_IDENTITY_PARTY_LIST, &[Some(company)]).await?;
    Ok(serde_json::json!({
        "identities": identities,
        "parties": parties,
        "signatures": signatures,
        "rulePack": rule_pack(),
    }))
}

/// The lane-3 current invoice-line statement (`native_lane_3/postgres.rs`),
/// the same read the TS `currentInvoiceLines` transport executes.
const INVOICE_LINES_SQL: &str = "SELECT to_jsonb(l)::text FROM (SELECT * FROM finance_invoice_line_versions WHERE invoice_id=$1 AND company_id=$2 AND source_version=$3 ORDER BY ordinal) l";

/// One invoice's current lines projected to the four fields the TS
/// withholding application keeps (`id`, `description`, `subtotal_minor`,
/// `tax_minor`); an empty revision falls back to the invoice header line,
/// exactly like the TS workspace shaping.
async fn withholding_invoice_lines(
    c: &mut PgConnection,
    company: &str,
    invoice: &Value,
) -> Result<Value, Error> {
    let id = text_field(invoice, "id")?;
    let revision = number_field(invoice, "line_revision")?;
    let rows = sqlx::query_scalar::<_, String>(INVOICE_LINES_SQL)
        .bind(id)
        .bind(company)
        .bind(revision)
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse)
        .collect::<Result<Vec<Value>, Error>>()?;
    if rows.is_empty() {
        return Ok(serde_json::json!([{
            "id": format!("{}:header:{}", id, revision),
            "description": text_field(invoice, "invoice_number")?,
            "subtotal_minor": invoice.get("subtotal_minor").cloned().ok_or_else(unavailable)?,
            "tax_minor": invoice.get("tax_minor").cloned().ok_or_else(unavailable)?,
        }]));
    }
    let mut lines = Vec::with_capacity(rows.len());
    for row in &rows {
        lines.push(serde_json::json!({
            "id": text_field(row, "id")?,
            "description": text_field(row, "description")?,
            "subtotal_minor": row.get("subtotal_minor").cloned().ok_or_else(unavailable)?,
            "tax_minor": row.get("tax_minor").cloned().ok_or_else(unavailable)?,
        }));
    }
    Ok(Value::Array(lines))
}

/// Withholding workspace: approved identities, assessments and issued
/// documents (the payment-scoped variants when `payment_id` is given),
/// liability accounts, the payment itself and its party's open payable
/// invoices enriched with current lines, plus the Thai rule pack,
/// exactly as the TS `withholdingWorkspace` returned them.
pub async fn read_finance_withholding_workspace(
    c: &mut PgConnection,
    company: &str,
    payment_id: Option<&str>,
    facts: &FinanceTaxReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    if let Some(payment) = payment_id {
        valid_id(payment)?;
    }
    company_authorized(facts)?;
    let identities = json_rows(c, RD_WITHHOLDING_WORKSPACE_IDENTITIES, &[Some(company)]).await?;
    let (assessments, documents) = match payment_id {
        Some(payment) => (
            json_rows(
                c,
                FINANCE_RD_WITHHOLDING_WORKSPACE_ASSESSMENTS_PAYMENT,
                &[Some(company), Some(payment)],
            )
            .await?,
            json_rows(
                c,
                FINANCE_RD_WITHHOLDING_WORKSPACE_DOCUMENTS_PAYMENT,
                &[Some(company), Some(payment)],
            )
            .await?,
        ),
        None => (
            json_rows(
                c,
                FINANCE_RD_WITHHOLDING_WORKSPACE_ASSESSMENTS,
                &[Some(company)],
            )
            .await?,
            json_rows(
                c,
                FINANCE_RD_WITHHOLDING_WORKSPACE_DOCUMENTS,
                &[Some(company)],
            )
            .await?,
        ),
    };
    let accounts = json_rows(
        c,
        FINANCE_RD_WITHHOLDING_WORKSPACE_ACCOUNTS,
        &[Some(company)],
    )
    .await?;
    let payment = match payment_id {
        Some(payment) => {
            json_first(c, RD_FIN4_PAYMENT_ROW, &[Some(payment), Some(company)]).await?
        }
        None => None,
    };
    let mut invoices = Vec::new();
    if let Some(payment_row) = &payment {
        let party = text_field(payment_row, "party_id")?;
        for invoice in json_rows(
            c,
            RD_WITHHOLDING_WORKSPACE_INVOICES,
            &[Some(company), Some(party)],
        )
        .await?
        {
            let lines = withholding_invoice_lines(c, company, &invoice).await?;
            let mut enriched = invoice.clone();
            if let Value::Object(map) = &mut enriched {
                map.insert("lines".to_owned(), lines);
            }
            invoices.push(enriched);
        }
    }
    Ok(serde_json::json!({
        "identities": identities,
        "assessments": assessments,
        "documents": documents,
        "accounts": accounts,
        "payment": payment,
        "invoices": invoices,
        "rulePack": rule_pack(),
    }))
}

/// Thai document detail: the issued document without its retained HTML,
/// its parsed snapshot, the source party, events, changes and the
/// approved identities, exactly as the TS `thaiDocumentDetail` returned
/// them. A missing document is the TS `THAI_DOCUMENT_NOT_FOUND` 404.
pub async fn read_finance_thai_document_detail(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    facts: &FinanceTaxReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    valid_id(id)?;
    company_authorized(facts)?;
    let document = json_first(c, RD_THAI_DOCUMENT_POINT, &[Some(id), Some(company)])
        .await?
        .ok_or_else(|| {
            not_found(
                "THAI_DOCUMENT_NOT_FOUND",
                "The issued document was not found in this Company.",
            )
        })?;
    let events = json_rows(c, RD_THAI_DOCUMENT_EVENTS, &[Some(id), Some(company)]).await?;
    let changes = json_rows(c, RD_THAI_DOCUMENT_CHANGES, &[Some(id), Some(company)]).await?;
    let identities = json_rows(c, RD_THAI_DOCUMENT_IDENTITIES, &[Some(company)]).await?;
    let (kind, source_id) = match text_field_opt(&document, "payment_id").filter(|s| !s.is_empty())
    {
        Some(payment) => (RD_THAI_PARTY_FROM_PAYMENT, Some(payment)),
        None => (
            RD_THAI_PARTY_FROM_INVOICE,
            text_field_opt(&document, "invoice_id").filter(|s| !s.is_empty()),
        ),
    };
    let source_party_id = json_first(c, kind, &[source_id, Some(company)])
        .await?
        .and_then(|row| text_field_opt(&row, "party_id").map(str::to_owned));
    let snapshot_text = text_field(&document, "snapshot_json")?;
    let snapshot: Value = serde_json::from_str(snapshot_text).map_err(|_| unavailable())?;
    let mut shaped = document.clone();
    if let Value::Object(map) = &mut shaped {
        map.remove("export_html");
    }
    Ok(serde_json::json!({
        "document": shaped,
        "snapshot": snapshot,
        "sourcePartyId": source_party_id,
        "events": events,
        "changes": changes,
        "identities": identities,
    }))
}

/// VAT reconciliation for one chart and month range, exactly like the TS
/// `vatReconciliation`: ledger-versus-register rows (the plan bound four
/// times), the missing-source count (bound three times) and the pending
/// correction count; ready only when nothing is missing, nothing is
/// pending and every account agrees.
async fn vat_reconciliation(
    c: &mut PgConnection,
    company: &str,
    chart: &str,
    start: &str,
    end: &str,
) -> Result<Value, Error> {
    let mut binds = Vec::with_capacity(16);
    for _ in 0..4 {
        binds.extend([Some(company), Some(chart), Some(start), Some(end)]);
    }
    let rows = json_rows(c, RD_TAX_REGISTER_RECONCILIATION_ROWS, &binds).await?;
    let mut binds = Vec::with_capacity(12);
    for _ in 0..3 {
        binds.extend([Some(company), Some(chart), Some(start), Some(end)]);
    }
    let missing = match json_first(c, RD_TAX_REGISTER_MISSING_SOURCES, &binds).await? {
        Some(row) => number_field(&row, "count")?,
        None => 0,
    };
    let pending = match json_first(
        c,
        RD_TAX_PENDING_CORRECTION_COUNT,
        &[Some(company), Some(chart), Some(end)],
    )
    .await?
    {
        Some(row) => number_field(&row, "count")?,
        None => 0,
    };
    let mut ready = missing == 0 && pending == 0;
    if ready {
        for row in &rows {
            if number_field(row, "ledger_minor")? != number_field(row, "register_minor")? {
                ready = false;
                break;
            }
        }
    }
    Ok(serde_json::json!({
        "rows": rows,
        "missing": missing,
        "pendingCorrections": pending,
        "ready": ready,
    }))
}

/// Tax-register workspace: approved statutory profiles, the selected
/// chart's register entries, candidates, packages and corrections for
/// the filing month, plus the reconciliation when an effective profile
/// covers the month, exactly as the TS `vatWorkspace` returned them.
/// `chart_id` mirrors the TS `??` default (an explicit empty chart stays
/// empty and skips the chart check); `current_month` is the caller's
/// clock month for the TS `new Date(now)` default.
pub async fn read_finance_tax_register_workspace(
    c: &mut PgConnection,
    company: &str,
    chart_id: Option<&str>,
    filing_month: Option<&str>,
    current_month: &str,
    facts: &FinanceTaxReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    read_authorized(facts)?;
    if !valid_month(current_month) {
        return Err(invalid("filingMonth must be a YYYY-MM month."));
    }
    let filing_month = filing_month.unwrap_or(current_month);
    let (start, end) = month_dates(filing_month)?;
    let profiles = json_rows(c, RD_TAX_PROFILES, &[Some(company)]).await?;
    let chart = match chart_id {
        Some(chart) => chart.to_owned(),
        None => profiles
            .first()
            .and_then(|row| text_field_opt(row, "statutory_chart_id"))
            .unwrap_or("")
            .to_owned(),
    };
    if !chart.is_empty() {
        if chart.chars().count() > 200 {
            return Err(unavailable());
        }
        if json_first(c, RD_TAX_CHART, &[Some(&chart), Some(company)])
            .await?
            .is_none()
        {
            return Err(not_found(
                "CHART_NOT_FOUND",
                "Ledger not found in this Company.",
            ));
        }
    }
    let entries = json_rows(
        c,
        RD_TAX_REGISTER_WORKSPACE_ENTRIES,
        &[Some(company), Some(&chart), Some(filing_month)],
    )
    .await?;
    let mut candidate_binds = Vec::with_capacity(6);
    for _ in 0..3 {
        candidate_binds.extend([Some(company), Some(chart.as_str())]);
    }
    let candidates = json_rows(c, RD_TAX_REGISTER_WORKSPACE_CANDIDATES, &candidate_binds).await?;
    let packages = json_rows(
        c,
        RD_TAX_REGISTER_WORKSPACE_PACKAGES,
        &[Some(company), Some(&chart), Some(filing_month)],
    )
    .await?;
    let corrections = json_rows(
        c,
        RD_TAX_REGISTER_WORKSPACE_CORRECTIONS,
        &[Some(company), Some(&chart)],
    )
    .await?;
    let profile = profiles.iter().find(|row| {
        text_field_opt(row, "statutory_chart_id") == Some(chart.as_str())
            && text_field_opt(row, "effective_date").is_some_and(|date| date <= start.as_str())
    });
    let reconciliation = match profile {
        Some(profile) => {
            let effective = text_field(profile, "effective_date")?.to_owned();
            Some(vat_reconciliation(c, company, &chart, &effective, &end).await?)
        }
        None => None,
    };
    Ok(serde_json::json!({
        "chartId": chart,
        "filingMonth": filing_month,
        "profiles": profiles,
        "entries": entries,
        "candidates": candidates,
        "packages": packages,
        "corrections": corrections,
        "reconciliation": reconciliation,
    }))
}

/// Tax-entry detail: the entry, its source history, the current approved
/// entry id and the source document version, exactly as the TS
/// `taxEntryDetail` returned them. A missing entry is the TS
/// `TAX_ENTRY_NOT_FOUND` 404.
pub async fn read_finance_tax_entry_detail(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    facts: &FinanceTaxReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    valid_id(id)?;
    read_authorized(facts)?;
    let entry = json_first(c, RD_TAX_ENTRY, &[Some(id), Some(company)])
        .await?
        .ok_or_else(|| {
            not_found(
                "TAX_ENTRY_NOT_FOUND",
                "Tax entry not found in this Company.",
            )
        })?;
    let source_type = text_field(&entry, "source_type")?.to_owned();
    let source_id = text_field(&entry, "source_id")?.to_owned();
    let history = json_rows(
        c,
        RD_TAX_REGISTER_ENTRY_HISTORY,
        &[Some(company), Some(&source_type), Some(&source_id)],
    )
    .await?;
    let current = json_first(
        c,
        RD_TAX_CURRENT_ENTRY,
        &[Some(company), Some(&source_type), Some(&source_id)],
    )
    .await?;
    let current_id = current
        .as_ref()
        .and_then(|row| text_field_opt(row, "id"))
        .map(str::to_owned);
    let source_version = match source_type.as_str() {
        "invoice" => {
            json_first(
                c,
                FINANCE_RD_TAX_SOURCE_VERSION_INVOICE,
                &[Some(&source_id), Some(company)],
            )
            .await?
        }
        "billing_credit" => {
            json_first(
                c,
                FINANCE_RD_TAX_SOURCE_VERSION_BILLING,
                &[Some(&source_id), Some(company)],
            )
            .await?
        }
        _ => {
            let plan =
                commerce_read_statement(RD_RETURN_VERSION_BY_COMPANY).ok_or_else(unavailable)?;
            if plan.bind_count != 2 {
                return Err(unavailable());
            }
            json_rows_sql(c, plan.sql, &[Some(&source_id), Some(company)])
                .await?
                .into_iter()
                .next()
        }
    };
    let current_source_version = source_version
        .as_ref()
        .and_then(|row| row.get("version"))
        .cloned();
    Ok(serde_json::json!({
        "entry": entry,
        "history": history,
        "currentId": current_id,
        "currentSourceVersion": current_source_version,
    }))
}

/// Shape correction detail rows exactly like the TS application: each
/// row's `previous_json` text becomes the parsed `previous`, and the
/// remaining fields become `replacement`.
fn shape_correction_rows(rows: &[Value]) -> Result<Vec<Value>, Error> {
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let previous_text = text_field(row, "previous_json")?;
        let previous: Value = serde_json::from_str(previous_text).map_err(|_| unavailable())?;
        let mut replacement = row.clone();
        if let Value::Object(map) = &mut replacement {
            map.remove("previous_json");
        }
        out.push(serde_json::json!({"previous": previous, "replacement": replacement}));
    }
    Ok(out)
}

/// VAT correction detail: the correction and its replacement entries
/// with their previous versions, exactly as the TS
/// `vatCorrectionDetail` returned them. A missing correction is the TS
/// `VAT_CORRECTION_NOT_FOUND` 404.
pub async fn read_finance_vat_correction_detail(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    facts: &FinanceTaxReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    valid_id(id)?;
    read_authorized(facts)?;
    let correction = json_first(c, RD_TAX_CORRECTION, &[Some(id), Some(company)])
        .await?
        .ok_or_else(|| {
            not_found(
                "VAT_CORRECTION_NOT_FOUND",
                "VAT correction not found in this Company.",
            )
        })?;
    let root = text_field(&correction, "root_entry_id")?.to_owned();
    let rows = json_rows(
        c,
        RD_TAX_REGISTER_CORRECTION_DETAIL_ROWS,
        &[Some(id), Some(company), Some(&root)],
    )
    .await?;
    Ok(serde_json::json!({
        "correction": correction,
        "entries": shape_correction_rows(&rows)?,
    }))
}

/// VAT package detail: the retained package, its parsed snapshot and
/// events, whether the live register still digests to the package
/// source hash, and the pending correction count, exactly as the TS
/// `vatPackageDetail` returned them. A missing package is the TS
/// `VAT_PACKAGE_NOT_FOUND` 404.
pub async fn read_finance_vat_package_detail(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    facts: &FinanceTaxReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    valid_id(id)?;
    read_authorized(facts)?;
    let package = json_first(c, RD_TAX_PACKAGE, &[Some(id), Some(company)])
        .await?
        .ok_or_else(|| {
            not_found(
                "VAT_PACKAGE_NOT_FOUND",
                "VAT preparation package not found in this Company.",
            )
        })?;
    let events = json_rows(c, RD_TAX_REGISTER_PACKAGE_EVENTS, &[Some(id)]).await?;
    let chart = text_field(&package, "chart_id")?.to_owned();
    let filing_month = text_field(&package, "filing_month")?.to_owned();
    let (_, end) = month_dates(&filing_month)?;
    let current_json = json_rows(
        c,
        RD_TAX_REGISTER_JSON,
        &[Some(company), Some(&chart), Some(&filing_month)],
    )
    .await?
    .into_iter()
    .next()
    .and_then(|row| text_field_opt(&row, "value").map(str::to_owned))
    .ok_or_else(unavailable)?;
    let pending = match json_first(
        c,
        RD_TAX_PENDING_CORRECTION_COUNT,
        &[Some(company), Some(&chart), Some(&end)],
    )
    .await?
    {
        Some(row) => number_field(&row, "count")?,
        None => 0,
    };
    let snapshot_text = text_field(&package, "snapshot_json")?;
    let snapshot: Value = serde_json::from_str(snapshot_text).map_err(|_| unavailable())?;
    let current: Value = serde_json::from_str(&current_json).map_err(|_| unavailable())?;
    let matches = json_digest(&current) == text_field(&package, "source_hash")?;
    Ok(serde_json::json!({
        "package": package,
        "snapshot": snapshot,
        "events": events,
        "currentRegisterMatches": matches,
        "pendingCorrections": pending,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(error) => error.code,
        }
    }

    fn granted() -> FinanceTaxReadFacts {
        FinanceTaxReadFacts {
            read: ReadFacts {
                has_permission: true,
                purchased: true,
                enforcement_disabled: false,
            },
            company_scoped: true,
        }
    }

    #[test]
    fn workspace_plans_resolve_with_the_ts_bind_counts() {
        let cases: [(&str, usize); 30] = [
            (RD_TAX_IDENTITY_LIST, 1),
            (RD_TAX_IDENTITY_PARTY_LIST, 1),
            (RD_WITHHOLDING_WORKSPACE_IDENTITIES, 1),
            (FINANCE_RD_WITHHOLDING_WORKSPACE_ASSESSMENTS, 1),
            (FINANCE_RD_WITHHOLDING_WORKSPACE_ASSESSMENTS_PAYMENT, 2),
            (FINANCE_RD_WITHHOLDING_WORKSPACE_DOCUMENTS, 1),
            (FINANCE_RD_WITHHOLDING_WORKSPACE_DOCUMENTS_PAYMENT, 2),
            (FINANCE_RD_WITHHOLDING_WORKSPACE_ACCOUNTS, 1),
            (RD_WITHHOLDING_WORKSPACE_INVOICES, 2),
            (RD_FIN4_PAYMENT_ROW, 2),
            (RD_THAI_DOCUMENT_POINT, 2),
            (RD_THAI_DOCUMENT_EVENTS, 2),
            (RD_THAI_DOCUMENT_CHANGES, 2),
            (RD_THAI_DOCUMENT_IDENTITIES, 1),
            (RD_THAI_PARTY_FROM_PAYMENT, 2),
            (RD_THAI_PARTY_FROM_INVOICE, 2),
            (RD_TAX_PROFILES, 1),
            (RD_TAX_CHART, 2),
            (RD_TAX_REGISTER_WORKSPACE_ENTRIES, 3),
            (RD_TAX_REGISTER_WORKSPACE_CANDIDATES, 6),
            (RD_TAX_REGISTER_WORKSPACE_PACKAGES, 3),
            (RD_TAX_REGISTER_WORKSPACE_CORRECTIONS, 2),
            (RD_TAX_REGISTER_RECONCILIATION_ROWS, 16),
            (RD_TAX_REGISTER_MISSING_SOURCES, 12),
            (RD_TAX_PENDING_CORRECTION_COUNT, 3),
            (RD_TAX_ENTRY, 2),
            (RD_TAX_REGISTER_ENTRY_HISTORY, 3),
            (RD_TAX_CURRENT_ENTRY, 3),
            (RD_TAX_CORRECTION, 2),
            (RD_TAX_REGISTER_CORRECTION_DETAIL_ROWS, 3),
        ];
        for (kind, binds) in cases {
            let plan = read_statement(kind).unwrap_or_else(|| panic!("{kind} unresolved"));
            assert_eq!(plan.bind_count, binds, "{kind}");
        }
        assert_eq!(
            read_statement(RD_TAX_PACKAGE).unwrap().bind_count,
            2,
            "package point"
        );
        assert_eq!(
            read_statement(RD_TAX_REGISTER_PACKAGE_EVENTS)
                .unwrap()
                .bind_count,
            1,
            "package events"
        );
        assert_eq!(
            read_statement(RD_TAX_REGISTER_JSON).unwrap().bind_count,
            3,
            "register json"
        );
        assert_eq!(
            read_statement(FINANCE_RD_TAX_SOURCE_VERSION_INVOICE)
                .unwrap()
                .bind_count,
            2,
            "invoice source version"
        );
        assert_eq!(
            read_statement(FINANCE_RD_TAX_SOURCE_VERSION_BILLING)
                .unwrap()
                .bind_count,
            2,
            "billing source version"
        );
        let commerce = commerce_read_statement(RD_RETURN_VERSION_BY_COMPANY).unwrap();
        assert_eq!(commerce.bind_count, 2, "commerce return version");
        assert_eq!(
            commerce.sql, "SELECT version FROM commerce_returns WHERE id=? AND company_id=?",
            "commerce return version sql"
        );
    }

    #[test]
    fn authorize_requires_permission_then_purchase_then_company_scope() {
        let denied = company_authorized(&FinanceTaxReadFacts {
            read: ReadFacts {
                has_permission: false,
                ..granted().read
            },
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");

        let unpurchased = company_authorized(&FinanceTaxReadFacts {
            read: ReadFacts {
                purchased: false,
                ..granted().read
            },
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");

        let scoped = company_authorized(&FinanceTaxReadFacts {
            company_scoped: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&scoped), "COMPANY_TAX_AUTHORITY_REQUIRED");

        // The VAT register family does not require Company scope.
        assert!(
            read_authorized(&FinanceTaxReadFacts {
                company_scoped: false,
                ..granted()
            })
            .is_ok()
        );
        assert!(
            company_authorized(&FinanceTaxReadFacts {
                read: ReadFacts {
                    purchased: false,
                    enforcement_disabled: true,
                    ..granted().read
                },
                ..granted()
            })
            .is_ok()
        );
    }

    #[test]
    fn month_validation_and_dates_port_the_ts_rules() {
        assert!(valid_month("2026-01"));
        assert!(valid_month("2026-12"));
        for bad in [
            "", "2026-1", "2026-13", "2026-00", "26-01", "2026/01", "2026-1x",
        ] {
            assert!(!valid_month(bad), "{bad}");
        }
        assert_eq!(
            month_dates("2026-02").unwrap(),
            ("2026-02-01".into(), "2026-02-28".into())
        );
        assert_eq!(month_dates("2024-02").unwrap().1, "2024-02-29");
        assert_eq!(month_dates("2026-12").unwrap().1, "2026-12-31");
        assert_eq!(
            code(&month_dates("2026-13").unwrap_err()),
            "FINANCE_TAX_WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn correction_rows_split_previous_from_replacement() {
        let rows = vec![serde_json::json!({
            "id": "entry-2",
            "tax_minor": 700,
            "previous_json": "{\"id\":\"entry-1\",\"tax_minor\":600}"
        })];
        let shaped = shape_correction_rows(&rows).unwrap();
        assert_eq!(shaped.len(), 1);
        assert_eq!(shaped[0]["previous"]["id"], "entry-1");
        assert_eq!(shaped[0]["previous"]["tax_minor"], 600);
        assert_eq!(shaped[0]["replacement"]["id"], "entry-2");
        assert!(shaped[0]["replacement"].get("previous_json").is_none());
        let bad = vec![serde_json::json!({"id": "entry-2", "previous_json": "not-json"})];
        assert_eq!(
            code(&shape_correction_rows(&bad).unwrap_err()),
            "FINANCE_TAX_WORKSPACE_UNAVAILABLE"
        );
    }

    #[test]
    fn rule_pack_ports_the_frozen_thai_pack() {
        let pack = rule_pack();
        assert_eq!(pack["version"], "TH-WHT-2026-10-03-r1");
        assert_eq!(pack["adapter"], "thai-domestic-nonpayroll-wht-v1");
        assert_eq!(pack["ordinaryVat"]["rateBps"], 700);
        assert_eq!(pack["rates"]["service"]["rateBps"], 300);
        assert_eq!(pack["rates"]["rent"]["rateBps"], 500);
        assert_eq!(pack["rates"]["goods"]["rateBps"], 0);
        assert_eq!(pack["sources"].as_array().unwrap().len(), 6);
        assert_eq!(pack["certified"], false);
    }

    #[test]
    fn json_digest_matches_sha256_of_the_reserialized_value() {
        let value: Value = serde_json::from_str(r#"{"b":2,"a":1}"#).unwrap();
        // serde_json without preserve_order sorts keys; the digest covers
        // exactly the reserialized text the sibling port produces.
        let expect_text = serde_json::to_string(&value).unwrap();
        let digest = Sha256::digest(expect_text.as_bytes());
        let mut hex = String::new();
        for byte in digest {
            hex.push_str(&format!("{byte:02x}"));
        }
        assert_eq!(json_digest(&value), hex);
    }

    #[test]
    fn postgres_sql_renumbers_every_bind_position() {
        assert_eq!(
            postgres_sql("SELECT * FROM t WHERE a=? AND b=? AND c=?"),
            "SELECT * FROM t WHERE a=$1 AND b=$2 AND c=$3"
        );
        assert_eq!(postgres_sql("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn validate_scope_rejects_empty_and_overlong_values() {
        assert!(valid_company("company-1").is_ok());
        assert!(valid_id("doc-1").is_ok());
        for bad in ["", &"x".repeat(201)] {
            assert_eq!(
                code(&valid_company(bad).unwrap_err()),
                "FINANCE_TAX_WORKSPACE_UNAVAILABLE"
            );
            assert_eq!(
                code(&valid_id(bad).unwrap_err()),
                "FINANCE_TAX_WORKSPACE_UNAVAILABLE"
            );
        }
    }
}
