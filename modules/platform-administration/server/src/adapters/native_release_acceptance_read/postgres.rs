//! PostgreSQL execution for the native release-acceptance reads. Every
//! statement renders byte-identically to the retired TypeScript repository
//! reads (see the `?`-form renderers and their pinned hashes below); only the
//! `?` binds become `$n`. Projections are copied byte-exact from the owning
//! modules, as in `release_predicate.rs`. The currency probe reuses the
//! owner predicate generator instead of a second copy.

use crate::adapters::native_release_acceptance_read::application::{
    ReleaseAcceptanceRead, ReleaseAcceptanceReadFuture,
};
use crate::adapters::native_release_acceptance_read::domain::{
    source_invalid, unavailable, valid_id, valid_text, BranchesFact, CurrencyFact, FinanceOwnerRow,
    ReleaseEvidenceRow, ReleaseInputFacts, ReleaseReviewRow, ReleaseRow, RevisionFact, SetupFact,
    MAX_REVIEWS,
};
use crate::adapters::platform_read_head::{
    render_projection_from_head, render_row_head, render_select_one_from_where,
};
use crate::adapters::release_predicate::{
    release_currency_predicate, release_revision_table, ReleaseScopeVersion,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Arguments, PgConnection, Row};

const TABLE: &str = "company_release_acceptances";
const COMPANY_BUSINESS_ACCEPTANCE: &str =
    "SELECT \"company_id\",\"status\",\"version\" FROM company_business_acceptance";
const ORGANIZATION_NODES: &str = "SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes";
const ASSIGNMENTS: &str = "SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments";

const REVIEWS_PREDICATE: &str = "a.id=g.assignment_id\n     AND a.company_id=g.company_id AND a.user_id=g.reviewer_id AND a.scope_kind='holding'\n     AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n     AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n     AND iam_role_allows(a.role,a.company_id,g.permission)\n     AND NOT iam_same_person(g.reviewer_id,?,g.company_id)";

/// `releaseRevisionReadSql(scope)` from the retired TypeScript repository.
pub fn revision_sql(scope: ReleaseScopeVersion) -> String {
    render_row_head(
        "revision",
        "company_id=?",
        "",
        release_revision_table(scope),
    )
}

/// `businessAcceptanceSetupSql('?', { columns: 'version,status' })`.
pub fn setup_sql() -> String {
    render_projection_from_head(
        "version,status",
        COMPANY_BUSINESS_ACCEPTANCE,
        "company_business_acceptance",
        "company_id=?",
    )
}

/// `activeBranchCountSql('?', { countAlias: 'count' })` (unqualified head).
pub fn branches_sql() -> String {
    render_projection_from_head(
        "count(*) count",
        ORGANIZATION_NODES,
        "organization_nodes",
        "company_id=? AND kind='branch' AND status='active'",
    )
}

/// `SELECT ${releaseCurrencyPredicate('?')} AS compatible`.
pub fn currency_sql() -> String {
    format!("SELECT {} AS compatible", release_currency_predicate("?"))
}

/// `latestReleaseRowSql('*', …)` for the id and scope lookup arms.
pub fn row_sql(by_id: bool) -> String {
    let predicate = if by_id {
        "company_id=? AND id=?"
    } else {
        "company_id=? AND scope_version=?"
    };
    render_row_head(
        "*",
        predicate,
        " ORDER BY created_at DESC,id DESC LIMIT 1",
        TABLE,
    )
}

/// `latestReleaseRowSql('id','AND scope_version=?')`.
pub fn latest_sql() -> String {
    render_row_head(
        "id",
        "company_id=? AND scope_version=?",
        " ORDER BY created_at DESC,id DESC LIMIT 1",
        TABLE,
    )
}

/// The retired TypeScript `reviews` statement, binds in repository order.
pub fn reviews_sql() -> String {
    let derived =
        render_select_one_from_where(&format!("({ASSIGNMENTS}) a"), REVIEWS_PREDICATE, " ");
    format!(
        "SELECT g.*,EXISTS({derived}) authority_current\n     FROM company_release_gate_reviews g WHERE g.company_id=? AND g.release_id=?"
    )
}

/// `releaseAcceptanceRowSql('version,revoked_at','company_id=? AND id=?')`.
pub fn evidence_sql() -> String {
    render_row_head("version,revoked_at", "company_id=? AND id=?", "", TABLE)
}

/// The finance attachment `readOwner10` row head.
pub fn finance_sql() -> String {
    render_row_head(
        "company_id,NULL::text branch_id,NULL::text department_id,version",
        "id=? AND company_id=?",
        "",
        TABLE,
    )
}

/// Render each `?` bind as `$1`, `$2`, … in order. No rendered statement
/// carries a literal `?` outside its bind positions.
pub fn bind_sql(rendered: &str) -> String {
    let mut bound = String::with_capacity(rendered.len() + 8);
    let mut index = 0usize;
    for ch in rendered.chars() {
        if ch == '?' {
            index += 1;
            bound.push('$');
            bound.push_str(&index.to_string());
        } else {
            bound.push(ch);
        }
    }
    bound
}

fn str_args(values: &[&str]) -> Result<sqlx::postgres::PgArguments, TxError> {
    let mut args = sqlx::postgres::PgArguments::default();
    for value in values {
        args.add((*value).to_owned()).map_err(|_| failed())?;
    }
    Ok(args)
}

type TxError = PgTransactionError<BusinessError>;

fn failed() -> TxError {
    PgTransactionError::Business(source_invalid())
}

fn persistence(error: TxError) -> BusinessError {
    match error {
        TxError::Business(error) => error,
        TxError::Persistence(_) => unavailable(),
    }
}

fn text(row: &sqlx::postgres::PgRow, name: &str) -> Result<String, TxError> {
    let value: String = row.try_get(name).map_err(|_| failed())?;
    if valid_text(&value) {
        Ok(value)
    } else {
        Err(failed())
    }
}

fn int(row: &sqlx::postgres::PgRow, name: &str) -> Result<i64, TxError> {
    row.try_get(name).map_err(|_| failed())
}

fn opt_int(row: &sqlx::postgres::PgRow, name: &str) -> Result<Option<i64>, TxError> {
    row.try_get(name).map_err(|_| failed())
}

fn release_row(row: &sqlx::postgres::PgRow) -> Result<ReleaseRow, TxError> {
    Ok(ReleaseRow {
        id: text(row, "id")?,
        company_id: text(row, "company_id")?,
        scope_version: text(row, "scope_version")?,
        software_version: text(row, "software_version")?,
        configuration_revision: int(row, "configuration_revision")?,
        setup_version: int(row, "setup_version")?,
        evidence_sha256: text(row, "evidence_sha256")?,
        evidence_json: text(row, "evidence_json")?,
        requested_by: text(row, "requested_by")?,
        version: int(row, "version")?,
        revoked_at: opt_int(row, "revoked_at")?,
        reason: text(row, "reason")?,
        created_at: int(row, "created_at")?,
        updated_at: int(row, "updated_at")?,
    })
}

pub struct PgReleaseAcceptanceRead {
    pool: DatabasePool,
}

impl PgReleaseAcceptanceRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

impl ReleaseAcceptanceRead for PgReleaseAcceptanceRead {
    fn input_facts<'a>(
        &'a self,
        company: &'a str,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, ReleaseInputFacts> {
        let unit = self.unit();
        let company = company.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                Box::pin(async move {
                    let c: &mut PgConnection = &mut *connection;
                    let revision_row = sqlx::query_with(
                        sqlx::AssertSqlSafe(bind_sql(&revision_sql(scope))),
                        str_args(&[&company])?,
                    )
                            .fetch_optional(&mut *c)
                            .await
                            .map_err(|_| failed())?;
                    let revision = match &revision_row {
                        Some(row) => Some(RevisionFact {
                            revision: int(row, "revision")?,
                        }),
                        None => None,
                    };
                    let setup_row = sqlx::query_with(
                        sqlx::AssertSqlSafe(bind_sql(&setup_sql())),
                        str_args(&[&company])?,
                    )
                        .fetch_optional(&mut *c)
                        .await
                        .map_err(|_| failed())?;
                    let setup = match &setup_row {
                        Some(row) => Some(SetupFact {
                            version: int(row, "version")?,
                            status: text(row, "status")?,
                        }),
                        None => None,
                    };
                    let branches_row = sqlx::query_with(
                        sqlx::AssertSqlSafe(bind_sql(&branches_sql())),
                        str_args(&[&company])?,
                    )
                        .fetch_one(&mut *c)
                        .await
                        .map_err(|_| failed())?;
                    let branches = Some(BranchesFact {
                        count: int(&branches_row, "count")?,
                    });
                    let currency_row = sqlx::query_with(
                        sqlx::AssertSqlSafe(bind_sql(&currency_sql())),
                        str_args(&[&company])?,
                    )
                        .fetch_one(&mut *c)
                        .await
                        .map_err(|_| failed())?;
                    let compatible: bool =
                        currency_row.try_get("compatible").map_err(|_| failed())?;
                    Ok(ReleaseInputFacts {
                        revision,
                        setup,
                        branches,
                        currency: Some(CurrencyFact { compatible }),
                    })
                })
            })
            .await
            .map_err(persistence)
        })
    }

    fn row<'a>(
        &'a self,
        company: &'a str,
        release_id: Option<&'a str>,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseRow>> {
        let unit = self.unit();
        let company = company.to_owned();
        let release_id = release_id.map(str::to_owned);
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let release_id = release_id.clone();
                Box::pin(async move {
                    let c: &mut PgConnection = &mut *connection;
                    let found = match &release_id {
                        Some(id) => sqlx::query_with(
                            sqlx::AssertSqlSafe(bind_sql(&row_sql(true))),
                            str_args(&[&company, id])?,
                        )
                            .fetch_optional(&mut *c)
                            .await
                            .map_err(|_| failed())?,
                        None => sqlx::query_with(
                            sqlx::AssertSqlSafe(bind_sql(&row_sql(false))),
                            str_args(&[&company, scope.version()])?,
                        )
                            .fetch_optional(&mut *c)
                            .await
                            .map_err(|_| failed())?,
                    };
                    found.as_ref().map(release_row).transpose()
                })
            })
            .await
            .map_err(persistence)
        })
    }

    fn latest<'a>(
        &'a self,
        company: &'a str,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<String>> {
        let unit = self.unit();
        let company = company.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                Box::pin(async move {
                    let c: &mut PgConnection = &mut *connection;
                    let found = sqlx::query_with(
                        sqlx::AssertSqlSafe(bind_sql(&latest_sql())),
                        str_args(&[&company, scope.version()])?,
                    )
                        .fetch_optional(&mut *c)
                        .await
                        .map_err(|_| failed())?;
                    match &found {
                        Some(row) => {
                            let id = text(row, "id")?;
                            if valid_id(&id) {
                                Ok(Some(id))
                            } else {
                                Err(failed())
                            }
                        }
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(persistence)
        })
    }

    fn reviews<'a>(
        &'a self,
        company: &'a str,
        release_id: &'a str,
        requested_by: &'a str,
    ) -> ReleaseAcceptanceReadFuture<'a, Vec<ReleaseReviewRow>> {
        let unit = self.unit();
        let company = company.to_owned();
        let release_id = release_id.to_owned();
        let requested_by = requested_by.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let release_id = release_id.clone();
                let requested_by = requested_by.clone();
                Box::pin(async move {
                    let c: &mut PgConnection = &mut *connection;
                    let rows = sqlx::query_with(
                        sqlx::AssertSqlSafe(bind_sql(&reviews_sql())),
                        str_args(&[&requested_by, &company, &release_id])?,
                    )
                        .fetch_all(&mut *c)
                        .await
                        .map_err(|_| failed())?;
                    if rows.len() > MAX_REVIEWS {
                        return Err(failed());
                    }
                    let mut reviews = Vec::with_capacity(rows.len());
                    for row in &rows {
                        reviews.push(ReleaseReviewRow {
                            criterion_id: text(row, "criterion_id")?,
                            state: text(row, "state")?,
                            reviewer_id: text(row, "reviewer_id")?,
                            reason: text(row, "reason")?,
                            reviewed_at: int(row, "reviewed_at")?,
                            authority_current: row
                                .try_get("authority_current")
                                .map_err(|_| failed())?,
                        });
                    }
                    Ok(reviews)
                })
            })
            .await
            .map_err(persistence)
        })
    }

    fn evidence_row<'a>(
        &'a self,
        company: &'a str,
        release_id: &'a str,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseEvidenceRow>> {
        let unit = self.unit();
        let company = company.to_owned();
        let release_id = release_id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let release_id = release_id.clone();
                Box::pin(async move {
                    let c: &mut PgConnection = &mut *connection;
                    let found = sqlx::query_with(
                        sqlx::AssertSqlSafe(bind_sql(&evidence_sql())),
                        str_args(&[&company, &release_id])?,
                    )
                        .fetch_optional(&mut *c)
                        .await
                        .map_err(|_| failed())?;
                    match &found {
                        Some(row) => Ok(Some(ReleaseEvidenceRow {
                            version: int(row, "version")?,
                            revoked_at: opt_int(row, "revoked_at")?,
                        })),
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(persistence)
        })
    }

    fn finance_owner<'a>(
        &'a self,
        company: &'a str,
        target_id: &'a str,
    ) -> ReleaseAcceptanceReadFuture<'a, Option<FinanceOwnerRow>> {
        let unit = self.unit();
        let company = company.to_owned();
        let target_id = target_id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let target_id = target_id.clone();
                Box::pin(async move {
                    let c: &mut PgConnection = &mut *connection;
                    let found = sqlx::query_with(
                        sqlx::AssertSqlSafe(bind_sql(&finance_sql())),
                        str_args(&[&target_id, &company])?,
                    )
                        .fetch_optional(&mut *c)
                        .await
                        .map_err(|_| failed())?;
                    match &found {
                        Some(row) => Ok(Some(FinanceOwnerRow {
                            company_id: text(row, "company_id")?,
                            branch_id: row.try_get("branch_id").map_err(|_| failed())?,
                            department_id: row.try_get("department_id").map_err(|_| failed())?,
                            version: int(row, "version")?,
                        })),
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(persistence)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    #[test]
    fn rendered_sql_is_byte_identical_to_the_retired_typescript() {
        // Hashes/lengths of the strings rendered by the retired TypeScript
        // repository reads (oracle generated from the TS renderers).
        for (sql, len, hash) in [
            (
                revision_sql(ReleaseScopeVersion::Production),
                65,
                "9f5d714fa5d12f33e63c1944be307c245d7f63f365c6592607d638006308d535",
            ),
            (
                revision_sql(ReleaseScopeVersion::Legal),
                71,
                "d30fd7e6c5bfeaa372dcaaa88e7f0ad7b197746b138880b349767d629ca60629",
            ),
            (
                setup_sql(),
                147,
                "10b42439c30864fc32ce1ebc64ed83e59609049427c419f0c4a1c8c69fbd988b",
            ),
            (
                branches_sql(),
                236,
                "fd1535555fbb376bcb2499c2b67e6dc9d68344185b5d2a54ee11a8daab2e4087",
            ),
            (
                currency_sql(),
                1517,
                "cf2f5d2217e0bcfd55f5eaf6dffe2e29bc3039b0067e65ecc8303e7f1ce6f108",
            ),
            (
                row_sql(true),
                110,
                "0a84d360fa79ecf5e4be6b065f6c07ad2492eec37d36a6382d13f27615b80b56",
            ),
            (
                row_sql(false),
                121,
                "fe0c8ad95e092a091f6216fef1daef7605eef8e53d325f76c70dfad15d45490d",
            ),
            (
                latest_sql(),
                122,
                "f03e55f963f152000035aa5a27e6194908dea25cc704fff7a0cfdd93fd66dda4",
            ),
            (
                evidence_sql(),
                86,
                "7bbf591b6ca0ae0ad49c1d5b46b2085e6cd29eecd8a11ca30c90919e1f233fa7",
            ),
            (
                finance_sql(),
                132,
                "5682ddb79369b627509cec8b4733569289866b03caad0aeda5e884e7963ea8c6",
            ),
            (
                reviews_sql(),
                775,
                "fed33514c5df603e8982a9af8b98743aa99fb645e1a3234c72ff607a0582381d",
            ),
        ] {
            assert_eq!(sql.len(), len, "{sql}");
            assert_eq!(sha(&sql), hash, "{sql}");
            for banned in [
                "INSERT INTO",
                "UPDATE ",
                "DELETE FROM",
                "LOCK TABLE",
                "FOR UPDATE",
                "FOR SHARE",
            ] {
                assert!(!sql.contains(banned), "{banned} in {sql}");
            }
        }
        assert_eq!(
            currency_sql(),
            format!("SELECT {} AS compatible", release_currency_predicate("?"))
        );
    }

    #[test]
    fn binds_render_in_order_without_literal_placeholders() {
        assert_eq!(bind_sql("a=? AND b=?"), "a=$1 AND b=$2");
        assert_eq!(
            bind_sql(&revision_sql(ReleaseScopeVersion::Legal)),
            "SELECT revision FROM company_legal_release_revisions WHERE company_id=$1"
        );
        let reviews = bind_sql(&reviews_sql());
        assert!(!reviews.contains('?'));
        assert!(reviews.contains("iam_same_person(g.reviewer_id,$1,g.company_id)"));
        assert!(reviews.contains("g.company_id=$2 AND g.release_id=$3"));
        let finance = bind_sql(&finance_sql());
        assert!(finance.contains("WHERE id=$1 AND company_id=$2"));
    }
}
