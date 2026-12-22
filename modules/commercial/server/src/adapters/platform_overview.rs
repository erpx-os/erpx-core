//! Owner-local router for the two provider (platform) Commercial reads:
//! `GET /api/v1/platform/commercial` (companies) and
//! `GET /api/v1/platform/commercial/packages?holdingId&companyId` (overview).
//!
//! The retained TypeScript `providerCommercialApi` forwards only these reads
//! to the native base plus the four package-grant POSTs already owned by
//! `package_grants_http`. Platform authority, Account proof and catalogue
//! rendering stay composition responsibilities: this router only binds one
//! exact Host + Holding target, repeats the Holding identity in the
//! `x-erpx-context-holding` header (lane 37 pattern) and delegates the
//! overview to the injected reader. The Postgres companies reader carries
//! the same bounded statement as the Organization owner read.

use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Request, Response, Router, State,
    StatusCode, header, routing::get,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use serde::Serialize;
use sqlx::Row;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::adapters::native_lane_37::domain::{valid_id, valid_slug};
use crate::adapters::package_catalogue::current_package_catalogue;
use crate::adapters::postgres_purchases::PgCompanyPurchaseReader;
use crate::application::purchases::company_package_overview;

const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");

/// Bounded companies statement, byte-identical in shape to the Organization
/// owner read (`organization_nodes`, active companies only, label limit).
pub const SQL_COMPANIES_PG: &str = "SELECT CASE WHEN char_length(id)<=128 THEN id END id,CASE WHEN char_length(slug)<=128 THEN slug END slug,CASE WHEN char_length(display_name)<=8192 THEN display_name END name FROM organization_nodes WHERE kind='company' AND status='active' ORDER BY display_name,id LIMIT 1001";

pub const SQL_COMPANY_PG: &str =
    "SELECT 1 FROM organization_nodes WHERE id=$1 AND kind='company' LIMIT 1";

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformCompany {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub holding_id: String,
    pub holding: String,
}

pub type PlatformOverviewFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition injects the overview backend (current authority scope,
/// catalogue and owner unit). The owner Postgres reader below implements
pub trait PlatformOverviewRead: Send + Sync {
    fn companies<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> PlatformOverviewFuture<'a, Vec<PlatformCompany>>;
    fn overview<'a>(
        &'a self,
        holding_id: &'a str,
        company_id: &'a str,
    ) -> PlatformOverviewFuture<'a, serde_json::Value>;
}

fn unavailable(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        code,
        "The native Commercial platform read is unavailable.",
    )
}

fn overview_scope(
    holding_id: &str,
    company_id: &str,
) -> Result<(HoldingId, CompanyId), BusinessError> {
    if !valid_id(holding_id) || !valid_id(company_id) {
        return Err(invalid(
            "COMPANY_REQUIRED",
            "Select one Company and Holding.",
        ));
    }
    Ok((HoldingId::new(holding_id)?, CompanyId::new(company_id)?))
}

fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// Owner Postgres companies reader: one Holding pool, serializable unit via
/// the shared unit of work, bounded labels exactly as the Organization read.
pub struct PgPlatformCompaniesRead {
    pool: DatabasePool,
    holding_name: String,
}

impl PgPlatformCompaniesRead {
    pub fn new(pool: DatabasePool, holding_name: String) -> Self {
        Self { pool, holding_name }
    }
}

impl PlatformOverviewRead for PgPlatformCompaniesRead {
    fn companies<'a>(
        &'a self,
        holding_id: &'a str,
    ) -> PlatformOverviewFuture<'a, Vec<PlatformCompany>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let holding_id = holding_id.to_owned();
        let holding_name = self.holding_name.clone();
        Box::pin(async move {
            let limit = || unavailable("COMMERCIAL_COMPANY_LABEL_LIMIT");
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let holding_id = holding_id.clone();
                let holding_name = holding_name.clone();
                Box::pin(async move {
                    let rows = sqlx::query(SQL_COMPANIES_PG)
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable("PLATFORM_OVERVIEW_READ_UNAVAILABLE"))?;
                    if rows.len() > 1000 {
                        return Err(PgTransactionError::Business(unavailable(
                            "COMMERCIAL_COMPANY_LABEL_LIMIT",
                        )));
                    }
                    Ok(rows
                        .into_iter()
                        .map(|row| {
                            Ok(PlatformCompany {
                                id: row
                                    .try_get::<Option<String>, _>("id")
                                    .map_err(|_| limit())?
                                    .ok_or_else(limit)?,
                                slug: row
                                    .try_get::<Option<String>, _>("slug")
                                    .map_err(|_| limit())?
                                    .ok_or_else(limit)?,
                                name: row
                                    .try_get::<Option<String>, _>("name")
                                    .map_err(|_| limit())?
                                    .ok_or_else(limit)?,
                                holding_id: holding_id.clone(),
                                holding: holding_name.clone(),
                            })
                        })
                        .collect::<Result<Vec<_>, BusinessError>>()?)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => {
                    unavailable("PLATFORM_OVERVIEW_READ_UNAVAILABLE")
                }
            })
        })
    }

    fn overview<'a>(
        &'a self,
        holding_id: &'a str,
        company_id: &'a str,
    ) -> PlatformOverviewFuture<'a, serde_json::Value> {
        let (holding, company) = match overview_scope(holding_id, company_id) {
            Ok(scope) => scope,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let catalogue = match current_package_catalogue() {
            Ok(catalogue) => Arc::new(catalogue),
            Err(_) => {
                return Box::pin(
                    async move { Err(unavailable("PLATFORM_OVERVIEW_READ_UNAVAILABLE")) },
                );
            }
        };
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let holding = holding.clone();
                let company = company.clone();
                let catalogue = catalogue.clone();
                Box::pin(async move {
                    let exists: Option<i64> = sqlx::query_scalar(SQL_COMPANY_PG)
                        .bind(company.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable("PLATFORM_OVERVIEW_READ_UNAVAILABLE"))?;
                    if exists.is_none() {
                        return Err(PgTransactionError::Business(missing()));
                    }
                    let mut reader = PgCompanyPurchaseReader::new(
                        holding,
                        company.clone(),
                        &mut *connection,
                        &catalogue,
                    );
                    let overview = company_package_overview(
                        &mut reader,
                        &catalogue,
                        &company,
                        TimestampMillis::new(system_now_ms()),
                    )
                    .await
                    .map_err(|error| match error {
                        PgTransactionError::Business(error) => PgTransactionError::Business(error),
                        PgTransactionError::Persistence(_) => PgTransactionError::Business(
                            unavailable("PLATFORM_OVERVIEW_READ_UNAVAILABLE"),
                        ),
                    })?;
                    serde_json::to_value(overview).map_err(|_| {
                        PgTransactionError::Business(unavailable(
                            "PLATFORM_OVERVIEW_READ_UNAVAILABLE",
                        ))
                    })
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => {
                    unavailable("PLATFORM_OVERVIEW_READ_UNAVAILABLE")
                }
            })
        })
    }
}

/// One exact registered provider target. `can_apply` is registered by
/// composition from the current Platform Commercial authority; this router
/// never derives it.
pub struct PlatformOverviewTarget {
    pub host: String,
    pub holding_id: String,
    pub can_apply: bool,
    pub reader: Arc<dyn PlatformOverviewRead>,
}

struct PlatformOverviewState {
    /// (host, holding_id) -> target, in holding-id order for the aggregate.
    targets: BTreeMap<(String, String), PlatformOverviewTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLATFORM_OVERVIEW_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid(
            "PLATFORM_OVERVIEW_REQUEST_INVALID",
            "Use one unambiguous Commercial platform read.",
        ));
    }
    first
        .map(|value| {
            value.to_str().map_err(|_| {
                invalid(
                    "PLATFORM_OVERVIEW_REQUEST_INVALID",
                    "Use one unambiguous Commercial platform read.",
                )
            })
        })
        .transpose()
}

fn configured_state(
    targets: Vec<PlatformOverviewTarget>,
) -> Result<Arc<PlatformOverviewState>, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_id(&target.holding_id)
            || !valid_slug(&target.holding_id)
            || configured
                .insert((target.host.clone(), target.holding_id.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Arc::new(PlatformOverviewState {
        targets: configured,
    }))
}

fn router_from_state(state: Arc<PlatformOverviewState>) -> Router {
    Router::new()
        .route("/api/v1/platform/commercial", get(companies))
        .route("/api/v1/platform/commercial/packages", get(overview))
        .with_state(state)
}

/// Build the platform overview router from injected per-Holding readers.
pub fn router_with_readers(targets: Vec<PlatformOverviewTarget>) -> Result<Router, BusinessError> {
    Ok(router_from_state(configured_state(targets)?))
}

/// Parse exactly one `holdingId` and one `companyId`, no other keys, mirroring
/// the retained TypeScript ingress (`COMPANY_REQUIRED`, 422).
fn packages_query(query: Option<&str>) -> Result<(String, String), BusinessError> {
    let required = || invalid("COMPANY_REQUIRED", "Select one Company and Holding.");
    let Some(query) = query.filter(|value| !value.is_empty()) else {
        return Err(required());
    };
    if query.chars().count() > 512 {
        return Err(required());
    }
    let (mut holding, mut company) = (None, None);
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').ok_or_else(required)?;
        if value.is_empty() || value.contains('%') {
            return Err(required());
        }
        match name {
            "holdingId" if holding.is_none() => holding = Some(value.to_owned()),
            "companyId" if company.is_none() => company = Some(value.to_owned()),
            _ => return Err(required()),
        }
    }
    let (holding, company) = (holding.ok_or_else(required)?, company.ok_or_else(required)?);
    if !valid_id(&holding) || !valid_id(&company) {
        return Err(required());
    }
    Ok((holding, company))
}

async fn companies(State(state): State<Arc<PlatformOverviewState>>, request: Request) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let targets: Vec<&PlatformOverviewTarget> = state
            .targets
            .values()
            .filter(|target| target.host == host)
            .collect();
        if targets.is_empty() {
            return Err(missing());
        }
        let mut all = Vec::new();
        let mut can_apply = false;
        for target in targets {
            let rows = target.reader.companies(&target.holding_id).await?;
            can_apply |= target.can_apply;
            all.extend(rows);
        }
        Ok::<_, BusinessError>(serde_json::json!({
            "data": {"companies": all, "canApply": can_apply}
        }))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn overview(State(state): State<Arc<PlatformOverviewState>>, request: Request) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let (holding_id, company_id) = packages_query(request.uri().query())?;
        let target = state
            .targets
            .get(&(host.to_owned(), holding_id.clone()))
            .ok_or_else(missing)?;
        let context = unique_header(request.headers(), CONTEXT_HOLDING)?
            .filter(|value| valid_id(value))
            .ok_or_else(|| {
                invalid(
                    "PLATFORM_OVERVIEW_REQUEST_INVALID",
                    "Use one unambiguous Commercial platform read.",
                )
            })?;
        if context != holding_id {
            return Err(invalid(
                "PLATFORM_OVERVIEW_REQUEST_INVALID",
                "Use one unambiguous Commercial platform read.",
            ));
        }
        let data = target.reader.overview(&holding_id, &company_id).await?;
        Ok::<_, BusinessError>(serde_json::json!({"data": data}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubRead {
        companies: Vec<PlatformCompany>,
        overview: Option<serde_json::Value>,
    }

    impl PlatformOverviewRead for StubRead {
        fn companies<'a>(
            &'a self,
            _holding_id: &'a str,
        ) -> PlatformOverviewFuture<'a, Vec<PlatformCompany>> {
            Box::pin(async move { Ok(self.companies.clone()) })
        }
        fn overview<'a>(
            &'a self,
            _holding_id: &'a str,
            _company_id: &'a str,
        ) -> PlatformOverviewFuture<'a, serde_json::Value> {
            let overview = self.overview.clone();
            Box::pin(async move {
                overview.ok_or_else(|| unavailable("PLATFORM_OVERVIEW_BACKEND_REQUIRED"))
            })
        }
    }

    fn target(holding: &str, can_apply: bool) -> PlatformOverviewTarget {
        PlatformOverviewTarget {
            host: "admin.jesadakorn.com".to_owned(),
            holding_id: holding.to_owned(),
            can_apply,
            reader: Arc::new(StubRead {
                companies: vec![PlatformCompany {
                    id: "company-1".to_owned(),
                    slug: "acme-co".to_owned(),
                    name: "Acme Co".to_owned(),
                    holding_id: holding.to_owned(),
                    holding: "Acme".to_owned(),
                }],
                overview: Some(serde_json::json!({"companyId": "company-1"})),
            }),
        }
    }

    #[test]
    fn companies_sql_counts_bounds_in_unicode_scalars() {
        for column in ["id", "slug"] {
            assert!(
                SQL_COMPANIES_PG.contains(&format!("char_length({column})<=128")),
                "{column}"
            );
        }
        assert!(SQL_COMPANIES_PG.contains("char_length(display_name)<=8192"));
        assert!(!SQL_COMPANIES_PG.contains("octet_length"));
    }

    #[test]
    fn configuration_requires_exact_distinct_targets() {
        assert!(router_with_readers(vec![target("h-1", false)]).is_ok());
        assert_eq!(
            router_with_readers(vec![]).unwrap_err().code,
            "PLATFORM_OVERVIEW_CONFIG_INVALID"
        );
        assert_eq!(
            router_with_readers(vec![target("h-1", false), target("h-1", true)])
                .unwrap_err()
                .code,
            "PLATFORM_OVERVIEW_CONFIG_INVALID"
        );
        assert_eq!(
            router_with_readers(vec![target("Bad Holding", false)])
                .unwrap_err()
                .code,
            "PLATFORM_OVERVIEW_CONFIG_INVALID"
        );
    }

    #[test]
    fn packages_query_requires_exactly_holding_and_company() {
        let (holding, company) =
            packages_query(Some("holdingId=h-1&companyId=c-1")).expect("query");
        assert_eq!((holding.as_str(), company.as_str()), ("h-1", "c-1"));
        for bad in [
            None,
            Some(""),
            Some("companyId=c-1"),
            Some("holdingId=h-1"),
            Some("holdingId=h-1&companyId=c-1&extra=1"),
            Some("holdingId=h-1&holdingId=h-2&companyId=c-1"),
            Some("holdingId=&companyId=c-1"),
            Some("holdingId=h%2D1&companyId=c-1"),
        ] {
            assert_eq!(
                packages_query(bad).unwrap_err().code,
                "COMPANY_REQUIRED",
                "{bad:?}"
            );
        }
    }

    #[test]
    fn companies_statement_stays_bounded_and_read_only() {
        assert!(SQL_COMPANIES_PG.starts_with("SELECT "));
        assert!(SQL_COMPANIES_PG.contains("kind='company'"));
        assert!(SQL_COMPANIES_PG.contains("LIMIT 1001"));
        assert!(!SQL_COMPANIES_PG.contains("INSERT"));
        assert!(!SQL_COMPANIES_PG.contains('$'));
    }

    fn lazy_pool() -> DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        use std::time::Duration;
        let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
        connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap()
    }

    #[test]
    fn overview_scope_requires_valid_tenant_ids() {
        let (holding, company) = overview_scope("h-1", "c-1").expect("scope");
        assert_eq!(holding.as_str(), "h-1");
        assert_eq!(company.as_str(), "c-1");
        for (holding, company) in [
            ("", "c-1"),
            ("h-1", ""),
            ("bad holding", "c-1"),
            ("h-1", "bad/company"),
            ("h-1", "é"),
            ("h-1", "a\tb"),
        ] {
            let error = overview_scope(holding, company).unwrap_err();
            assert_eq!(error.code, "COMPANY_REQUIRED", "{holding} {company}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{holding} {company}");
        }
        let long = "a".repeat(201);
        assert_eq!(
            overview_scope(&long, "c-1").unwrap_err().code,
            "COMPANY_REQUIRED"
        );
        assert_eq!(
            overview_scope("h-1", &long).unwrap_err().code,
            "COMPANY_REQUIRED"
        );
    }

    #[test]
    fn company_statement_stays_bounded_and_tenant_scoped() {
        assert!(SQL_COMPANY_PG.starts_with("SELECT "));
        assert!(SQL_COMPANY_PG.contains("kind='company'"));
        assert_eq!(SQL_COMPANY_PG.matches("$1").count(), 1);
        assert!(!SQL_COMPANY_PG.contains("$2"));
        assert!(!SQL_COMPANY_PG.contains("INSERT"));
        assert!(!SQL_COMPANY_PG.contains("FOR UPDATE"));
        assert!(!SQL_COMPANY_PG.contains("FOR SHARE"));
    }

    #[tokio::test]
    async fn pg_overview_rejects_invalid_tenant_ids_without_a_database_hit() {
        let reader = PgPlatformCompaniesRead::new(lazy_pool(), "Acme".to_owned());
        for (holding, company) in [
            ("", "c-1"),
            ("h-1", ""),
            ("bad holding", "c-1"),
            ("h-1", "bad/company"),
        ] {
            let error = futures_block(reader.overview(holding, company));
            assert_eq!(error.code, "COMPANY_REQUIRED", "{holding} {company}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{holding} {company}");
        }
    }

    #[test]
    fn missing_overview_backend_fails_closed() {
        let reader = StubRead {
            companies: vec![],
            overview: None,
        };
        let error = futures_block(reader.overview("h-1", "c-1"));
        assert_eq!(error.code, "PLATFORM_OVERVIEW_BACKEND_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    fn futures_block(future: PlatformOverviewFuture<'_, serde_json::Value>) -> BusinessError {
        // Minimal block_on for the immediately-ready fail-closed future.
        use std::task::{Context, Poll};
        let mut future = Box::pin(future);
        let waker = std::task::Waker::noop();
        let mut context = Context::from_waker(waker);
        match future.as_mut().poll(&mut context) {
            Poll::Ready(Err(error)) => error,
            _other => panic!("expected ready error, got pending/other"),
        }
    }

    #[test]
    fn error_status_mapping_is_closed() {
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            status(FailureKind::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
    }
}
