//! Owner-local axum ingress for `GET .../people/lifecycle`
//! (`peopleLifecycleData`). Host/Holding targets, gateway context
//! headers, the `{data}` envelope and `Cache-Control: private,
//! no-store` mirror the retained catch-all GET branch. The
//! Organization/Identity facts, GPO rules and purchase fences are
//! composition ports (fail-closed until bound). No TypeScript SQL
//! fallback.

use super::application::{
    FailClosedGpoRules, FailClosedIamFacts, FailClosedLifecyclePurchase, FailClosedOrgFacts,
    GpoRulesPort, IamFactsPort, LifecyclePurchasePort, LifecycleReadStore, OrgFactsPort,
    lifecycle_data,
};
use super::domain::{
    LifecycleActor, configuration_invalid, invalid, require_readable, valid_id, valid_slug,
};
use super::postgres::PgLifecycleRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LifecycleReadTarget {
    pub host: String,
    pub holding_slug: String,
}

#[derive(Clone)]
struct Pair {
    store: Arc<dyn LifecycleReadStore>,
    org: Arc<dyn OrgFactsPort>,
    iam: Arc<dyn IamFactsPort>,
    gpo: Arc<dyn GpoRulesPort>,
    purchase: Arc<dyn LifecyclePurchasePort>,
}

struct ReadsState {
    targets: BTreeMap<(String, String), Pair>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid()),
    }
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned)
        .ok_or_else(invalid)
}

fn actor(headers: &HeaderMap) -> Result<LifecycleActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(LifecycleActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        holding_id: optional_id(headers, CONTEXT_HOLDING)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (LifecycleReadTarget, Pair)>,
) -> Result<BTreeMap<(String, String), Pair>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pair) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), pair)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn finish(configured: BTreeMap<(String, String), Pair>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle",
            get(lifecycle_handler),
        )
        .with_state(Arc::new(ReadsState {
            targets: configured,
        }))
}

/// Native router with one Pg owner reader per registered Holding
/// pool; Organization/Identity/GPO/purchase ports fail closed
/// until composition binds them.
pub fn router(targets: Vec<(LifecycleReadTarget, DatabasePool)>) -> Result<Router, BusinessError> {
    router_with_ports_external(
        targets,
        Arc::new(FailClosedOrgFacts),
        Arc::new(FailClosedIamFacts),
        Arc::new(FailClosedGpoRules),
        Arc::new(FailClosedLifecyclePurchase),
    )
}

/// Composition form: one owner pool per registered Holding target
/// plus the bound Organization facts, Identity facts, GPO rules
/// and purchase ports.
pub fn router_with_ports_external(
    targets: Vec<(LifecycleReadTarget, DatabasePool)>,
    org: Arc<dyn OrgFactsPort>,
    iam: Arc<dyn IamFactsPort>,
    gpo: Arc<dyn GpoRulesPort>,
    purchase: Arc<dyn LifecyclePurchasePort>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets.into_iter().map(
        |(target, pool)| {
            (
                target,
                Pair {
                    store: Arc::new(PgLifecycleRead::new(pool)),
                    org: org.clone(),
                    iam: iam.clone(),
                    gpo: gpo.clone(),
                    purchase: purchase.clone(),
                },
            )
        },
    ))?))
}

fn pair<'a>(
    state: &'a ReadsState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a Pair, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

async fn lifecycle_handler(
    State(state): State<Arc<ReadsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?.clone();
        let actor = actor(&headers)?;
        // Retained gate order: `readable()` runs before any read;
        // the purchased-read wrapper re-checks inside the assembly.
        require_readable(&actor)?;
        lifecycle_data(
            pair.store.as_ref(),
            pair.org.as_ref(),
            pair.iam.as_ref(),
            pair.gpo.as_ref(),
            pair.purchase.as_ref(),
            &actor,
            now_ms(),
        )
        .await
    }
    .await;
    match result {
        Ok(data) => {
            let mut response = Json(serde_json::json!({"data": data})).into_response();
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            response
        }
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{PoolLimits, connect_pool_lazy};
    use std::str::FromStr;

    fn test_pool() -> DatabasePool {
        let options = sqlx::postgres::PgConnectOptions::from_str(
            "postgres://erpx_test_admin@127.0.0.1:1/unused",
        )
        .unwrap();
        let config =
            erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_options(options)
                .unwrap();
        connect_pool_lazy(&config, PoolLimits::default()).unwrap()
    }

    fn target() -> LifecycleReadTarget {
        LifecycleReadTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
            text,
        )
    }

    fn get(host: &str, permissions: Option<&str>) -> String {
        let mut raw = format!(
            "GET /api/v1/holdings/acme/people/lifecycle HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\n"
        );
        if let Some(value) = permissions {
            raw.push_str(&format!("x-erpx-context-permissions: {value}\r\n"));
        }
        raw.push_str("\r\n");
        raw
    }

    #[tokio::test]
    async fn gates_fail_closed_without_bound_ports() {
        let router = router(vec![(target(), test_pool())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });

        // No readable permission: retained PERMISSION_REQUIRED, before ports.
        let (status, body, _) = http(addr, get("acme.test", None)).await;
        assert_eq!(status, 403);
        assert_eq!(
            body["error"]["code"],
            serde_json::json!("PERMISSION_REQUIRED")
        );

        // Readable but purchase port unbound: fail-closed 503, never data.
        let (status, body, _) = http(addr, get("acme.test", Some("people.manage"))).await;
        assert_eq!(status, 503);
        assert_eq!(
            body["error"]["code"],
            serde_json::json!("PEOPLE_PAYROLL_LIFECYCLE_READ_UNAVAILABLE")
        );

        // Unknown Holding target: plain 404.
        let (status, body, _) = http(addr, get("other.test", Some("people.manage"))).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], serde_json::json!("NOT_FOUND"));

        server.abort();
    }

    #[tokio::test]
    async fn targets_must_be_exact_and_distinct() {
        assert!(router(vec![(target(), test_pool())]).is_ok());
        assert!(router(vec![]).is_err());
        assert!(router(vec![(target(), test_pool()), (target(), test_pool())]).is_err());
    }
}
