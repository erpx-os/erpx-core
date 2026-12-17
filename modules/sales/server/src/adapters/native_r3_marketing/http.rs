//! Owner-local Axum ingress for the native Marketing workspace/detail read.
//!
//! Transport facts only: exact Host/Holding targets and the bounded `id`
//! query dispatch of the retained route. The owner backend owns session
//! authority, purchase admission and every statement; the exact
//! `{data:...}` envelope is returned here.
use crate::adapters::native_r3_marketing::application::MarketingFuture;
use crate::adapters::native_r3_marketing::domain::{
    MARKETING_PATH, MarketingQuery, parse_query, request_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, get, header, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};

pub const MARKETING_CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
pub const MARKETING_CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
pub const MARKETING_CONTEXT_PERMISSIONS: HeaderName =
    HeaderName::from_static("x-erpx-context-permissions");
pub const MARKETING_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
pub const MARKETING_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

pub struct MarketingTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    /// A composition-owned backend must authorize the session, selection
    /// and purchase and execute this read in its retained transaction.
    /// There is no direct pool/header fallback.
    pub backend: Arc<dyn MarketingBackend>,
}

pub trait MarketingBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        query: &'a MarketingQuery,
    ) -> MarketingFuture<'a, serde_json::Value>;
}

type Targets = BTreeMap<(String, String), MarketingTarget>;

struct AppState {
    targets: Targets,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':'))
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn bounded_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

/// Register one exact `host` + `holding_slug` target per registered Holding.
pub fn router(targets: Vec<MarketingTarget>) -> Result<Router, BusinessError> {
    let mut registered = BTreeMap::new();
    for target in targets {
        if !valid_host(&target.host)
            || target.origin.strip_prefix("https://") != Some(target.host.as_str())
            || !valid_slug(&target.holding_slug)
            || registered
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if registered.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(MARKETING_PATH, get(read))
        .with_state(Arc::new(AppState {
            targets: registered,
        })))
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
    if error.code == "DATABASE_NUMBER_OUT_OF_RANGE" {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":{"code":"INTERNAL_ERROR","message":"The request could not be completed."}})),
        )
            .into_response();
    }
    (
        status(error.kind),
        Json(json!({"error":{"code":error.code,"message":error.message}})),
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

async fn read(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let headers = parts.headers.clone();
    let result = async move {
        let query = parse_query(parts.uri.query())?;
        to_bytes(body, 0).await.map_err(|_| request_invalid())?;

        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = state
            .targets
            .get(&(host.to_owned(), slug))
            .ok_or_else(missing)?;
        if unique_header(&headers, header::ORIGIN)?.is_some_and(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MARKETING_ORIGIN",
                "Marketing is available from its Holding origin.",
            ));
        }
        for name in [MARKETING_BRANCH, MARKETING_DEPARTMENT] {
            if unique_header(&headers, name)?.is_some_and(|value| !bounded_id(value)) {
                return Err(request_invalid());
            }
        }
        let data = target
            .backend
            .read(host, &target.holding_slug, &headers, &query)
            .await?;
        Ok(json!({ "data": data }))
    }
    .await;
    result.map_or_else(error_response, bounded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn dispatch_reaches_the_matching_backend_branch() {
        struct Probe(std::sync::Arc<std::sync::Mutex<Vec<String>>>);
        impl MarketingBackend for Probe {
            fn read<'a>(
                &'a self,
                _: &'a str,
                _: &'a str,
                _: &'a HeaderMap,
                query: &'a MarketingQuery,
            ) -> MarketingFuture<'a, serde_json::Value> {
                let label = match query {
                    MarketingQuery::Workspace => "workspace".to_owned(),
                    MarketingQuery::Detail(id) => format!("detail:{id}"),
                };
                self.0.lock().unwrap().push(label);
                Box::pin(async { Ok(json!({"assets": []})) })
            }
        }
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let target = MarketingTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Probe(seen.clone())),
        };
        let state = Arc::new(AppState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
        });
        for uri in [
            "/api/v1/holdings/acme/marketing",
            "/api/v1/holdings/acme/marketing?id=candidate-1",
        ] {
            let request = Request::builder()
                .uri(uri)
                .header("host", "acme.jesadakorn.com")
                .body(erpx_platform_runtime_server::public::http_support::Body::empty())
                .unwrap();
            let response = read(State(state.clone()), Path("acme".into()), request).await;
            assert_eq!(response.status(), StatusCode::OK);
        }
        assert_eq!(
            seen.lock().unwrap().clone(),
            vec!["workspace".to_owned(), "detail:candidate-1".to_owned()]
        );
        // Unknown query keys fail closed before the backend runs.
        let bad = Request::builder()
            .uri("/api/v1/holdings/acme/marketing?view=x")
            .header("host", "acme.jesadakorn.com")
            .body(erpx_platform_runtime_server::public::http_support::Body::empty())
            .unwrap();
        let response = read(State(state), Path("acme".into()), bad).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn path_is_the_shared_handler_route() {
        assert_eq!(MARKETING_PATH, "/api/v1/holdings/{holding_slug}/marketing");
    }

    #[test]
    fn invalid_targets_fail_closed() {
        struct Backend;
        impl MarketingBackend for Backend {
            fn read<'a>(
                &'a self,
                _: &'a str,
                _: &'a str,
                _: &'a HeaderMap,
                _: &'a MarketingQuery,
            ) -> MarketingFuture<'a, serde_json::Value> {
                Box::pin(async {
                    Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "MARKETING_AUTHORITY_REQUIRED",
                        "Current authority is required.",
                    ))
                })
            }
        }
        let target = || MarketingTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Backend),
        };
        assert!(router(vec![target()]).is_ok());
        assert_eq!(
            router(vec![target(), target()]).unwrap_err().code,
            "MARKETING_CONFIG_INVALID"
        );
    }
}
