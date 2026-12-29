//! Native Finance retained-export reads for the five TS-only GET
//! export arms of the finance catch-all:
//! `group-editions/{id}/export`, `report-snapshots/{id}/export`,
//! `statement-packages/{id}/export`, `thai-documents/{id}/export`
//! and `vat-packages/{id}/export`.
//!
//! Owner successors of the TS chains in
//! `application/finance-group-editions.ts` (`groupReportEditionExport`),
//! `application/planning.ts` (`exportFinancialReport`),
//! `application/reporting.ts` (`statementPackageExport`),
//! `application/thai-documents.ts` (`thaiDocumentExport`) and
//! `application/vat-register.ts` (`vatPackageExport`). Each reader
//! re-executes the registered `native_finance_read_sql` plan the TS
//! repository ports bind, in the TS order and with the TS binds, then
//! applies the TS application checks verbatim: the issued status or
//! presence gates (409/404), the retained-content checksum and the
//! route filename. The report-snapshot fallback
//! regenerates the CSV from the retained result JSON with the TS
//! `reportCsv(..., false)` + `financeCsv` escaping (no formula
//! escaping). Each plan executes on the caller's serializable unit;
//! only the `?` placeholder is renumbered to Postgres `$n` form.
//! The composition backend witnesses the permission, purchased-read
//! (`finance.advanced` / `finance.accounting` / `finance.tax`), scope
//! and group-history facts through the `*ReadFacts` structs; this
//! module rechecks them before reading.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::finance_group_edition_workspace::FinanceGroupEditionReadFacts;
use super::native_finance_read_sql::{
    FINANCE_RD_GROUP_EDITION_POINT, FINANCE_RD_GROUP_EDITION_POINT_ENFORCED, RD_PLAN_EXPORT_ROW,
    RD_REPORT_PACKAGE, RD_TAX_PACKAGE, RD_THAI_DOCUMENT_EXPORT, read_statement,
};

type Error = PgTransactionError<BusinessError>;

/// One retained export ready for the HTTP layer: the exact bytes,
/// the digest the route advertises, and the download filename.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceRetainedExport {
    pub content: String,
    pub sha256: String,
    pub filename: String,
}

/// Purchased-read facts for the report-snapshot export (the TS
/// `withFinancePurchasedRead` default `finance.accounting` gate plus
/// the application `finance.read` permission; no scope gate).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceReportSnapshotReadFacts {
    pub read: ReadFacts,
}

/// Facts for the statement-package export: purchased
/// `finance.accounting` read plus the Company-scope witness (no
/// branch or department assignment, TS `companyScope`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceStatementExportReadFacts {
    pub read: ReadFacts,
    pub company_scoped: bool,
}

/// Facts for the Thai-document export: purchased `finance.tax` read
/// plus the Company tax authority witness (TS
/// `requireCompanyTaxAuthority`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceThaiDocumentExportReadFacts {
    pub read: ReadFacts,
    pub company_scoped: bool,
}

/// Facts for the VAT-package export: purchased `finance.tax` read
/// plus the application `finance.read` permission; no scope gate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceVatPackageExportReadFacts {
    pub read: ReadFacts,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_EXPORT_WORKSPACE_UNAVAILABLE",
        "The Finance retained export is unavailable.",
    )
    .into()
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn not_found(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::NotFound, code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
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

/// Snapshot lock for the tables the five export plans scan. SHARE
/// mode matches the sibling owner reads (no writer ownership).
pub async fn lock_finance_export_workspace_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_group_report_editions,company_package_grants,finance_report_snapshots,finance_statement_packages,finance_issued_thai_documents,finance_statutory_packages IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn valid_id(value: &str) -> Result<(), Error> {
    if value.is_empty() || value.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

/// TS gate order shared by every export: the route/application
/// `finance.read` permission, then the purchased read. When package
/// enforcement is disabled the purchase fact is ignored, exactly
/// like `withFinancePurchasedRead`.
fn purchased_authorized(read: &ReadFacts) -> Result<(), Error> {
    if !read.has_permission {
        return Err(forbidden(
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    if !read.enforcement_disabled && !read.purchased {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "An accounting product or included foundation is required.",
        ));
    }
    Ok(())
}

fn group_authorized(facts: &FinanceGroupEditionReadFacts) -> Result<(), Error> {
    purchased_authorized(&facts.read)?;
    if !facts.holding_scoped {
        return Err(forbidden(
            "HOLDING_FINANCE_REQUIRED",
            "Group reporting requires Holding Finance authority.",
        ));
    }
    Ok(())
}

fn company_authorized(
    read: &ReadFacts,
    company_scoped: bool,
    code: &'static str,
    message: &'static str,
) -> Result<(), Error> {
    purchased_authorized(read)?;
    if !company_scoped {
        return Err(forbidden(code, message));
    }
    Ok(())
}

/// Renumber plan `?` placeholders to Postgres `$n`. The plans used
/// here carry no `?` inside string literals, so a positional rewrite
/// is exact.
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

/// Execute a plan whose binds are all text (or null); the TS
/// `nativeFinanceReadFirst` successor: first row or none.
async fn json_first(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Option<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let wrapped = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(wrapped));
    for bind in binds {
        statement = statement.bind(*bind);
    }
    let mut rows = statement.fetch_all(&mut *c).await?.into_iter();
    match rows.next() {
        Some(row) => Ok(Some(parse(row)?)),
        None => Ok(None),
    }
}

/// Lowercase hex SHA-256 of the retained text, exactly like the TS
/// `createHash("sha256").update(bytes, "utf8").digest("hex")`.
fn sha256_hex(content: &str) -> String {
    let digest = Sha256::digest(content.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn text_field<'a>(row: &'a Value, field: &str) -> Result<&'a str, Error> {
    row.get(field)
        .and_then(Value::as_str)
        .ok_or_else(unavailable)
}

/// The TS truthy-text successor: a present non-empty string field.
fn present_text<'a>(row: &'a Value, field: &str) -> Option<&'a str> {
    row.get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

/// JS `String(value ?? "")` rendering for the report CSV cells:
/// null (or a missing key the caller resolved to null) is empty,
/// strings pass through, numbers use their plain form and booleans
/// spell `true`/`false`.
fn js_text(value: &Value) -> Result<String, Error> {
    match value {
        Value::Null => Ok(String::new()),
        Value::String(text) => Ok(text.clone()),
        Value::Number(number) => Ok(number.to_string()),
        Value::Bool(flag) => Ok(if *flag { "true" } else { "false" }.to_owned()),
        _ => Err(unavailable()),
    }
}

fn edition_text(row: &Value) -> Result<String, Error> {
    match row.get("edition") {
        Some(Value::Number(number)) => Ok(number.to_string()),
        Some(Value::String(text)) => Ok(text.clone()),
        _ => Err(unavailable()),
    }
}

/// Verify one retained group-edition row exactly like the TS
/// application layer: only `approved`/`superseded` editions export,
/// and the SHA-256 of `export_content` must equal `export_sha256`.
pub fn verify_group_edition_export(row: &Value) -> Result<FinanceRetainedExport, Error> {
    let status = text_field(row, "status")?;
    if !matches!(status, "approved" | "superseded") {
        return Err(conflict(
            "GROUP_EDITION_NOT_APPROVED",
            "Approve this group reporting edition before exporting.",
        ));
    }
    let content = text_field(row, "export_content")?.to_owned();
    let sha256 = text_field(row, "export_sha256")?.to_owned();
    if sha256_hex(&content) != sha256 {
        return Err(conflict(
            "GROUP_EXPORT_EVIDENCE_CHANGED",
            "Retained group export bytes differ from their checksum.",
        ));
    }
    Ok(FinanceRetainedExport {
        filename: format!(
            "group-{}-{}-{}.csv",
            text_field(row, "start_date")?,
            text_field(row, "end_date")?,
            edition_text(row)?
        ),
        content,
        sha256,
    })
}

/// TS `financeCsv` with `escapeFormulas=false`: every cell quoted,
/// inner quotes doubled, CRLF line endings with a trailing CRLF.
fn csv_line(cells: &[String]) -> String {
    let mut line = String::new();
    for (index, cell) in cells.iter().enumerate() {
        if index > 0 {
            line.push(',');
        }
        line.push('"');
        line.push_str(&cell.replace('"', "\"\""));
        line.push('"');
    }
    line
}

fn cell(row: &Value, field: &str) -> Result<String, Error> {
    let value = row.get(field).ok_or_else(unavailable)?;
    js_text(value)
}

/// TS `reportCsv(result, false)`: the retained rows plus, when a
/// cash-flow block is present, its six movements in TS order.
pub fn report_csv(result: &Value) -> Result<String, Error> {
    let rows = result
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?;
    let mut lines = vec![csv_line(&[
        "Row".to_owned(),
        "Amount".to_owned(),
        "Unit".to_owned(),
    ])];
    for row in rows {
        if !row.is_object() {
            return Err(unavailable());
        }
        lines.push(csv_line(&[
            cell(row, "label")?,
            cell(row, "value")?,
            cell(row, "unit")?,
        ]));
    }
    match result.get("cashFlow") {
        None | Some(Value::Null) => {}
        Some(cash_flow) => {
            if !cash_flow.is_object() {
                return Err(unavailable());
            }
            for key in [
                "opening",
                "operating",
                "investing",
                "financing",
                "change",
                "closing",
            ] {
                let value = cash_flow.get(key).unwrap_or(&Value::Null);
                lines.push(csv_line(&[
                    format!("Cash flow: {key}"),
                    js_text(value)?,
                    "money".to_owned(),
                ]));
            }
        }
    }
    let mut csv = lines.join("\r\n");
    csv.push_str("\r\n");
    Ok(csv)
}

/// Verify one retained report-snapshot row exactly like the TS
/// application layer: the retained CSV when present, otherwise the
/// CSV regenerated from `result_json`; a recorded digest, when
/// present, must match the bytes.
pub fn verify_report_snapshot_export(row: &Value) -> Result<FinanceRetainedExport, Error> {
    let content = match row.get("export_content") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => {
            let result_json = text_field(row, "result_json")?;
            let result: Value = serde_json::from_str(result_json).map_err(|_| unavailable())?;
            report_csv(&result)?
        }
        _ => return Err(unavailable()),
    };
    let sha256 = sha256_hex(&content);
    if let Some(recorded) = present_text(row, "export_sha256")
        && recorded != sha256 {
            return Err(conflict(
                "REPORT_EXPORT_INTEGRITY",
                "The retained export does not match its recorded checksum.",
            ));
        }
    Ok(FinanceRetainedExport {
        content,
        sha256,
        filename: "financial-report.csv".to_owned(),
    })
}

/// Verify one retained statement-package row: only a Company-scoped
/// `issued` package with retained HTML, its stored digest and an
/// issuer (`reviewed_by`) independent of `prepared_by` exports, and
/// the SHA-256 of the retained bytes must equal the stored digest.
pub fn verify_statement_package_export(row: &Value) -> Result<FinanceRetainedExport, Error> {
    let issued = text_field(row, "status").ok() == Some("issued");
    let content = present_text(row, "export_html");
    let sha256 = present_text(row, "export_sha256");
    let company = present_text(row, "company_id");
    let prepared_by = present_text(row, "prepared_by");
    let reviewed_by = present_text(row, "reviewed_by");
    let independent = matches!((prepared_by, reviewed_by), (Some(preparer), Some(issuer)) if preparer != issuer);
    let (content, sha256) = match (issued, content, sha256, company, independent) {
        (true, Some(content), Some(sha256), Some(_), true) => (content, sha256),
        _ => {
            return Err(conflict(
                "STATEMENT_NOT_ISSUED",
                "An independent Finance approver must issue this edition before export.",
            ));
        }
    };
    if sha256_hex(content) != sha256 {
        return Err(conflict(
            "STATEMENT_EXPORT_INTEGRITY",
            "The retained export does not match its recorded hash.",
        ));
    }
    Ok(FinanceRetainedExport {
        content: content.to_owned(),
        sha256: sha256.to_owned(),
        filename: format!("financial-statements-edition-{}.html", edition_text(row)?),
    })
}

/// Verify one retained Thai-document row exactly like the TS
/// application layer: the SHA-256 of `export_html` must equal
/// `export_sha256` (503 `THAI_DOCUMENT_CHECKSUM_MISMATCH`).
pub fn verify_thai_document_export(row: &Value) -> Result<FinanceRetainedExport, Error> {
    let content = text_field(row, "export_html")?.to_owned();
    let sha256 = text_field(row, "export_sha256")?.to_owned();
    if sha256_hex(&content) != sha256 {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "THAI_DOCUMENT_CHECKSUM_MISMATCH",
            "The retained document does not match its immutable digest.",
        )
        .into());
    }
    Ok(FinanceRetainedExport {
        filename: format!("{}.html", text_field(row, "document_number")?),
        content,
        sha256,
    })
}

/// Verify one retained VAT-package row exactly like the TS
/// application layer: a retained export must exist (404) and its
/// SHA-256 must equal `export_hash` (409).
pub fn verify_vat_package_export(row: &Value) -> Result<FinanceRetainedExport, Error> {
    let content = present_text(row, "export_content");
    let sha256 = present_text(row, "export_hash");
    let (content, sha256) = match (content, sha256) {
        (Some(content), Some(sha256)) => (content, sha256),
        _ => {
            return Err(not_found(
                "VAT_EXPORT_NOT_FOUND",
                "This package has no retained export yet.",
            ));
        }
    };
    if sha256_hex(content) != sha256 {
        return Err(conflict(
            "VAT_EXPORT_INTEGRITY",
            "The retained export does not match its recorded hash.",
        ));
    }
    Ok(FinanceRetainedExport {
        content: content.to_owned(),
        sha256: sha256.to_owned(),
        filename: format!(
            "ERPX-PP30-workpaper-{}.csv",
            text_field(row, "filing_month")?
        ),
    })
}

/// Group-edition export: the one retained edition of this Holding
/// and Company, checksum-verified. A missing edition is the TS
/// `GROUP_EDITION_NOT_FOUND` 404. The plain or enforced plan
/// variant follows `facts.enforced`.
pub async fn read_finance_group_edition_export(
    c: &mut PgConnection,
    holding_id: &str,
    company: &str,
    edition_id: &str,
    facts: &FinanceGroupEditionReadFacts,
) -> Result<FinanceRetainedExport, Error> {
    serializable(c).await?;
    valid_id(holding_id)?;
    valid_id(company)?;
    valid_id(edition_id)?;
    group_authorized(facts)?;
    let kind = if facts.enforced {
        FINANCE_RD_GROUP_EDITION_POINT_ENFORCED
    } else {
        FINANCE_RD_GROUP_EDITION_POINT
    };
    let row = json_first(
        c,
        kind,
        &[Some(edition_id), Some(holding_id), Some(company)],
    )
    .await?
    .ok_or_else(|| {
        not_found(
            "GROUP_EDITION_NOT_FOUND",
            "Group reporting edition not found.",
        )
    })?;
    verify_group_edition_export(&row)
}

/// Report-snapshot export: the one retained snapshot of this
/// Company. A missing snapshot is the TS `REPORT_NOT_FOUND` 404.
pub async fn read_finance_report_snapshot_export(
    c: &mut PgConnection,
    company: &str,
    snapshot_id: &str,
    facts: &FinanceReportSnapshotReadFacts,
) -> Result<FinanceRetainedExport, Error> {
    serializable(c).await?;
    valid_id(company)?;
    valid_id(snapshot_id)?;
    purchased_authorized(&facts.read)?;
    let row = json_first(c, RD_PLAN_EXPORT_ROW, &[Some(snapshot_id), Some(company)])
        .await?
        .ok_or_else(|| not_found("REPORT_NOT_FOUND", "Report snapshot not found."))?;
    verify_report_snapshot_export(&row)
}

/// Statement-package export: the one retained package of this
/// Company. A missing package is the TS
/// `STATEMENT_PACKAGE_NOT_FOUND` 404 (the TS detail load).
pub async fn read_finance_statement_package_export(
    c: &mut PgConnection,
    company: &str,
    package_id: &str,
    facts: &FinanceStatementExportReadFacts,
) -> Result<FinanceRetainedExport, Error> {
    serializable(c).await?;
    valid_id(company)?;
    valid_id(package_id)?;
    company_authorized(
        &facts.read,
        facts.company_scoped,
        "COMPANY_FINANCE_REQUIRED",
        "Use a Company Finance assignment for statements and fiscal closing.",
    )?;
    let row = json_first(c, RD_REPORT_PACKAGE, &[Some(package_id), Some(company)])
        .await?
        .ok_or_else(|| {
            not_found(
                "STATEMENT_PACKAGE_NOT_FOUND",
                "Statement package not found.",
            )
        })?;
    if present_text(&row, "company_id") != Some(company) {
        return Err(not_found(
            "STATEMENT_PACKAGE_NOT_FOUND",
            "Statement package not found.",
        ));
    }
    verify_statement_package_export(&row)
}

/// Thai-document export: the one retained issued document of this
/// Company, checksum-verified. A missing document is the TS
/// `THAI_DOCUMENT_NOT_FOUND` 404.
pub async fn read_finance_thai_document_export(
    c: &mut PgConnection,
    company: &str,
    document_id: &str,
    facts: &FinanceThaiDocumentExportReadFacts,
) -> Result<FinanceRetainedExport, Error> {
    serializable(c).await?;
    valid_id(company)?;
    valid_id(document_id)?;
    company_authorized(
        &facts.read,
        facts.company_scoped,
        "COMPANY_TAX_AUTHORITY_REQUIRED",
        "Use a Company Finance assignment for statutory identities and documents.",
    )?;
    let row = json_first(
        c,
        RD_THAI_DOCUMENT_EXPORT,
        &[Some(document_id), Some(company)],
    )
    .await?
    .ok_or_else(|| {
        not_found(
            "THAI_DOCUMENT_NOT_FOUND",
            "The retained issued document was not found.",
        )
    })?;
    verify_thai_document_export(&row)
}

/// VAT-package export: the one retained PP30 package of this
/// Company, checksum-verified. A missing package is the TS
/// `VAT_PACKAGE_NOT_FOUND` 404 (the TS `packageRow` load).
pub async fn read_finance_vat_package_export(
    c: &mut PgConnection,
    company: &str,
    package_id: &str,
    facts: &FinanceVatPackageExportReadFacts,
) -> Result<FinanceRetainedExport, Error> {
    serializable(c).await?;
    valid_id(company)?;
    valid_id(package_id)?;
    purchased_authorized(&facts.read)?;
    let row = json_first(c, RD_TAX_PACKAGE, &[Some(package_id), Some(company)])
        .await?
        .ok_or_else(|| {
            not_found(
                "VAT_PACKAGE_NOT_FOUND",
                "VAT preparation package not found in this Company.",
            )
        })?;
    verify_vat_package_export(&row)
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

    fn granted() -> ReadFacts {
        ReadFacts {
            has_permission: true,
            purchased: true,
            enforcement_disabled: false,
        }
    }

    const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn export_plans_resolve_with_ts_binds() {
        for (kind, binds, fragment) in [
            (
                FINANCE_RD_GROUP_EDITION_POINT,
                3,
                "FROM finance_group_report_editions",
            ),
            (
                FINANCE_RD_GROUP_EDITION_POINT_ENFORCED,
                3,
                "finance_group_report_editions",
            ),
            (
                RD_PLAN_EXPORT_ROW,
                2,
                "FROM finance_report_snapshots WHERE id=? AND company_id=?",
            ),
            (
                RD_REPORT_PACKAGE,
                2,
                "SELECT * FROM finance_statement_packages WHERE id=? AND company_id=?",
            ),
            (
                RD_THAI_DOCUMENT_EXPORT,
                2,
                "SELECT export_html,export_sha256,document_number FROM finance_issued_thai_documents",
            ),
            (
                RD_TAX_PACKAGE,
                2,
                "FROM finance_statutory_packages WHERE id=? AND company_id=? AND form_code='PP30'",
            ),
        ] {
            let plan = read_statement(kind).unwrap_or_else(|| panic!("{kind} registered"));
            assert_eq!(plan.bind_count, binds, "{kind}");
            assert!(plan.sql.contains(fragment), "{kind}: {}", plan.sql);
        }
    }

    #[test]
    fn postgres_sql_renumbers_binds_in_order() {
        assert_eq!(
            postgres_sql("SELECT * FROM finance_statement_packages WHERE id=? AND company_id=?"),
            "SELECT * FROM finance_statement_packages WHERE id=$1 AND company_id=$2"
        );
        assert_eq!(postgres_sql("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn gates_run_permission_then_purchase_then_scope() {
        let denied = purchased_authorized(&ReadFacts {
            has_permission: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");

        let denied = purchased_authorized(&ReadFacts {
            purchased: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&denied), "PACKAGE_REQUIRED");
        assert!(
            purchased_authorized(&ReadFacts {
                purchased: false,
                enforcement_disabled: true,
                ..granted()
            })
            .is_ok()
        );

        let group = FinanceGroupEditionReadFacts {
            read: granted(),
            holding_scoped: false,
            enforced: false,
        };
        assert_eq!(
            code(&group_authorized(&group).unwrap_err()),
            "HOLDING_FINANCE_REQUIRED"
        );

        let denied = company_authorized(
            &granted(),
            false,
            "COMPANY_FINANCE_REQUIRED",
            "Use a Company Finance assignment for statements and fiscal closing.",
        )
        .unwrap_err();
        assert_eq!(code(&denied), "COMPANY_FINANCE_REQUIRED");
        let denied = company_authorized(
            &granted(),
            false,
            "COMPANY_TAX_AUTHORITY_REQUIRED",
            "Use a Company Finance assignment for statutory identities and documents.",
        )
        .unwrap_err();
        assert_eq!(code(&denied), "COMPANY_TAX_AUTHORITY_REQUIRED");
    }

    #[test]
    fn group_export_requires_approved_status_and_matching_checksum() {
        let row = serde_json::json!({
            "status": "approved",
            "export_content": "abc",
            "export_sha256": ABC_SHA256,
            "start_date": "2026-01-01",
            "end_date": "2026-12-31",
            "edition": 2,
        });
        let exported = verify_group_edition_export(&row).unwrap();
        assert_eq!(exported.content, "abc");
        assert_eq!(exported.filename, "group-2026-01-01-2026-12-31-2.csv");

        let draft = serde_json::json!({
            "status": "draft",
            "export_content": "abc",
            "export_sha256": ABC_SHA256,
            "start_date": "2026-01-01",
            "end_date": "2026-12-31",
            "edition": 2,
        });
        assert_eq!(
            code(&verify_group_edition_export(&draft).unwrap_err()),
            "GROUP_EDITION_NOT_APPROVED"
        );

        let stale = serde_json::json!({
            "status": "superseded",
            "export_content": "abc",
            "export_sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "start_date": "2026-01-01",
            "end_date": "2026-12-31",
            "edition": "3",
        });
        assert_eq!(
            code(&verify_group_edition_export(&stale).unwrap_err()),
            "GROUP_EXPORT_EVIDENCE_CHANGED"
        );
    }

    #[test]
    fn report_csv_matches_ts_shape_and_escaping() {
        let result = serde_json::json!({
            "rows": [
                {"label": "Revenue, net", "value": "120.50", "unit": "money"},
                {"label": "=cmd", "value": null, "unit": "money"},
                {"label": "Say \"hi\"", "value": 42, "unit": "count"},
            ],
            "cashFlow": {
                "opening": "1.00", "operating": "2.00", "investing": "3.00",
                "financing": "4.00", "change": "9.00", "closing": "10.00",
            },
        });
        assert_eq!(
            report_csv(&result).unwrap(),
            "\"Row\",\"Amount\",\"Unit\"\r\n\"Revenue, net\",\"120.50\",\"money\"\r\n\"=cmd\",\"\",\"money\"\r\n\"Say \"\"hi\"\"\",\"42\",\"count\"\r\n\"Cash flow: opening\",\"1.00\",\"money\"\r\n\"Cash flow: operating\",\"2.00\",\"money\"\r\n\"Cash flow: investing\",\"3.00\",\"money\"\r\n\"Cash flow: financing\",\"4.00\",\"money\"\r\n\"Cash flow: change\",\"9.00\",\"money\"\r\n\"Cash flow: closing\",\"10.00\",\"money\"\r\n"
        );
        let bare = serde_json::json!({"rows": [], "cashFlow": null});
        assert_eq!(
            report_csv(&bare).unwrap(),
            "\"Row\",\"Amount\",\"Unit\"\r\n"
        );
        assert_eq!(
            code(&report_csv(&serde_json::json!({"cashFlow": null})).unwrap_err()),
            "FINANCE_EXPORT_WORKSPACE_UNAVAILABLE"
        );
    }

    #[test]
    fn report_snapshot_export_prefers_retained_csv_and_verifies_digest() {
        let retained = serde_json::json!({
            "result_json": "{\"rows\":[]}",
            "export_content": "abc",
            "export_sha256": ABC_SHA256,
        });
        let exported = verify_report_snapshot_export(&retained).unwrap();
        assert_eq!(exported.content, "abc");
        assert_eq!(exported.sha256, ABC_SHA256);
        assert_eq!(exported.filename, "financial-report.csv");

        let stale = serde_json::json!({
            "result_json": "{\"rows\":[]}",
            "export_content": "abc",
            "export_sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        });
        assert_eq!(
            code(&verify_report_snapshot_export(&stale).unwrap_err()),
            "REPORT_EXPORT_INTEGRITY"
        );

        // No retained CSV: regenerate from result_json with no formula
        // escaping, so a leading "=" survives untouched (TS false).
        let regenerated_row = serde_json::json!({
            "result_json": "{\"rows\":[{\"label\":\"=cmd\",\"value\":\"1.00\",\"unit\":\"money\"}],\"cashFlow\":null}",
            "export_content": null,
            "export_sha256": null,
        });
        let regenerated = verify_report_snapshot_export(&regenerated_row).unwrap();
        assert_eq!(
            regenerated.content,
            "\"Row\",\"Amount\",\"Unit\"\r\n\"=cmd\",\"1.00\",\"money\"\r\n"
        );
        assert_eq!(regenerated.sha256, sha256_hex(&regenerated.content));
    }

    #[test]
    fn statement_export_requires_issued_package_with_retained_html() {
        let issued = serde_json::json!({
            "status": "issued",
            "company_id": "company-1",
            "prepared_by": "preparer-1",
            "reviewed_by": "issuer-1",
            "export_html": "abc",
            "export_sha256": ABC_SHA256,
            "edition": 4,
        });
        let exported = verify_statement_package_export(&issued).unwrap();
        assert_eq!(exported.content, "abc");
        assert_eq!(exported.sha256, ABC_SHA256);
        assert_eq!(exported.filename, "financial-statements-edition-4.html");

        for row in [
            serde_json::json!({"status": "draft", "company_id": "company-1", "prepared_by": "preparer-1", "reviewed_by": "issuer-1", "export_html": "abc", "export_sha256": ABC_SHA256, "edition": 4}),
            serde_json::json!({"status": "issued", "company_id": "company-1", "prepared_by": "preparer-1", "reviewed_by": "issuer-1", "export_html": null, "export_sha256": ABC_SHA256, "edition": 4}),
            serde_json::json!({"status": "issued", "company_id": "company-1", "prepared_by": "preparer-1", "reviewed_by": "issuer-1", "export_html": "abc", "export_sha256": "", "edition": 4}),
            serde_json::json!({"status": "issued", "prepared_by": "preparer-1", "reviewed_by": "issuer-1", "export_html": "abc", "export_sha256": ABC_SHA256, "edition": 4}),
            serde_json::json!({"status": "issued", "company_id": "", "prepared_by": "preparer-1", "reviewed_by": "issuer-1", "export_html": "abc", "export_sha256": ABC_SHA256, "edition": 4}),
            serde_json::json!({"status": "issued", "company_id": "company-1", "prepared_by": "preparer-1", "export_html": "abc", "export_sha256": ABC_SHA256, "edition": 4}),
            serde_json::json!({"status": "issued", "company_id": "company-1", "reviewed_by": "issuer-1", "export_html": "abc", "export_sha256": ABC_SHA256, "edition": 4}),
            serde_json::json!({"status": "issued", "company_id": "company-1", "prepared_by": "issuer-1", "reviewed_by": "issuer-1", "export_html": "abc", "export_sha256": ABC_SHA256, "edition": 4}),
        ] {
            assert_eq!(
                code(&verify_statement_package_export(&row).unwrap_err()),
                "STATEMENT_NOT_ISSUED"
            );
        }

        let stale = serde_json::json!({
            "status": "issued",
            "company_id": "company-1",
            "prepared_by": "preparer-1",
            "reviewed_by": "issuer-1",
            "export_html": "abc",
            "export_sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "edition": 4,
        });
        assert_eq!(
            code(&verify_statement_package_export(&stale).unwrap_err()),
            "STATEMENT_EXPORT_INTEGRITY"
        );
    }

    #[test]
    fn thai_and_vat_exports_verify_checksums_and_filenames() {
        let thai = serde_json::json!({
            "export_html": "abc",
            "export_sha256": ABC_SHA256,
            "document_number": "TH-2026-001",
        });
        let exported = verify_thai_document_export(&thai).unwrap();
        assert_eq!(exported.filename, "TH-2026-001.html");

        let thai_stale = serde_json::json!({
            "export_html": "abc",
            "export_sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "document_number": "TH-2026-001",
        });
        let error = verify_thai_document_export(&thai_stale).unwrap_err();
        assert_eq!(code(&error), "THAI_DOCUMENT_CHECKSUM_MISMATCH");
        assert!(
            matches!(error, Error::Business(ref business) if business.kind == FailureKind::Unavailable)
        );

        let vat = serde_json::json!({
            "export_content": "abc",
            "export_hash": ABC_SHA256,
            "filing_month": "2026-11",
        });
        let exported = verify_vat_package_export(&vat).unwrap();
        assert_eq!(exported.filename, "ERPX-PP30-workpaper-2026-11.csv");

        let vat_missing = serde_json::json!({
            "export_content": null,
            "export_hash": null,
            "filing_month": "2026-11",
        });
        assert_eq!(
            code(&verify_vat_package_export(&vat_missing).unwrap_err()),
            "VAT_EXPORT_NOT_FOUND"
        );

        let vat_stale = serde_json::json!({
            "export_content": "abc",
            "export_hash": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "filing_month": "2026-11",
        });
        assert_eq!(
            code(&verify_vat_package_export(&vat_stale).unwrap_err()),
            "VAT_EXPORT_INTEGRITY"
        );
    }

    #[test]
    fn validate_scopes_reject_empty_and_overlong_values() {
        assert!(valid_id("company-1").is_ok());
        assert_eq!(
            code(&valid_id("").unwrap_err()),
            "FINANCE_EXPORT_WORKSPACE_UNAVAILABLE"
        );
        assert_eq!(
            code(&valid_id(&"x".repeat(201)).unwrap_err()),
            "FINANCE_EXPORT_WORKSPACE_UNAVAILABLE"
        );
    }
}
