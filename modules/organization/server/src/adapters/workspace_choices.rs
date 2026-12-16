//! Postgres workspace-choices reads (canonical Rust owner of the TS
//! `workspace-choices` adapter + application): per-Holding assignment
//! rows through the registered Organization owner plans, published
//! role scopes on the Holding unit, choice nodes through the nodes
//! plan, and Brand publication facts through the Brand owner reader.
//! No SQL text is invented here; statements come only from
//! `organization_owner_write::owner_statement` and the pinned
//! role-scopes projection (the switcher launcher's exact SQL).
use crate::adapters::organization_owner_write::{
    FRONT_ACTIVE_COMPANIES, FRONT_COMPANY_BRANCH_DEPARTMENT_SLUG, FRONT_COMPANY_BRANCH_SLUG,
    FRONT_COMPANY_BRAND_BY_SLUG, FRONT_COMPANY_DEPARTMENT_SLUG, WORKSPACE_CHOICE_ASSIGNMENT_BY_ID,
    WORKSPACE_CHOICE_ASSIGNMENTS, WORKSPACE_CHOICE_NODES, owner_statement,
};
use crate::domain::workspace_choices::{
    AssignmentRow, BrandFact, HoldingIdentity, NodeRow, filter_assignments, workspace_choice,
};
use erpx_brand_server::public::native_lane_39::{
    PgWorkspaceChoiceRead, WorkspaceChoice as BrandChoice, WorkspaceChoiceRead, valid_id,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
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

/// Published IAM role scopes per role for one Company (TS `iamRoles`
/// scopes projection over `pc_iam_roles_json`).
async fn role_scopes(
    connection: &mut PgConnection,
    company_id: &str,
    roles: &[String],
) -> Result<BTreeMap<String, Vec<String>>, BusinessError> {
    if roles.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows = sqlx::query(
        "SELECT r.id, v.scopes_json::text AS scopes_json FROM iam_roles r \
         JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id \
         AND v.revision=r.published_revision \
         WHERE r.company_id IN ('*',$1) AND r.id = ANY($2::text[]) AND r.status='active'",
    )
    .bind(company_id)
    .bind(roles)
    .fetch_all(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let mut scopes = BTreeMap::new();
    for row in &rows {
        let role = row_text(row, "id")?;
        let parsed: Value =
            serde_json::from_str(&row_text(row, "scopes_json")?).map_err(|_| unavailable())?;
        let values = parsed
            .as_array()
            .ok_or_else(unavailable)?
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        scopes.entry(role).or_insert(values);
    }
    Ok(scopes)
}

struct HoldingFacts {
    assignments: Vec<crate::domain::workspace_choices::ChoiceAssignment>,
    nodes: Vec<NodeRow>,
    company_ids: Vec<String>,
}

/// One Holding's assignment/node reads on its own unit (TS
/// `assignments` + `roleScopes` + `nodes` ports). Brands read after
/// the unit closes, through the Brand owner pool reader (the TS
/// native brand endpoint likewise runs outside this read).
async fn read_holding_facts(
    pool: &DatabasePool,
    user_id: &str,
    assignment_id: Option<&str>,
    now: i64,
) -> Result<HoldingFacts, BusinessError> {
    let user_id = user_id.to_owned();
    let assignment_id = assignment_id.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let user_id = user_id.clone();
            let assignment_id = assignment_id.clone();
            Box::pin(async move {
                let (kind, values): (&str, Vec<Value>) = match &assignment_id {
                    Some(id) => (
                        WORKSPACE_CHOICE_ASSIGNMENT_BY_ID,
                        vec![json!(user_id), json!(id), json!(now), json!(now)],
                    ),
                    None => (
                        WORKSPACE_CHOICE_ASSIGNMENTS,
                        vec![json!(user_id), json!(now), json!(now)],
                    ),
                };
                let rows = planned_rows(&mut *connection, kind, &values).await?;
                let mut wide = Vec::with_capacity(rows.len());
                for row in &rows {
                    wide.push(AssignmentRow {
                        role: row_text(row, "role")?,
                        company_id: row_text(row, "company_id")?,
                        company_name: row_text(row, "company_name")?,
                        scope_kind: row_text(row, "scope_kind")?,
                        scope_node_id: row_optional_text(row, "scope_node_id")?,
                    });
                }
                let mut companies: Vec<String> =
                    wide.iter().map(|a| a.company_id.clone()).collect();
                companies.sort();
                companies.dedup();
                let mut scopes = BTreeMap::new();
                for company_id in &companies {
                    let mut roles: Vec<String> = wide
                        .iter()
                        .filter(|a| &a.company_id == company_id)
                        .map(|a| a.role.clone())
                        .collect();
                    roles.sort();
                    roles.dedup();
                    scopes.insert(
                        company_id.clone(),
                        role_scopes(&mut *connection, company_id, &roles).await?,
                    );
                }
                let assignments = filter_assignments(&wide, &scopes);
                let mut company_ids: Vec<String> =
                    assignments.iter().map(|a| a.company_id.clone()).collect();
                company_ids.sort();
                company_ids.dedup();
                if company_ids.is_empty() {
                    return Ok(HoldingFacts {
                        assignments,
                        nodes: Vec::new(),
                        company_ids,
                    });
                }
                let values: Vec<Value> = company_ids.iter().map(|id| json!(id)).collect();
                let rows = planned_rows(&mut *connection, WORKSPACE_CHOICE_NODES, &values).await?;
                let mut nodes = Vec::with_capacity(rows.len());
                for row in &rows {
                    nodes.push(NodeRow {
                        id: row_text(row, "id")?,
                        kind: row_text(row, "kind")?,
                        slug: row_text(row, "slug")?,
                        display_name: row_text(row, "display_name")?,
                        company_id: row_text(row, "company_id")?,
                        branch_id: row_optional_text(row, "branch_id")?,
                        branch_slug: row_optional_text(row, "branch_slug")?,
                    });
                }
                Ok(HoldingFacts {
                    assignments,
                    nodes,
                    company_ids,
                })
            })
        })
        .await
        .map_err(transaction)
}

/// Brand facts for one Holding (TS `brands` port): the Brand owner
/// reader plus its response projection checks (bounded rows, valid
/// ids), which the native endpoint applies before rendering.
async fn read_brands(
    pool: &DatabasePool,
    company_ids: &[String],
) -> Result<Vec<BrandFact>, BusinessError> {
    if company_ids.is_empty() {
        return Ok(Vec::new());
    }
    let reader = PgWorkspaceChoiceRead::new(pool.clone());
    let rows: Vec<BrandChoice> = reader.workspace_choices(company_ids).await?;
    if rows.len() > 2000 {
        return Err(unavailable());
    }
    for row in &rows {
        let valid = valid_id(&row.scope_id)
            && row
                .primary_publication_id
                .as_deref()
                .map(valid_id)
                .unwrap_or(true);
        if !valid {
            return Err(unavailable());
        }
    }
    Ok(rows
        .into_iter()
        .map(|row| BrandFact {
            scope_kind: row.scope_kind.as_str().to_owned(),
            scope_id: row.scope_id,
            primary_publication_id: row.primary_publication_id,
        })
        .collect())
}

/// Published IAM role permissions per role for one Company (TS
/// `iamRoles` permissions projection over `pc_iam_roles_json`),
/// mirroring [`role_scopes`] on the same published-revision join.
async fn role_permissions(
    connection: &mut PgConnection,
    company_id: &str,
    roles: &[String],
) -> Result<BTreeMap<String, Vec<String>>, BusinessError> {
    if roles.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows = sqlx::query(
        "SELECT r.id, v.permissions_json::text AS permissions_json FROM iam_roles r \
         JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id \
         AND v.revision=r.published_revision \
         WHERE r.company_id IN ('*',$1) AND r.id = ANY($2::text[]) AND r.status='active'",
    )
    .bind(company_id)
    .bind(roles)
    .fetch_all(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let mut permissions = BTreeMap::new();
    for row in &rows {
        let role = row_text(row, "id")?;
        let parsed: Value =
            serde_json::from_str(&row_text(row, "permissions_json")?).map_err(|_| unavailable())?;
        let values = parsed
            .as_array()
            .ok_or_else(unavailable)?
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        permissions.entry(role).or_insert(values);
    }
    Ok(permissions)
}

/// One active-company row (`frontActiveCompanies`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontActiveCompanyRow {
    pub id: String,
    pub slug: String,
}

/// One Front company brand row (`frontCompanyBrand` existence leg).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontCompanyBrandRow {
    pub id: String,
    pub slug: String,
}

/// Pool-backed workspace choices over registered Holding pools keyed
/// by slug. Holdings without a pool are skipped by callers supplying
/// identities; a missing pool mid-enumeration fails closed.
pub struct PgWorkspaceChoices {
    pools: BTreeMap<String, DatabasePool>,
}

impl PgWorkspaceChoices {
    pub fn new(pools: Vec<(String, DatabasePool)>) -> Self {
        Self {
            pools: pools.into_iter().collect(),
        }
    }

    async fn business_choice(
        &self,
        holding: &HoldingIdentity,
        user_id: &str,
        assignment_id: Option<&str>,
        now: i64,
        include_inherited: bool,
    ) -> Result<Option<Value>, BusinessError> {
        let Some(pool) = self.pools.get(&holding.slug) else {
            return Err(unavailable());
        };
        let facts = read_holding_facts(pool, user_id, assignment_id, now).await?;
        if facts.company_ids.is_empty() {
            return Ok(None);
        }
        let brands = read_brands(pool, &facts.company_ids).await?;
        Ok(workspace_choice(
            holding,
            &facts.assignments,
            &facts.nodes,
            &brands,
            include_inherited,
        ))
    }

    /// TS `application().all(false)`: every supplied Holding's choice,
    /// nulls dropped, sorted by label then slug.
    pub async fn all(
        &self,
        holdings: &[HoldingIdentity],
        user_id: &str,
        now: i64,
    ) -> Result<Vec<Value>, BusinessError> {
        let mut out: Vec<Value> = Vec::new();
        for holding in holdings {
            if let Some(choice) = self
                .business_choice(holding, user_id, None, now, false)
                .await?
            {
                out.push(choice);
            }
        }
        out.sort_by(|a, b| {
            let label = |v: &Value| {
                v.get("label")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_lowercase()
            };
            let slug = |v: &Value| {
                v.get("holdingSlug")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            label(a).cmp(&label(b)).then_with(|| slug(a).cmp(&slug(b)))
        });
        Ok(out)
    }

    /// TS `application().forAssignment(holdingId, assignmentId)`:
    /// unknown Holding yields no choices.
    pub async fn for_assignment(
        &self,
        holdings: &[HoldingIdentity],
        holding_id: &str,
        user_id: &str,
        assignment_id: &str,
        now: i64,
    ) -> Result<Vec<Value>, BusinessError> {
        let Some(holding) = holdings.iter().find(|h| h.id == holding_id) else {
            return Ok(Vec::new());
        };
        Ok(self
            .business_choice(holding, user_id, Some(assignment_id), now, false)
            .await?
            .into_iter()
            .collect())
    }

    fn pool(&self, holding_slug: &str) -> Result<DatabasePool, BusinessError> {
        self.pools
            .get(holding_slug)
            .cloned()
            .ok_or_else(unavailable)
    }

    /// TS `frontActiveCompanies(write, ids)` over the
    /// `front_active_companies` owner statement on the Holding pool:
    /// empty ids stay empty, and more than the owner bound (64) fails
    /// closed instead of chunking silently.
    pub async fn front_active_companies(
        &self,
        holding_slug: &str,
        ids: &[String],
    ) -> Result<Vec<FrontActiveCompanyRow>, BusinessError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let pool = self.pool(holding_slug)?;
        let values: Vec<Value> = ids.iter().map(|id| json!(id)).collect();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let values = values.clone();
                Box::pin(async move {
                    let rows = planned_rows(&mut *connection, FRONT_ACTIVE_COMPANIES, &values).await?;
                    let mut out = Vec::with_capacity(rows.len());
                    for row in &rows {
                        out.push(FrontActiveCompanyRow {
                            id: row_text(row, "id")?,
                            slug: row_text(row, "slug")?,
                        });
                    }
                    Ok(out)
                })
            })
            .await
            .map_err(transaction)
    }

    /// TS `frontCompanyFacts.companyBrand` over the
    /// `front_company_brand_by_slug` owner statement on the Holding
    /// pool; the first row wins, no row is `None`.
    pub async fn front_company_brand(
        &self,
        holding_slug: &str,
        company_slug: &str,
    ) -> Result<Option<FrontCompanyBrandRow>, BusinessError> {
        let pool = self.pool(holding_slug)?;
        let slug = company_slug.to_owned();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let slug = slug.clone();
                Box::pin(async move {
                    let rows =
                        planned_rows(&mut *connection, FRONT_COMPANY_BRAND_BY_SLUG, &[json!(slug)])
                            .await?;
                    match rows.first() {
                        Some(row) => Ok(Some(FrontCompanyBrandRow {
                            id: row_text(row, "id")?,
                            slug: row_text(row, "slug")?,
                        })),
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(transaction)
    }

    /// TS `iamRoles(write, companyId, ids)` permissions over the
    /// Holding pool, for the Front `{app}.read` role filter.
    pub async fn front_role_permissions(
        &self,
        holding_slug: &str,
        company_id: &str,
        roles: &[String],
    ) -> Result<BTreeMap<String, Vec<String>>, BusinessError> {
        if roles.is_empty() {
            return Ok(BTreeMap::new());
        }
        let pool = self.pool(holding_slug)?;
        let company_id = company_id.to_owned();
        let roles = roles.to_vec();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let roles = roles.clone();
                Box::pin(async move {
                    role_permissions(&mut *connection, &company_id, &roles).await.map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(transaction)
    }

    /// TS `frontScopeFromLocation` branch leg (front-app.ts:139) over the
    /// `front_company_branch_slug` owner statement; first row wins.
    pub async fn front_branch_slug(
        &self,
        holding_slug: &str,
        company_id: &str,
        slug: &str,
    ) -> Result<Option<String>, BusinessError> {
        let pool = self.pool(holding_slug)?;
        let company_id = company_id.to_owned();
        let slug = slug.to_owned();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let slug = slug.clone();
                Box::pin(async move {
                    let rows = planned_rows(
                        &mut *connection,
                        FRONT_COMPANY_BRANCH_SLUG,
                        &[json!(company_id), json!(slug)],
                    )
                    .await?;
                    match rows.first() {
                        Some(row) => Ok(Some(row_text(row, "slug")?)),
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(transaction)
    }

    /// TS `frontScopeFromLocation` department leg (front-app.ts:144) over
    /// the `front_company_department_slug` owner statement (branch_id IS
    /// NULL — direct departments only, TS-identical).
    pub async fn front_department_slug(
        &self,
        holding_slug: &str,
        company_id: &str,
        slug: &str,
    ) -> Result<Option<String>, BusinessError> {
        let pool = self.pool(holding_slug)?;
        let company_id = company_id.to_owned();
        let slug = slug.to_owned();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let slug = slug.clone();
                Box::pin(async move {
                    let rows = planned_rows(
                        &mut *connection,
                        FRONT_COMPANY_DEPARTMENT_SLUG,
                        &[json!(company_id), json!(slug)],
                    )
                    .await?;
                    match rows.first() {
                        Some(row) => Ok(Some(row_text(row, "slug")?)),
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(transaction)
    }

    /// TS `frontScopeFromLocation` branch+department leg (front-app.ts:149;
    /// department slug bound first, branch second) over the
    /// `front_company_branch_department_slug` owner statement.
    /// Returns `(department_slug, branch_slug)`.
    pub async fn front_branch_department_slug(
        &self,
        holding_slug: &str,
        company_id: &str,
        department_slug: &str,
        branch_slug: &str,
    ) -> Result<Option<(String, String)>, BusinessError> {
        let pool = self.pool(holding_slug)?;
        let company_id = company_id.to_owned();
        let department_slug = department_slug.to_owned();
        let branch_slug = branch_slug.to_owned();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let department_slug = department_slug.clone();
                let branch_slug = branch_slug.clone();
                Box::pin(async move {
                    let rows = planned_rows(
                        &mut *connection,
                        FRONT_COMPANY_BRANCH_DEPARTMENT_SLUG,
                        &[json!(company_id), json!(department_slug), json!(branch_slug)],
                    )
                    .await?;
                    match rows.first() {
                        Some(row) => Ok(Some((
                            row_text(row, "slug")?,
                            row_text(row, "branch_slug")?,
                        ))),
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(transaction)
    }
}
