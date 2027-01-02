//! Native PMS feature-catalogue HTTP ingress.
//!
//! Rust owns the exact registered Host/Holding target, the browser
//! origin and Idempotency-Key gates for the change command, the
//! bounded JSON body and the complete response payloads. The handler
//! executes no SQL and mints no session, actor, Company or permission:
//! composition resolves the Account session and work context, reads
//! the rollout rows and cross-owner facts, and invokes the owner use
//! cases (`company_feature_catalogue` /
//! `change_company_feature_rollout`) behind this backend port.
use crate::domain::feature_catalogue::{
    FeatureCatalogueView, FeatureRolloutChangeInput, FeatureRolloutChangeResult, normalize_change,
    request_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 16 * 1024;
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const IDEMPOTENCY_KEY: HeaderName = HeaderName::from_static("idempotency-key");

pub type FeatureCatalogueHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FeatureCatalogueRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// Composition-supplied Company selector; never trusted as authority.
    pub company_id: String,
}

pub struct FeatureCatalogueChangeRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub company_id: String,
    pub key: String,
    pub input: FeatureRolloutChangeInput,
}

/// Composition-owned session/context and owner-unit adapter.
pub trait FeatureCatalogueHttpBackend: Send + Sync {
    fn catalogue<'a>(
        &'a self,
        request: FeatureCatalogueRequest<'a>,
    ) -> FeatureCatalogueHttpFuture<'a, Vec<FeatureCatalogueView>>;
    fn change<'a>(
        &'a self,
        request: FeatureCatalogueChangeRequest<'a>,
    ) -> FeatureCatalogueHttpFuture<'a, FeatureRolloutChangeResult>;
}

/// Exact registered Holding target for the mounted owner router.
pub struct FeatureCatalogueHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FeatureCatalogueHttpBackend>,
}

struct FeatureCatalogueState {
    targets: BTreeMap<(String, String), FeatureCatalogueHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    request_invalid()
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin",
    )
}

fn key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required")
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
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

fn target<'a>(
    state: &'a FeatureCatalogueState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a FeatureCatalogueHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn configured_targets(
    targets: Vec<FeatureCatalogueHttpTarget>,
) -> Result<BTreeMap<(String, String), FeatureCatalogueHttpTarget>, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || target.origin.is_empty()
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "FEATURE_CATALOGUE_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "FEATURE_CATALOGUE_CONFIG_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(configured)
}

fn company(headers: &HeaderMap) -> Result<String, BusinessError> {
    let value = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    if value.chars().count() > 200 || value.chars().any(char::is_control) {
        return Err(malformed());
    }
    Ok(value.to_owned())
}

/// Mount entry point: GET catalogue and POST rollout change on the
/// retained `/feature-catalogue` path.
pub fn feature_catalogue_router(
    targets: Vec<FeatureCatalogueHttpTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/feature-catalogue",
            get(catalogue).post(change_rollout),
        )
        .with_state(Arc::new(FeatureCatalogueState {
            targets: configured_targets(targets)?,
        })))
}

async fn catalogue(
    State(state): State<Arc<FeatureCatalogueState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let company_id = company(request.headers())?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        let views = target
            .backend
            .catalogue(FeatureCatalogueRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                company_id,
            })
            .await?;
        Ok::<_, BusinessError>(serde_json::json!({"data": views}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChangeBody {
    module_id: String,
    state: String,
    expected_version: i64,
    reason: String,
}

async fn change_rollout(
    State(state): State<Arc<FeatureCatalogueState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        // Retained order: origin, then Idempotency-Key, then context.
        if unique_header(request.headers(), header::ORIGIN)? != Some(target.origin.as_str()) {
            return Err(origin_forbidden());
        }
        let key = unique_header(request.headers(), IDEMPOTENCY_KEY)?
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(key_required)?
            .to_owned();
        let company_id = company(request.headers())?;
        if !unique_header(request.headers(), header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let body: ChangeBody = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        let input = normalize_change(&FeatureRolloutChangeInput {
            module_id: body.module_id,
            state: body.state,
            expected_version: body.expected_version,
            reason: body.reason,
        })?;
        let result = target
            .backend
            .change(FeatureCatalogueChangeRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                company_id,
                key,
                input,
            })
            .await?;
        Ok::<_, BusinessError>(serde_json::json!({"data": result}))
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
    use crate::domain::feature_catalogue::{FeatureCatalogueView, feature_not_found};
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Option<(String, String, i64)>>,
    }

    impl FeatureCatalogueHttpBackend for Fake {
        fn catalogue<'a>(
            &'a self,
            _r: FeatureCatalogueRequest<'a>,
        ) -> FeatureCatalogueHttpFuture<'a, Vec<FeatureCatalogueView>> {
            Box::pin(async {
                Ok(vec![FeatureCatalogueView {
                    id: "pms".into(),
                    name: "PMS".into(),
                    state: "Pilot".into(),
                    delivery: "partial",
                    rollout: "pilot".into(),
                    version: 2,
                    setup_ready: true,
                    setup_checked: true,
                    production_accepted: false,
                    business_accepted: false,
                    inventory_accepted: false,
                    scope_version: "thai-hotel-v1-crm-analytics",
                    environment: "development",
                    permitted: true,
                    reason: Some("Pilot started".into()),
                    changed_at: Some(9),
                }])
            })
        }
        fn change<'a>(
            &'a self,
            r: FeatureCatalogueChangeRequest<'a>,
        ) -> FeatureCatalogueHttpFuture<'a, FeatureRolloutChangeResult> {
            let module = r.input.module_id.clone();
            let state = r.input.state.clone();
            let expected = r.input.expected_version;
            *self.seen.lock().unwrap() = Some((r.key.clone(), module.clone(), expected));
            Box::pin(async move {
                if module == "nope" {
                    return Err(feature_not_found());
                }
                Ok(FeatureRolloutChangeResult {
                    id: module,
                    state,
                    version: expected + 1,
                })
            })
        }
    }

    fn state() -> Arc<FeatureCatalogueState> {
        Arc::new(FeatureCatalogueState {
            targets: configured_targets(vec![FeatureCatalogueHttpTarget {
                host: "acme.jesadakorn.com".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.jesadakorn.com".into(),
                backend: Arc::new(Fake::default()),
            }])
            .unwrap(),
        })
    }

    fn shared_state(fake: Arc<Fake>) -> Arc<FeatureCatalogueState> {
        Arc::new(FeatureCatalogueState {
            targets: configured_targets(vec![FeatureCatalogueHttpTarget {
                host: "acme.jesadakorn.com".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.jesadakorn.com".into(),
                backend: fake,
            }])
            .unwrap(),
        })
    }

    async fn call_get(host: &str, company: Option<&str>) -> Response {
        let mut builder = Request::builder().header(header::HOST, host);
        if let Some(company) = company {
            builder = builder.header(CONTEXT_COMPANY, company);
        }
        catalogue(
            State(state()),
            Path("acme".to_owned()),
            builder.body(Body::empty()).unwrap(),
        )
        .await
    }

    fn post_request(host: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header(header::HOST, host)
            .header(header::CONTENT_TYPE, "application/json")
            .header(CONTEXT_COMPANY, "company");
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        if let Some(key) = key {
            builder = builder.header(IDEMPOTENCY_KEY, key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn call_post(request: Request) -> Response {
        change_rollout(State(state()), Path("acme".to_owned()), request).await
    }

    async fn call_post_with(shared: Arc<FeatureCatalogueState>, request: Request) -> Response {
        change_rollout(State(shared), Path("acme".to_owned()), request).await
    }

    const GOOD: &str =
        r#"{"moduleId":"pms","state":"pilot","expectedVersion":2,"reason":"Hotel pilot starts"}"#;

    #[test]
    fn rejects_invalid_target_configuration() {
        assert_eq!(
            feature_catalogue_router(vec![]).unwrap_err().code,
            "FEATURE_CATALOGUE_CONFIG_INVALID"
        );
        let backend: Arc<dyn FeatureCatalogueHttpBackend> = Arc::new(Fake::default());
        assert!(
            feature_catalogue_router(vec![FeatureCatalogueHttpTarget {
                host: "acme.jesadakorn.com".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.jesadakorn.com".into(),
                backend,
            }])
            .is_ok()
        );
    }

    #[tokio::test]
    async fn get_payload_and_fail_closed_scope() {
        assert_eq!(
            call_get("attacker.example.test", Some("company"))
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call_get("acme.jesadakorn.com", None).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let response = call_get("acme.jesadakorn.com", Some("company")).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["data"][0]["id"], "pms");
        assert_eq!(value["data"][0]["state"], "Pilot");
        assert_eq!(value["data"][0]["reason"], "Pilot started");
        assert_eq!(value["data"][0]["changedAt"], 9);
    }

    #[tokio::test]
    async fn post_gates_origin_then_key() {
        let bad_origin = call_post(post_request(
            "acme.jesadakorn.com",
            Some("https://evil.example.test"),
            Some("k-1"),
            GOOD,
        ))
        .await;
        assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);
        let body = to_bytes(bad_origin.into_body(), 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        assert_eq!(value["error"]["message"], "Use the application origin");

        let no_key = call_post(post_request(
            "acme.jesadakorn.com",
            Some("https://acme.jesadakorn.com"),
            None,
            GOOD,
        ))
        .await;
        assert_eq!(no_key.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = to_bytes(no_key.into_body(), 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");
    }

    #[tokio::test]
    async fn post_success_unknown_field_and_backend_error() {
        let fake = Arc::new(Fake::default());
        let ok = call_post_with(
            shared_state(fake.clone()),
            post_request(
                "acme.jesadakorn.com",
                Some("https://acme.jesadakorn.com"),
                Some("k-1"),
                GOOD,
            ),
        )
        .await;
        assert_eq!(
            fake.seen.lock().unwrap().clone(),
            Some(("k-1".to_owned(), "pms".to_owned(), 2))
        );
        assert_eq!(ok.status(), StatusCode::OK);
        let body = to_bytes(ok.into_body(), 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["data"]["id"], "pms");
        assert_eq!(value["data"]["state"], "pilot");
        assert_eq!(value["data"]["version"], 3);

        let unknown = call_post(post_request("acme.jesadakorn.com", Some("https://acme.jesadakorn.com"), Some("k-2"), r#"{"moduleId":"pms","state":"pilot","expectedVersion":2,"reason":"Hotel pilot starts","extra":1}"#)).await;
        assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let short_reason = call_post(post_request(
            "acme.jesadakorn.com",
            Some("https://acme.jesadakorn.com"),
            Some("k-3"),
            r#"{"moduleId":"pms","state":"pilot","expectedVersion":2,"reason":"ab"}"#,
        ))
        .await;
        assert_eq!(short_reason.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let missing = call_post(post_request("acme.jesadakorn.com", Some("https://acme.jesadakorn.com"), Some("k-4"), r#"{"moduleId":"nope","state":"pilot","expectedVersion":0,"reason":"Hotel pilot starts"}"#)).await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        let body = to_bytes(missing.into_body(), 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["error"]["code"], "FEATURE_NOT_FOUND");
    }
}
