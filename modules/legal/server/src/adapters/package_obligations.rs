//! Native Legal package-obligation settlement read.
//!
//! The caller (Commercial settlement composition) owns the serializable
//! Holding unit and Company authority. It first fences the Legal sources
//! with [`lock_legal_package_obligation_sources`] on that unit, then reads
//! with [`read_legal_package_obligations`] on the same connection, so the
//! snapshot observes the caller's uncommitted effects under the source
//! locks. The SQL and lock statements stay in the owner's JSON contracts
//! (`package-obligation-plan-sources.json`, `legal-lock-plan-sources.json`);
//! no caller SQL is accepted. There is no HTTP route for this arm.
use crate::adapters::native_lock_plan::{LEGAL_LOCK_PACKAGE_OBLIGATIONS, legal_lock_plan_sql};
use crate::adapters::native_read_plan::{RD_PACKAGE_OBLIGATIONS, plan_legal_read};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// The only Legal package scope this settlement arm serves.
pub const LEGAL_PACKAGE_OBLIGATION_PACKAGE: &str = "legal";
/// The only Legal package version this settlement arm serves.
pub const LEGAL_PACKAGE_OBLIGATION_VERSION: i64 = 1;
/// The owning module id reported for every Legal settlement observation.
pub const LEGAL_PACKAGE_OBLIGATION_MODULE: &str = "legal";

const MAX_SAFE_NOW: i64 = 9_007_199_254_740_991;

fn scope_required() -> Error {
    BusinessError::invalid(
        "LEGAL_PACKAGE_OBLIGATION_SCOPE_REQUIRED",
        "Use one bounded Legal package obligation scope.",
    )
    .into()
}

fn source_required() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_PACKAGE_OBLIGATION_SOURCE_REQUIRED",
        "Lock the Legal package-obligation sources on the settlement unit first.",
    )
    .into()
}

/// One retained obligation fact row (`kind`, `id`, `fact` text).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LegalPackageObligationFact {
    pub kind: String,
    pub id: String,
    pub fact: String,
}

/// Company-wide retained Legal obligations for one settlement observation.
/// Mirrors the retained TS result shape; content stays owner-private and
/// only the count and digest leave this crate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegalPackageObligationObservation {
    pub company_id: String,
    pub package_id: String,
    pub module_id: &'static str,
    pub observed_at: i64,
    pub revision: String,
    pub outstanding: usize,
}

#[derive(Serialize)]
struct RevisionInput<'a> {
    #[serde(rename = "companyId")]
    company_id: &'a str,
    #[serde(rename = "packageId")]
    package_id: &'a str,
    #[serde(rename = "packageVersion")]
    package_version: i64,
    facts: &'a [LegalPackageObligationFact],
}

/// Digest of one observation snapshot, sha256 of the compact JSON shape
/// `{companyId,packageId,packageVersion,facts}` in that key order — the
/// same shape the retained TS read hashed.
pub fn legal_package_obligation_revision(
    company_id: &str,
    package_id: &str,
    package_version: i64,
    facts: &[LegalPackageObligationFact],
) -> String {
    let input = RevisionInput {
        company_id,
        package_id,
        package_version,
        facts,
    };
    let text = serde_json::to_string(&input).expect("revision input serializes");
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn require_scope(
    company_id: &str,
    package_id: &str,
    package_version: i64,
    module_id: &str,
    now: i64,
) -> Result<(), Error> {
    if company_id.is_empty()
        || company_id.chars().count() > 200
        || package_id != LEGAL_PACKAGE_OBLIGATION_PACKAGE
        || package_version != LEGAL_PACKAGE_OBLIGATION_VERSION
        || module_id != LEGAL_PACKAGE_OBLIGATION_MODULE
        || !(0..=MAX_SAFE_NOW).contains(&now)
    {
        return Err(scope_required());
    }
    Ok(())
}

fn active(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(source_required());
    }
    Ok(())
}

/// Exact owner lock statement for the package-obligation sources.
pub fn legal_package_obligation_lock_sql() -> Option<&'static str> {
    legal_lock_plan_sql(LEGAL_LOCK_PACKAGE_OBLIGATIONS)
}

/// Fence every Legal obligation source relation for the duration of the
/// caller's unit. Must run before [`read_legal_package_obligations`] on
/// the same connection.
pub async fn lock_legal_package_obligation_sources(c: &mut PgConnection) -> Result<(), Error> {
    active(c)?;
    let sql = legal_package_obligation_lock_sql().ok_or_else(source_required)?;
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(&mut *c)
        .await?;
    Ok(())
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Planned read statement with `?` placeholders renumbered to `$1`/`$2`
/// for sqlx. Planning re-validates the exact two binds.
fn statement(company_id: &str, now: i64) -> Result<String, Error> {
    let planned = plan_legal_read(RD_PACKAGE_OBLIGATIONS, &[json!(company_id), json!(now)])
        .map_err(|_| scope_required())?;
    Ok(numbered(&planned.sql))
}

/// Read every retained Legal obligation for the Company on the caller's
/// unit. The caller must hold the source lock from
/// [`lock_legal_package_obligation_sources`] on this same connection;
/// authority and commit stay with the caller.
pub async fn read_legal_package_obligations(
    c: &mut PgConnection,
    company_id: &str,
    package_id: &str,
    package_version: i64,
    module_id: &str,
    now: i64,
) -> Result<LegalPackageObligationObservation, Error> {
    require_scope(company_id, package_id, package_version, module_id, now)?;
    active(c)?;
    let sql = statement(company_id, now)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company_id)
        .bind(now)
        .fetch_all(&mut *c)
        .await?;
    let mut facts = Vec::with_capacity(rows.len());
    for row in &rows {
        facts.push(LegalPackageObligationFact {
            kind: row.try_get("kind")?,
            id: row.try_get("id")?,
            fact: row.try_get("fact")?,
        });
    }
    let outstanding = facts.len();
    Ok(LegalPackageObligationObservation {
        company_id: company_id.to_owned(),
        package_id: package_id.to_owned(),
        module_id: LEGAL_PACKAGE_OBLIGATION_MODULE,
        observed_at: now,
        revision: legal_package_obligation_revision(
            company_id,
            package_id,
            package_version,
            &facts,
        ),
        outstanding,
    })
}

/// Outstanding count for the Commercial settlement policy arm. Fails
/// closed on any scope outside `legal` v1.
pub async fn legal_package_obligation_outstanding(
    c: &mut PgConnection,
    company_id: &str,
    package_id: &str,
    package_version: i64,
    module_id: &str,
    now: i64,
) -> Result<i64, Error> {
    let observation =
        read_legal_package_obligations(c, company_id, package_id, package_version, module_id, now)
            .await?;
    i64::try_from(observation.outstanding).map_err(|_| {
        Error::from(BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_PACKAGE_OBLIGATION_LIMIT",
            "The settlement exceeds this bounded count.",
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_plan::package_obligation_plan_sql;

    fn business(error: Error) -> BusinessError {
        match error {
            PgTransactionError::Business(e) => e,
            PgTransactionError::Persistence(_) => panic!("persistence error"),
        }
    }

    fn fact() -> LegalPackageObligationFact {
        LegalPackageObligationFact {
            kind: "retention-policy".into(),
            id: "policy-one".into(),
            fact: "{\"id\":\"policy-one\"}".into(),
        }
    }

    #[test]
    fn revision_matches_the_retained_ts_json_shape() {
        assert_eq!(
            legal_package_obligation_revision("company-a", "legal", 1, &[fact()]),
            "f017d3c009c43a6eefdf526c336d626554efb8282db8d17df8f97d32c6540559"
        );
        assert_eq!(
            legal_package_obligation_revision("company-a", "legal", 1, &[]),
            "4d2daeec49d89233b861efe05b967b3aa649f731919414dac48c9c3c34bb2144"
        );
    }

    #[test]
    fn scope_accepts_only_legal_v1() {
        assert!(require_scope("company-a", "legal", 1, "legal", 123).is_ok());
        for (company, package, version, module, now) in [
            ("", "legal", 1, "legal", 1),
            ("company-a", "planning", 1, "legal", 1),
            ("company-a", "legal", 2, "legal", 1),
            ("company-a", "legal", 1, "planning", 1),
            ("company-a", "legal", 1, "legal", -1),
            ("company-a", "legal", 1, "legal", MAX_SAFE_NOW + 1),
        ] {
            let error =
                business(require_scope(company, package, version, module, now).unwrap_err());
            assert_eq!(
                error,
                BusinessError::invalid(
                    "LEGAL_PACKAGE_OBLIGATION_SCOPE_REQUIRED",
                    "Use one bounded Legal package obligation scope."
                )
            );
        }
        let long = "x".repeat(201);
        assert!(require_scope(&long, "legal", 1, "legal", 1).is_err());
    }

    #[test]
    fn statement_rebinds_the_two_contract_placeholders() {
        let sql = statement("company-a", 123).expect("statement");
        assert!(sql.contains("$1::text company_id"), "{sql:.80}");
        assert!(sql.contains("$2::bigint now_ms"), "{sql:.80}");
        assert_eq!(sql.matches('?').count(), 0);
        let contract = package_obligation_plan_sql();
        assert_eq!(contract.matches('?').count(), 2);
        assert_eq!(sql.replace("$1", "?").replace("$2", "?"), contract);
        assert!(statement("", 1).is_err());
        assert!(statement("company-a", -1).is_err());
    }

    #[test]
    fn lock_sql_is_the_closed_contract_statement() {
        let sql = legal_package_obligation_lock_sql().expect("lock sql");
        assert_eq!(
            sql,
            legal_lock_plan_sql(LEGAL_LOCK_PACKAGE_OBLIGATIONS).unwrap()
        );
        assert!(sql.starts_with("LOCK TABLE legal_items,"), "{sql:.60}");
        assert!(sql.ends_with("IN SHARE MODE"));
        assert_eq!(sql.matches('?').count(), 0);
    }

    /// Live-PostgreSQL proof for the async lock/read bodies (Step B).
    /// Ignored by default: set `ERPX_LEGAL_PACKAGE_OBLIGATION_PG_URL` to a
    /// migrated Holding database URL (and optionally
    /// `ERPX_LEGAL_PACKAGE_OBLIGATION_PG_COMPANY`, default `acme-co`), then run
    /// `cargo test -p erpx-legal-server --lib postgres_lock_and_read -- --ignored`.
    /// The test only locks and reads, then rolls back; it writes nothing.
    #[tokio::test]
    #[ignore = "needs ERPX_LEGAL_PACKAGE_OBLIGATION_PG_URL (migrated Holding DB)"]
    async fn postgres_lock_and_read_execute_on_settlement_unit() {
        use sqlx::Connection as _;
        let url = std::env::var("ERPX_LEGAL_PACKAGE_OBLIGATION_PG_URL")
            .expect("set ERPX_LEGAL_PACKAGE_OBLIGATION_PG_URL to a migrated Holding DB");
        let company = std::env::var("ERPX_LEGAL_PACKAGE_OBLIGATION_PG_COMPANY")
            .unwrap_or_else(|_| "acme-co".to_owned());
        let mut connection = PgConnection::connect(&url).await.expect("connect PG");
        assert_eq!(
            business(
                lock_legal_package_obligation_sources(&mut connection)
                    .await
                    .unwrap_err()
            ),
            business(source_required())
        );
        let mut tx = connection.begin().await.expect("begin settlement unit");
        lock_legal_package_obligation_sources(&mut tx)
            .await
            .expect("lock sources");
        let observation =
            read_legal_package_obligations(&mut tx, &company, "legal", 1, "legal", 123)
                .await
                .expect("read obligations");
        assert_eq!(observation.company_id, company);
        assert_eq!(observation.package_id, "legal");
        assert_eq!(observation.module_id, "legal");
        assert_eq!(observation.observed_at, 123);
        assert_eq!(observation.revision.len(), 64);
        let outstanding =
            legal_package_obligation_outstanding(&mut tx, &company, "legal", 1, "legal", 123)
                .await
                .expect("outstanding count");
        assert_eq!(outstanding, i64::try_from(observation.outstanding).unwrap());
        match read_legal_package_obligations(&mut tx, &company, "finance", 1, "finance", 123).await
        {
            Err(e) => assert_eq!(business(e), business(scope_required())),
            Ok(_) => panic!("non-legal scope must fail closed"),
        }
        tx.rollback().await.expect("rollback");
    }

    #[test]
    fn scope_and_source_codes_are_pinned() {
        assert_eq!(
            business(scope_required()),
            BusinessError::invalid(
                "LEGAL_PACKAGE_OBLIGATION_SCOPE_REQUIRED",
                "Use one bounded Legal package obligation scope."
            )
        );
        assert_eq!(
            business(source_required()),
            BusinessError::new(
                FailureKind::Conflict,
                "LEGAL_PACKAGE_OBLIGATION_SOURCE_REQUIRED",
                "Lock the Legal package-obligation sources on the settlement unit first.",
            )
        );
    }
}
