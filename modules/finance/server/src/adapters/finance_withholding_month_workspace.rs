//! Native Finance withholding-month workspace and manual-workpaper
//! export reads for `GET .../finance/withholding-months` and
//! `GET .../finance/withholding-months/{id}/export`.
//!
//! Owner successor of the TS chain in
//! `adapters/finance-withholding-remittance.ts`: both arms gate the
//! read with `withFinancePurchasedRead` on the `finance.tax`
//! capability (history purpose, non-shared) and the application layer
//! additionally requires Company tax authority (`finance.read` on a
//! Company-scope assignment, never branch or department scope). The
//! workspace object aggregates the registered plans
//! `finance_rd_withholding_remit_package_list` and
//! `finance_rd_withholding_remit_bank_candidates`
//! (`native_finance_read_sql.rs`) exactly like the TS repository ports
//! returned them; the export reads the single plan
//! `finance_rd_withholding_remit_package` [id, company] and re-verifies
//! the retained CSV checksum before returning the workpaper, exactly
//! like the TS application layer. Each plan executes verbatim on the
//! caller's serializable unit; only the `?` placeholders are renumbered
//! to Postgres `$n` form. The composition backend witnesses the
//! permission, Company-scope and `finance.tax` purchase facts and
//! supplies them through [`WithholdingMonthReadFacts`]; this module
//! rechecks them before reading.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    RD_WITHHOLDING_REMIT_BANK_CANDIDATES, RD_WITHHOLDING_REMIT_PACKAGE,
    RD_WITHHOLDING_REMIT_PACKAGE_LIST, read_statement,
};

type Error = PgTransactionError<BusinessError>;

/// Permission, purchase and Company-scope facts for the withholding
/// reads. `company_scoped` is the TS `requireCompanyTaxAuthority`
/// scope witness: the assignment carries neither a branch nor a
/// department.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WithholdingMonthReadFacts {
    pub read: ReadFacts,
    pub company_scoped: bool,
}

/// Retained manual filing workpaper returned by the export read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WithholdingPackageExport {
    pub content: String,
    pub sha256: String,
    pub form_kind: String,
    pub month: String,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_WITHHOLDING_MONTH_WORKSPACE_UNAVAILABLE",
        "The Finance withholding-month workspace is unavailable.",
    )
    .into()
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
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

/// Snapshot lock for the tables the workspace and export plans scan.
/// SHARE mode matches the sibling owner reads (no writer ownership is
/// taken).
pub async fn lock_finance_withholding_month_workspace_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_withholding_packages,finance_withholding_remittances,finance_bank_transactions,finance_bank_statements,finance_accounts IN SHARE MODE",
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

fn valid_package(package: &str) -> Result<(), Error> {
    if package.is_empty() || package.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

/// TS gate order: `finance.read` (route), then the `finance.tax`
/// purchased read (history purpose), then Company tax authority
/// (`requireCompanyTaxAuthority` in the application layer). When
/// package enforcement is disabled the purchase fact is ignored,
/// exactly like `withFinancePurchasedRead` in the TypeScript adapter.
pub fn finance_withholding_month_authorized(
    facts: &WithholdingMonthReadFacts,
) -> Result<(), Error> {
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
    if !facts.company_scoped {
        return Err(forbidden(
            "COMPANY_TAX_AUTHORITY_REQUIRED",
            "Use a Company Finance assignment for statutory identities and documents.",
        ));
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

/// Execute a plan whose binds are all text (or null).
async fn json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql));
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

/// Lowercase hex SHA-256 of the retained CSV text, exactly like the
/// TS platform `sha256` helper over the string's UTF-8 bytes.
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

/// Verify one retained package row exactly like the TS application
/// layer: the SHA-256 of `export_csv` must equal `export_sha256`.
pub fn verify_withholding_package_export(row: &Value) -> Result<WithholdingPackageExport, Error> {
    let content = text_field(row, "export_csv")?;
    let sha256 = text_field(row, "export_sha256")?;
    if sha256_hex(content) != sha256 {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WITHHOLDING_EXPORT_CHECKSUM_INVALID",
            "The retained manual filing workpaper failed its source checksum.",
        )
        .into());
    }
    Ok(WithholdingPackageExport {
        content: content.to_owned(),
        sha256: sha256.to_owned(),
        form_kind: text_field(row, "form_kind")?.to_owned(),
        month: text_field(row, "month")?.to_owned(),
    })
}

/// Withholding-month workspace: the Company's packages with their
/// remittance state and the bank candidates for remittance matching,
/// exactly as the TS repository ports returned them (object keys in
/// the TS port order).
pub async fn read_finance_withholding_month_workspace(
    c: &mut PgConnection,
    company: &str,
    facts: &WithholdingMonthReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    finance_withholding_month_authorized(facts)?;
    let packages = json_rows(c, RD_WITHHOLDING_REMIT_PACKAGE_LIST, &[Some(company)]).await?;
    let banks = json_rows(c, RD_WITHHOLDING_REMIT_BANK_CANDIDATES, &[Some(company)]).await?;
    Ok(serde_json::json!({
        "packages": packages,
        "banks": banks,
    }))
}

/// Manual-workpaper export: the one retained package of this Company,
/// checksum-verified before its CSV is returned. A missing package is
/// the TS `WITHHOLDING_PACKAGE_NOT_FOUND` 404.
pub async fn read_finance_withholding_month_export(
    c: &mut PgConnection,
    company: &str,
    package: &str,
    facts: &WithholdingMonthReadFacts,
) -> Result<WithholdingPackageExport, Error> {
    serializable(c).await?;
    valid_company(company)?;
    valid_package(package)?;
    finance_withholding_month_authorized(facts)?;
    let rows = json_rows(
        c,
        RD_WITHHOLDING_REMIT_PACKAGE,
        &[Some(package), Some(company)],
    )
    .await?;
    let row = rows.into_iter().next().ok_or_else(|| {
        Error::from(BusinessError::new(
            FailureKind::NotFound,
            "WITHHOLDING_PACKAGE_NOT_FOUND",
            "The Company monthly withholding workpaper was not found.",
        ))
    })?;
    verify_withholding_package_export(&row)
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

    fn granted() -> WithholdingMonthReadFacts {
        WithholdingMonthReadFacts {
            read: ReadFacts {
                has_permission: true,
                purchased: true,
                enforcement_disabled: false,
            },
            company_scoped: true,
        }
    }

    #[test]
    fn workspace_plans_resolve_with_one_company_bind_each() {
        let cases: [(&str, &str); 2] = [
            (
                RD_WITHHOLDING_REMIT_PACKAGE_LIST,
                "FROM finance_withholding_packages p LEFT JOIN finan",
            ),
            (
                RD_WITHHOLDING_REMIT_BANK_CANDIDATES,
                "FROM finance_bank_transactions t JOIN finance_bank_statements s",
            ),
        ];
        for (kind, fragment) in cases {
            let plan = read_statement(kind).unwrap();
            assert_eq!(plan.bind_count, 1, "{kind}");
            assert!(plan.sql.contains(fragment), "{kind}: {}", plan.sql);
        }
        let plan = read_statement(RD_WITHHOLDING_REMIT_PACKAGE).unwrap();
        assert_eq!(plan.bind_count, 2);
        assert_eq!(
            plan.sql,
            "SELECT * FROM finance_withholding_packages WHERE id=? AND company_id=?"
        );
    }

    #[test]
    fn postgres_sql_renumbers_binds_in_order() {
        assert_eq!(
            postgres_sql("SELECT * FROM finance_withholding_packages WHERE id=? AND company_id=?"),
            "SELECT * FROM finance_withholding_packages WHERE id=$1 AND company_id=$2"
        );
        assert_eq!(postgres_sql("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn sha256_hex_matches_known_vectors() {
        assert_eq!(
            sha256_hex(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn verify_export_accepts_matching_checksum_and_rejects_stale_one() {
        let row = serde_json::json!({
            "export_csv": "abc",
            "export_sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "form_kind": "pnd3",
            "month": "2026-11",
        });
        let exported = verify_withholding_package_export(&row).unwrap();
        assert_eq!(exported.content, "abc");
        assert_eq!(exported.form_kind, "pnd3");
        assert_eq!(exported.month, "2026-11");

        let stale = serde_json::json!({
            "export_csv": "abc",
            "export_sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "form_kind": "pnd3",
            "month": "2026-11",
        });
        assert_eq!(
            code(&verify_withholding_package_export(&stale).unwrap_err()),
            "WITHHOLDING_EXPORT_CHECKSUM_INVALID"
        );

        let incomplete = serde_json::json!({"export_csv": "abc"});
        assert_eq!(
            code(&verify_withholding_package_export(&incomplete).unwrap_err()),
            "FINANCE_WITHHOLDING_MONTH_WORKSPACE_UNAVAILABLE"
        );
    }

    #[test]
    fn authorize_requires_permission_then_tax_purchase_then_company_scope() {
        let denied = finance_withholding_month_authorized(&WithholdingMonthReadFacts {
            read: ReadFacts {
                has_permission: false,
                ..granted().read
            },
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");

        let unpurchased = finance_withholding_month_authorized(&WithholdingMonthReadFacts {
            read: ReadFacts {
                purchased: false,
                ..granted().read
            },
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");

        let branch_scoped = finance_withholding_month_authorized(&WithholdingMonthReadFacts {
            company_scoped: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&branch_scoped), "COMPANY_TAX_AUTHORITY_REQUIRED");

        assert!(
            finance_withholding_month_authorized(&WithholdingMonthReadFacts {
                read: ReadFacts {
                    purchased: false,
                    enforcement_disabled: true,
                    ..granted().read
                },
                ..granted()
            })
            .is_ok()
        );
        assert!(finance_withholding_month_authorized(&granted()).is_ok());
    }

    #[test]
    fn validate_scopes_reject_empty_and_overlong_values() {
        assert!(valid_company("company-1").is_ok());
        assert!(valid_package("package-1").is_ok());
        assert_eq!(
            code(&valid_package("").unwrap_err()),
            "FINANCE_WITHHOLDING_MONTH_WORKSPACE_UNAVAILABLE"
        );
        let overlong = "x".repeat(201);
        assert_eq!(
            code(&valid_company(&overlong).unwrap_err()),
            "FINANCE_WITHHOLDING_MONTH_WORKSPACE_UNAVAILABLE"
        );
    }

    #[test]
    fn parse_row_roundtrips_and_rejects_garbage() {
        let row = parse(r#"{"id":"pkg-1","status":"draft"}"#.to_owned()).unwrap();
        assert_eq!(row.get("status").and_then(Value::as_str), Some("draft"));
        assert_eq!(
            code(&parse("not-json".to_owned()).unwrap_err()),
            "FINANCE_WITHHOLDING_MONTH_WORKSPACE_UNAVAILABLE"
        );
    }
}
