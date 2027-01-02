use crate::adapters::sales_service_products::PgSalesServiceProductRead;
use crate::adapters::sales_service_products_http::{
    SalesServiceProductsHttpBackend, SalesServiceProductsHttpFuture,
    SalesServiceProductsHttpRequest, SalesServiceProductsHttpResponse,
    SalesServiceProductsHttpTarget, sales_service_products_router,
};
use crate::application::sales_service_products::sales_service_products;
use crate::domain::sales_service_products::{
    SalesServiceProductReadActor, request_invalid, source_invalid,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId, TimestampMillis};
use serde_json::json;
use sqlx::{PgConnection, Row};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

type Error = PgTransactionError<BusinessError>;

pub const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
pub const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
pub const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
pub const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
pub const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

const AUTHORITY_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments g \
WHERE g.user_id=$1 AND g.company_id=$2 \
AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
AND iam_role_allows(g.role,g.company_id,$3) \
AND (g.scope_kind='holding' OR (g.scope_kind='branch' AND g.scope_node_id=$4) \
OR (g.scope_kind='department' AND g.scope_node_id=$5)))";

const MODULE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments g \
WHERE g.user_id=$1 AND g.company_id=$2 \
AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
AND (jsonb_array_length(g.modules_json::jsonb)=0 OR g.modules_json::jsonb @> jsonb_build_array('sales'::text)))";

const EXPIRY_SQL: &str = "SELECT count(*) FILTER (WHERE g.valid_until IS NULL) unbounded,max(g.valid_until) latest \
FROM assignments g WHERE g.user_id=$1 AND g.company_id=$2 \
AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
AND (g.scope_kind='holding' OR (g.scope_kind='branch' AND g.scope_node_id=$3) \
OR (g.scope_kind='department' AND g.scope_node_id=$4))";

const CURRENCY_SQL: &str = "SELECT currency FROM commerce_settings WHERE company_id=$1";

pub struct SalesServiceProductsPoolTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

#[derive(Clone, Debug)]
struct Context {
    company_id: String,
    user_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
}

fn now() -> TimestampMillis {
    TimestampMillis::new(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0),
    )
}

fn bounded_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn parse_context(headers: &HeaderMap) -> Result<Context, BusinessError> {
    let company_id = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| bounded_id(value))
        .ok_or_else(request_invalid)?
        .to_owned();
    let user_id = unique_header(headers, CONTEXT_USER)?
        .filter(|value| bounded_id(value))
        .ok_or_else(request_invalid)?
        .to_owned();
    unique_header(headers, CONTEXT_PERMISSIONS)?;
    let branch_id = unique_header(headers, CONTEXT_BRANCH)?
        .map(|value| {
            bounded_id(value)
                .then(|| value.to_owned())
                .ok_or_else(request_invalid)
        })
        .transpose()?;
    let department_id = unique_header(headers, CONTEXT_DEPARTMENT)?
        .map(|value| {
            bounded_id(value)
                .then(|| value.to_owned())
                .ok_or_else(request_invalid)
        })
        .transpose()?;
    Ok(Context {
        company_id,
        user_id,
        branch_id,
        department_id,
    })
}

fn business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => source_invalid(),
    }
}

async fn current_assignment(
    connection: &mut PgConnection,
    context: &Context,
    permission: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(AUTHORITY_SQL)
        .bind(&context.user_id)
        .bind(&context.company_id)
        .bind(permission)
        .bind(context.branch_id.as_deref())
        .bind(context.department_id.as_deref())
        .fetch_one(&mut *connection)
        .await?)
}

async fn module_member(connection: &mut PgConnection, context: &Context) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(MODULE_SQL)
        .bind(&context.user_id)
        .bind(&context.company_id)
        .fetch_one(&mut *connection)
        .await?)
}

async fn assignment_expiry(connection: &mut PgConnection, context: &Context) -> Result<i64, Error> {
    let row = sqlx::query(EXPIRY_SQL)
        .bind(&context.user_id)
        .bind(&context.company_id)
        .bind(context.branch_id.as_deref())
        .bind(context.department_id.as_deref())
        .fetch_one(&mut *connection)
        .await?;
    let unbounded: i64 = row.try_get("unbounded")?;
    if unbounded > 0 {
        return Ok(i64::MAX);
    }
    let latest: Option<i64> = row.try_get("latest")?;
    Ok(latest.unwrap_or(0))
}

async fn execute(
    connection: &mut PgConnection,
    context: &Context,
) -> Result<SalesServiceProductsHttpResponse, Error> {
    let can_read = current_assignment(connection, context, "commerce.read").await?;
    let can_sell = current_assignment(connection, context, "commerce.sales").await?;
    let member = module_member(connection, context).await?;
    let expires_at = assignment_expiry(connection, context).await?;
    let company_id =
        CompanyId::new(context.company_id.clone()).map_err(|_| Error::from(request_invalid()))?;
    let branch_id = context
        .branch_id
        .clone()
        .map(RecordId::new)
        .transpose()
        .map_err(|_| Error::from(request_invalid()))?;
    let department_id = context
        .department_id
        .clone()
        .map(RecordId::new)
        .transpose()
        .map_err(|_| Error::from(request_invalid()))?;
    let mut permissions = Vec::new();
    if can_read {
        permissions.push("commerce.read".to_owned());
    }
    if can_sell {
        permissions.push("commerce.sales".to_owned());
    }
    let modules = if member {
        vec!["sales".to_owned()]
    } else {
        Vec::new()
    };
    let actor = SalesServiceProductReadActor {
        user_id: context.user_id.clone(),
        company_id,
        branch_id,
        department_id,
        permissions,
        modules,
        expires_at,
    };
    let mut repository = PgSalesServiceProductRead::new(&mut *connection);
    let rows = sales_service_products(&actor, &mut repository, now()).await?;
    let currency: Option<String> = sqlx::query_scalar(CURRENCY_SQL)
        .bind(context.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await?;
    let data = serde_json::to_value(&rows).map_err(|_| Error::from(source_invalid()))?;
    Ok(SalesServiceProductsHttpResponse {
        data,
        context: json!({ "currency": currency }),
    })
}

pub struct PgSalesServiceProductsBackend {
    pool: Option<DatabasePool>,
}

impl PgSalesServiceProductsBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool: Some(pool) }
    }

    pub fn fail_closed() -> Self {
        Self { pool: None }
    }

    pub fn into_target(
        self: Arc<Self>,
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        origin: impl Into<String>,
    ) -> SalesServiceProductsHttpTarget {
        SalesServiceProductsHttpTarget {
            host: host.into(),
            holding_slug: holding_slug.into(),
            origin: origin.into(),
            backend: self,
        }
    }
}

impl SalesServiceProductsHttpBackend for PgSalesServiceProductsBackend {
    fn read<'a>(
        &'a self,
        request: SalesServiceProductsHttpRequest<'a>,
    ) -> SalesServiceProductsHttpFuture<'a, SalesServiceProductsHttpResponse> {
        Box::pin(async move {
            let context = parse_context(request.headers)?;
            let pool = self.pool.clone().ok_or_else(source_invalid)?;
            PgUnitOfWork::new(pool)
                .run_once(TransactionOptions::default(), move |connection| {
                    Box::pin(async move { execute(connection, &context).await })
                })
                .await
                .map_err(business)
        })
    }
}

pub fn router_for_holdings(
    targets: Vec<(SalesServiceProductsPoolTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    sales_service_products_router(
        targets
            .into_iter()
            .map(|(target, pool)| SalesServiceProductsHttpTarget {
                host: target.host,
                holding_slug: target.holding_slug,
                origin: target.origin,
                backend: Arc::new(PgSalesServiceProductsBackend::new(pool)),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(*name, value.parse().unwrap());
        }
        map
    }

    fn request<'a>(headers: &'a HeaderMap) -> SalesServiceProductsHttpRequest<'a> {
        SalesServiceProductsHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
        }
    }

    #[tokio::test]
    async fn context_headers_are_required_bounded_and_unique() {
        let backend = PgSalesServiceProductsBackend::fail_closed();
        let missing = headers(&[("x-erpx-context-user", "owner")]);
        assert_eq!(
            backend.read(request(&missing)).await.unwrap_err().code,
            "SALES_SERVICE_PRODUCTS_REQUEST_INVALID"
        );
        let duplicate = headers(&[
            ("x-erpx-context-company", "company"),
            ("x-erpx-context-company", "company"),
            ("x-erpx-context-user", "owner"),
        ]);
        assert_eq!(
            backend.read(request(&duplicate)).await.unwrap_err().code,
            "SALES_SERVICE_PRODUCTS_REQUEST_INVALID"
        );
        let unbounded = headers(&[
            ("x-erpx-context-company", "co/mpany"),
            ("x-erpx-context-user", "owner"),
        ]);
        assert_eq!(
            backend.read(request(&unbounded)).await.unwrap_err().code,
            "SALES_SERVICE_PRODUCTS_REQUEST_INVALID"
        );
        let valid = headers(&[
            ("x-erpx-context-company", "company"),
            ("x-erpx-context-user", "owner"),
            ("x-erpx-context-permissions", "commerce.read"),
            ("x-erpx-workspace-branch", "branch"),
        ]);
        assert_eq!(
            backend.read(request(&valid)).await.unwrap_err().code,
            "SALES_SERVICE_PRODUCTS_SOURCE_INVALID"
        );
    }

    #[test]
    fn authority_sql_is_tenant_and_scope_bound() {
        assert!(AUTHORITY_SQL.contains("g.user_id=$1"));
        assert!(AUTHORITY_SQL.contains("g.company_id=$2"));
        assert!(AUTHORITY_SQL.contains("iam_assignment_active"));
        assert!(AUTHORITY_SQL.contains("iam_principal_active"));
        assert!(AUTHORITY_SQL.contains("iam_role_allows(g.role,g.company_id,$3)"));
        assert!(AUTHORITY_SQL.contains("g.scope_kind='holding'"));
        assert!(AUTHORITY_SQL.contains("g.scope_node_id=$4"));
        assert!(AUTHORITY_SQL.contains("g.scope_node_id=$5"));
        assert!(MODULE_SQL.contains("g.company_id=$2"));
        assert!(MODULE_SQL.contains("modules_json"));
        assert!(MODULE_SQL.contains("'sales'"));
        assert!(EXPIRY_SQL.contains("g.company_id=$2"));
        assert!(EXPIRY_SQL.contains("valid_until IS NULL"));
        assert!(EXPIRY_SQL.contains("max(g.valid_until)"));
        assert!(CURRENCY_SQL.contains("FROM commerce_settings WHERE company_id=$1"));
        assert_eq!(CURRENCY_SQL.matches('$').count(), 1);
    }

    #[test]
    fn router_for_holdings_rejects_empty_targets() {
        assert!(router_for_holdings(Vec::new()).is_err());
    }
}
