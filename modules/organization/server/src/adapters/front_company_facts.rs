//! Front company facts over the Organization owner statements
//! (`front_company_brand_by_slug`, `front_company_branch_slug`,
//! `front_company_department_slug`,
//! `front_company_branch_department_slug`, `front_company_actor_slug`),
//! mirroring the retained TypeScript `frontCompanyFacts` port
//! (`adapters/front-company-facts.ts`) statement-for-statement. No SQL
//! text is invented here; statements come only from
//! `organization_owner_write::owner_statement`.
//!
//! This executor is deliberately separate from `workspace_choices`:
//! that module's Front slug reads were removed by concurrent WIP, and
//! the Front authority legs need the facts without reverting it.
use crate::adapters::organization_owner_write::{
    owner_statement, FRONT_COMPANY_ACTOR_SLUG, FRONT_COMPANY_BRANCH_DEPARTMENT_SLUG,
    FRONT_COMPANY_BRANCH_SLUG, FRONT_COMPANY_BRAND_BY_SLUG, FRONT_COMPANY_DEPARTMENT_SLUG,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{json, Value};
use sqlx::postgres::{PgArguments, PgConnection, PgRow};
use sqlx::{Arguments, Row};
use std::collections::BTreeMap;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_CHOICE_UNAVAILABLE",
        "The workspace choices are temporarily unavailable.",
    )
}

fn transaction(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn positional_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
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

fn plan_args(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut args = PgArguments::default();
    for value in values {
        match value {
            Value::String(text) => args.add(text.clone()),
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    args.add(int)
                } else if let Some(float) = number.as_f64() {
                    args.add(float)
                } else {
                    return Err(unavailable());
                }
            }
            Value::Bool(flag) => args.add(*flag),
            Value::Null => args.add(None::<String>),
            other => args.add(other.to_string()),
        }
        .map_err(|_| unavailable())?;
    }
    Ok(args)
}

async fn planned_rows(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Vec<PgRow>, BusinessError> {
    let (sql, bound) = owner_statement(kind, values).map_err(|_| unavailable())?;
    sqlx::query_with(
        sqlx::AssertSqlSafe(positional_sql(&sql)),
        plan_args(&bound)?,
    )
    .fetch_all(&mut *connection)
    .await
    .map_err(|_| unavailable())
}

fn row_text(row: &PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn row_optional_text(row: &PgRow, column: &str) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| unavailable())
}

/// One `frontCompanyFacts.companyBrand` row, field-for-field as the
/// retained port returned it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontCompanyBrandFact {
    pub id: String,
    pub slug: String,
    pub display_name: String,
    pub short_name: Option<String>,
    pub accent_color: Option<String>,
    pub logo_attachment_id: Option<String>,
    pub logo_publication_id: Option<String>,
}

/// One `front_company_branch_department_slug` row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontBranchDepartmentSlug {
    pub slug: String,
    pub branch_slug: String,
}

/// Pool-backed Front company facts keyed by Holding slug, mirroring
/// `frontCompanyFacts(write)` over each Holding pool. A Holding slug
/// without a registered pool fails closed (`unavailable`), never empty.
pub struct PgFrontCompanyFacts {
    pools: BTreeMap<String, DatabasePool>,
}

impl PgFrontCompanyFacts {
    pub fn new(pools: Vec<(String, DatabasePool)>) -> Self {
        Self {
            pools: pools.into_iter().collect(),
        }
    }

    fn pool(&self, holding_slug: &str) -> Result<DatabasePool, BusinessError> {
        self.pools
            .get(holding_slug)
            .cloned()
            .ok_or_else(unavailable)
    }

    async fn first_slug(
        &self,
        holding_slug: &str,
        kind: &str,
        values: &[Value],
    ) -> Result<Option<String>, BusinessError> {
        let pool = self.pool(holding_slug)?;
        let values = values.to_vec();
        let kind = kind.to_owned();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let values = values.clone();
                let kind = kind.clone();
                Box::pin(async move {
                    let rows = planned_rows(&mut *connection, &kind, &values).await?;
                    match rows.first() {
                        Some(row) => Ok(Some(row_text(row, "slug")?)),
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(transaction)
    }

    /// TS `frontCompanyFacts.companyBrand(companySlug)` over
    /// `front_company_brand_by_slug`; first row wins, no row is `None`.
    pub async fn company_brand(
        &self,
        holding_slug: &str,
        company_slug: &str,
    ) -> Result<Option<FrontCompanyBrandFact>, BusinessError> {
        let pool = self.pool(holding_slug)?;
        let slug = company_slug.to_owned();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let slug = slug.clone();
                Box::pin(async move {
                    let rows = planned_rows(
                        &mut *connection,
                        FRONT_COMPANY_BRAND_BY_SLUG,
                        &[json!(slug)],
                    )
                    .await?;
                    match rows.first() {
                        Some(row) => Ok(Some(FrontCompanyBrandFact {
                            id: row_text(row, "id")?,
                            slug: row_text(row, "slug")?,
                            display_name: row_text(row, "display_name")?,
                            short_name: row_optional_text(row, "short_name")?,
                            accent_color: row_optional_text(row, "accent_color")?,
                            logo_attachment_id: row_optional_text(row, "logo_attachment_id")?,
                            logo_publication_id: row_optional_text(row, "logo_publication_id")?,
                        })),
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(transaction)
    }

    /// TS `frontCompanyFacts.branch(companyId, value)`.
    pub async fn branch_slug(
        &self,
        holding_slug: &str,
        company_id: &str,
        value: &str,
    ) -> Result<Option<String>, BusinessError> {
        self.first_slug(
            holding_slug,
            FRONT_COMPANY_BRANCH_SLUG,
            &[json!(company_id), json!(value)],
        )
        .await
    }

    /// TS `frontCompanyFacts.department(companyId, value)` (direct
    /// departments only: `branch_id IS NULL` in the owner statement).
    pub async fn department_slug(
        &self,
        holding_slug: &str,
        company_id: &str,
        value: &str,
    ) -> Result<Option<String>, BusinessError> {
        self.first_slug(
            holding_slug,
            FRONT_COMPANY_DEPARTMENT_SLUG,
            &[json!(company_id), json!(value)],
        )
        .await
    }

    /// TS `frontCompanyFacts.branchDepartment(companyId, value, value2)`
    /// where `value` is the department slug and `value2` the branch slug.
    pub async fn branch_department_slug(
        &self,
        holding_slug: &str,
        company_id: &str,
        department_value: &str,
        branch_value: &str,
    ) -> Result<Option<FrontBranchDepartmentSlug>, BusinessError> {
        let pool = self.pool(holding_slug)?;
        let company_id = company_id.to_owned();
        let department_value = department_value.to_owned();
        let branch_value = branch_value.to_owned();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let department_value = department_value.clone();
                let branch_value = branch_value.clone();
                Box::pin(async move {
                    let rows = planned_rows(
                        &mut *connection,
                        FRONT_COMPANY_BRANCH_DEPARTMENT_SLUG,
                        &[
                            json!(company_id),
                            json!(department_value),
                            json!(branch_value),
                        ],
                    )
                    .await?;
                    match rows.first() {
                        Some(row) => Ok(Some(FrontBranchDepartmentSlug {
                            slug: row_text(row, "slug")?,
                            branch_slug: row_text(row, "branch_slug")?,
                        })),
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(transaction)
    }

    /// TS `frontCompanyFacts.actorCompany(companyId, companyId2)`.
    pub async fn actor_company_slug(
        &self,
        holding_slug: &str,
        company_id: &str,
        company_id2: &str,
    ) -> Result<Option<String>, BusinessError> {
        self.first_slug(
            holding_slug,
            FRONT_COMPANY_ACTOR_SLUG,
            &[json!(company_id), json!(company_id2)],
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_statements_accept_the_retained_bind_shapes() {
        // Bind counts/order are the retained port's: brand [slug],
        // branch/department/actor [company, value], branch+department
        // [company, departmentSlug, branchSlug].
        assert!(owner_statement(FRONT_COMPANY_BRAND_BY_SLUG, &[json!("beta")]).is_ok());
        assert!(owner_statement(FRONT_COMPANY_BRANCH_SLUG, &[json!("co-1"), json!("hq")]).is_ok());
        assert!(owner_statement(
            FRONT_COMPANY_DEPARTMENT_SLUG,
            &[json!("co-1"), json!("front")]
        )
        .is_ok());
        assert!(owner_statement(
            FRONT_COMPANY_BRANCH_DEPARTMENT_SLUG,
            &[json!("co-1"), json!("front"), json!("hq")]
        )
        .is_ok());
        assert!(owner_statement(FRONT_COMPANY_ACTOR_SLUG, &[json!("co-1"), json!("co-1")]).is_ok());
    }

    #[test]
    fn positional_sql_numbers_every_placeholder() {
        assert_eq!(
            positional_sql("SELECT ? , x=? AND y=?"),
            "SELECT $1 , x=$2 AND y=$3"
        );
        assert_eq!(positional_sql("SELECT 1"), "SELECT 1");
    }
}
