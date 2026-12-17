//! Native axum command ingress for the Collaboration owner-write slice.
//!
//! Transport facts only: exact registered Holding host/origin (browser route),
//! one bounded Idempotency-Key, a typed write `kind` and caller-owned values.
//! The router never resolves a session or mints authority; the composition
//! backend resolves the current actor/Company and opens the serializable unit.
//! The returned SQL is executed by the caller in that same unit together with
//! receipt/audit/outbox effects, so no second transaction or TS SQL copy exists.
use crate::adapters::http_ingress::{
    bounded, command_key, error_response, json_body, unique_header, valid_origin,
};
use crate::adapters::notification_statement::NotificationStatement;
use crate::adapters::wf1a7::{supported, system_supported};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, header, routing::post,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

/// One owner write command. The `kind` is an owner allow-listed discriminator;
/// `values` are positional arguments and never SQL text.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnerWriteCommand {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
    /// Typed table/column selector (room/team/social_draft). Never an identifier.
    #[serde(default)]
    pub target: Option<String>,
    /// Bounded owner-policy SQL fragment (feature rollout / source access).
    #[serde(default)]
    pub predicate: Option<String>,
}

impl OwnerWriteCommand {
    fn validate(&self) -> Result<(), BusinessError> {
        if !supported(&self.kind) || self.values.is_empty() || self.values.len() > 64 {
            return Err(invalid());
        }
        if let Some(target) = &self.target
            && !matches!(target.as_str(), "room" | "team" | "social_draft") {
                return Err(invalid());
            }
        if let Some(predicate) = &self.predicate
            && (predicate.is_empty()
                || predicate.chars().count() > 4_000
                || predicate.contains(';')
                || predicate.contains("--")
                || predicate.contains("/*")
                || predicate.contains("*/"))
            {
                return Err(invalid());
            }
        Ok(())
    }
}

pub type OwnerWriteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<NotificationStatement, BusinessError>> + Send + 'a>>;

pub type OwnerWriteExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Value>, BusinessError>> + Send + 'a>>;

pub struct OwnerWriteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a OwnerWriteCommand,
    pub key: &'a str,
    /// True only for the private system route (no browser WorkContext).
    pub system: bool,
}

/// Composition-owned session, Company and serializable-unit adapter.
pub trait OwnerWriteBackend: Send + Sync {
    fn statement<'a>(&'a self, request: OwnerWriteRequest<'a>) -> OwnerWriteFuture<'a>;

    fn execute_plan<'a>(&'a self, _request: OwnerWriteRequest<'a>) -> OwnerWriteExecuteFuture<'a> {
        Box::pin(async { Ok(None) })
    }
}

#[derive(Clone)]
pub struct OwnerWriteTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn OwnerWriteBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), OwnerWriteTarget>,
    company_targets: BTreeMap<String, Arc<dyn OwnerWriteBackend>>,
    system_backend: Option<Arc<dyn OwnerWriteBackend>>,
    /// Test-profile fallback for unregistered fixture companies; the
    /// executor's pool selection still applies per company.
    default_company: Option<Arc<dyn OwnerWriteBackend>>,
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "COLLABORATION_OWNER_WRITE_INVALID",
        "Review the owner write request.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a OwnerWriteTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, header::ORIGIN)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )),
    }
    .map(|()| target)
}

fn decode(raw: Value) -> Result<OwnerWriteCommand, BusinessError> {
    let command: OwnerWriteCommand = serde_json::from_value(raw).map_err(|_| invalid())?;
    command.validate()?;
    Ok(command)
}

async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = command_key(&headers)?;
        let command = decode(json_body(request).await?)?;
        if let Some(value) = target
            .backend
            .execute_plan(OwnerWriteRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: key.as_str(),
                system: false,
            })
            .await?
        {
            return Ok(value);
        }
        let statement = target
            .backend
            .statement(OwnerWriteRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: key.as_str(),
                system: false,
            })
            .await?;
        serde_json::to_value(statement).map_err(|_| invalid())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Company-keyed system route for workers holding a Company id but no browser
/// WorkContext. Reachable only on the private native API.
async fn company_write(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let backend = state
            .company_targets
            .get(&company_id)
            .or(state.default_company.as_ref())
            .ok_or_else(missing)?;
        let key = command_key(&headers)?;
        let command = decode(json_body(request).await?)?;
        if let Some(value) = backend
            .execute_plan(OwnerWriteRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: key.as_str(),
                system: false,
            })
            .await?
        {
            return Ok(value);
        }
        let statement = backend
            .statement(OwnerWriteRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: key.as_str(),
                system: false,
            })
            .await?;
        serde_json::to_value(statement).map_err(|_| invalid())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Private system route for owner facts with no browser WorkContext. No Host
/// or Origin is checked (reachable only on the private native API), but the
/// Idempotency-Key is still mandatory and the kind is restricted to statements
/// that carry their own strict row/version guards.
async fn system_write(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Response {
    let result = async {
        let backend = state
            .system_backend
            .as_ref()
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "COLLABORATION_OWNER_WRITE_UNAVAILABLE",
                    "The system owner write is unavailable.",
                )
            })?;
        let key = command_key(request.headers())?;
        let headers = request.headers().clone();
        let command = decode(json_body(request).await?)?;
        if !system_supported(&command.kind) {
            return Err(invalid());
        }
        if let Some(value) = backend
            .execute_plan(OwnerWriteRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: key.as_str(),
                system: true,
            })
            .await?
        {
            return Ok(value);
        }
        let statement = backend
            .statement(OwnerWriteRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: key.as_str(),
                system: true,
            })
            .await?;
        serde_json::to_value(statement).map_err(|_| invalid())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Browser-facing router: exact registered Holding host/origin + one key.
pub fn owner_write_router(targets: Vec<OwnerWriteTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        let host = target.host.split(':').next().unwrap_or_default().to_owned();
        if host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&host, &target.origin)
            || configured
                .insert((host, target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "COLLABORATION_OWNER_WRITE_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/collaboration/owner-write",
            post(write),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            company_targets: BTreeMap::new(),
            system_backend: None,
            default_company: None,
        })))
}

/// System router keyed by exact Company id.
pub fn owner_write_company_router(
    pairs: Vec<(String, Arc<dyn OwnerWriteBackend>)>,
) -> Result<Router, BusinessError> {
    owner_write_company_router_with_default(pairs, None)
}

/// Company-keyed router with an optional default backend for unregistered
/// companies (Test-profile fixture companies).
pub fn owner_write_company_router_with_default(
    pairs: Vec<(String, Arc<dyn OwnerWriteBackend>)>,
    default_company: Option<Arc<dyn OwnerWriteBackend>>,
) -> Result<Router, BusinessError> {
    let mut company_targets = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty() || company_targets.insert(company, backend).is_some() {
            return Err(BusinessError::invalid(
                "COLLABORATION_OWNER_WRITE_CONFIG_INVALID",
                "Use exact distinct companies.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/collaboration/owner-write",
            post(company_write),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            company_targets,
            system_backend: None,
            default_company,
        })))
}

/// Private system router. No Host/Origin/Company check; kind allow-list is
/// restricted to self-guarded facts writes and the Idempotency-Key is required.
pub fn owner_write_system_router(backend: Arc<dyn OwnerWriteBackend>) -> Router {
    Router::new()
        .route("/api/v1/system/collaboration/owner-write", post(system_write))
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            company_targets: BTreeMap::new(),
            system_backend: Some(backend),
            default_company: None,
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{StatusCode, body::Body, body::to_bytes};
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        seen: Mutex<Vec<(String, String, bool, Option<String>, Option<String>, i64)>>,
    }

    impl OwnerWriteBackend for FakeBackend {
        fn statement<'a>(&'a self, request: OwnerWriteRequest<'a>) -> OwnerWriteFuture<'a> {
            self.seen.lock().unwrap().push((
                request.command.kind.clone(),
                request.key.to_owned(),
                request.system,
                request.command.target.clone(),
                request.command.predicate.clone(),
                request.command.now,
            ));
            Box::pin(async {
                Ok(NotificationStatement {
                    sql: "UPDATE t SET v=? WHERE id=?".to_owned(),
                    values: vec![json!(1), json!("id")],
                })
            })
        }
    }

    fn state(target: OwnerWriteTarget) -> Arc<AppState> {
        Arc::new(AppState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
            company_targets: BTreeMap::new(),
            system_backend: None,
            default_company: None,
        })
    }

    fn post(origin: Option<&str>, key: Option<&str>, body: &str) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    #[test]
    fn configuration_rejects_unregistered_or_duplicate_targets() {
        let backend: Arc<dyn OwnerWriteBackend> = Arc::new(FakeBackend::default());
        let good = OwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(owner_write_router(vec![good.clone()]).is_ok());
        let mut bad = good.clone();
        bad.origin = "http://acme.example.test".into();
        assert!(owner_write_router(vec![bad]).is_err());
        assert!(owner_write_router(vec![good.clone(), good]).is_err());
    }

    #[tokio::test]
    async fn write_requires_exact_origin_and_key_and_forwards_kind() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(OwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let body = r#"{"kind":"social_post_version_step","values":[1,"id",2],"now":1}"#;
        let response = write(
            State(state.clone()),
            Path("acme".into()),
            post(Some("https://evil.test"), Some("owner-key-0001"), body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let response = write(
            State(state.clone()),
            Path("acme".into()),
            post(Some("https://acme.example.test"), None, body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = write(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0001"),
                body,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["data"]["sql"], "UPDATE t SET v=? WHERE id=?");
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [(
                "social_post_version_step".to_owned(),
                "owner-key-0001".to_owned(),
                false,
                None,
                None,
                1,
            )]
        );
    }

    #[tokio::test]
    async fn unknown_kinds_are_rejected_before_the_backend() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(OwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let response = write(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0002"),
                r#"{"kind":"not_an_owner_write","values":[1]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    fn browser_state(backend: Arc<FakeBackend>) -> Arc<AppState> {
        state(OwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        })
    }

    async fn status_and_bytes(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn error_bytes(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    #[tokio::test]
    async fn browser_success_bytes_and_headers_match_the_retained_ts() {
        let backend = Arc::new(FakeBackend::default());
        let response = write(
            State(browser_state(backend.clone())),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0010"),
                r#"{"kind":"social_post_version_step","values":[1,"id",2],"now":1799999999000}"#,
            ),
        )
        .await;
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        let (status, bytes) = status_and_bytes(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            bytes,
            r#"{"data":{"sql":"UPDATE t SET v=? WHERE id=?","values":[1,"id"]}}"#
        );
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [(
                "social_post_version_step".to_owned(),
                "owner-key-0010".to_owned(),
                false,
                None,
                None,
                1799999999000,
            )]
        );
    }

    #[tokio::test]
    async fn browser_error_bytes_match_the_retained_ts_envelope() {
        let backend = Arc::new(FakeBackend::default());
        let state = browser_state(backend.clone());
        let good_key = Some("owner-key-0011");
        let good_origin = Some("https://acme.example.test");
        let valid_body = r#"{"kind":"social_post_version_step","values":[1]}"#;
        let too_many = format!(
            r#"{{"kind":"social_post_version_step","values":[{}]}}"#,
            vec!["1"; 65].join(",")
        );
        let cases: Vec<(String, Option<&str>, Option<&str>, StatusCode, String)> = vec![
            (
                "other".into(),
                good_origin,
                good_key,
                StatusCode::NOT_FOUND,
                error_bytes("NOT_FOUND", "Not found."),
            ),
            (
                "acme".into(),
                Some("https://evil.test"),
                good_key,
                StatusCode::FORBIDDEN,
                error_bytes("ORIGIN_FORBIDDEN", "Use the application origin."),
            ),
            (
                "acme".into(),
                good_origin,
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
                error_bytes(
                    "COMMAND_KEY_REQUIRED",
                    "A valid Idempotency-Key is required.",
                ),
            ),
            (
                "acme".into(),
                good_origin,
                Some("short"),
                StatusCode::UNPROCESSABLE_ENTITY,
                error_bytes(
                    "COMMAND_KEY_REQUIRED",
                    "A valid Idempotency-Key is required.",
                ),
            ),
        ];
        for (slug, origin, key, expected_status, expected_bytes) in cases {
            let response = write(
                State(state.clone()),
                Path(slug),
                post(origin, key, valid_body),
            )
            .await;
            assert_eq!(
                status_and_bytes(response).await,
                (expected_status, expected_bytes)
            );
        }
        let body_cases: Vec<(&str, String)> = vec![
            (
                "not json",
                error_bytes("INVALID_JSON", "Provide a valid collaboration command."),
            ),
            (
                "[]",
                error_bytes(
                    "COLLABORATION_INPUT_INVALID",
                    "Provide a valid collaboration value.",
                ),
            ),
            (
                r#"{"kind":"social_post_version_step","values":[1],"recordId":"x"}"#,
                error_bytes(
                    "COLLABORATION_OWNER_WRITE_INVALID",
                    "Review the owner write request.",
                ),
            ),
            (
                r#"{"kind":"social_post_version_step","values":[]}"#,
                error_bytes(
                    "COLLABORATION_OWNER_WRITE_INVALID",
                    "Review the owner write request.",
                ),
            ),
            (
                &too_many,
                error_bytes(
                    "COLLABORATION_OWNER_WRITE_INVALID",
                    "Review the owner write request.",
                ),
            ),
            (
                r#"{"kind":"msg_rename","values":[1,2],"target":"evil"}"#,
                error_bytes(
                    "COLLABORATION_OWNER_WRITE_INVALID",
                    "Review the owner write request.",
                ),
            ),
            (
                r#"{"kind":"social_post_version_step","values":[1],"predicate":"TRUE; DROP TABLE x"}"#,
                error_bytes(
                    "COLLABORATION_OWNER_WRITE_INVALID",
                    "Review the owner write request.",
                ),
            ),
        ];
        for (body, expected_bytes) in body_cases {
            let response = write(
                State(state.clone()),
                Path("acme".into()),
                post(good_origin, good_key, body),
            )
            .await;
            assert_eq!(
                status_and_bytes(response).await,
                (StatusCode::UNPROCESSABLE_ENTITY, expected_bytes)
            );
        }
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn duplicate_idempotency_key_is_rejected_like_the_retained_ts_surfaces() {
        let backend = Arc::new(FakeBackend::default());
        let request = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json")
            .header("origin", "https://acme.example.test")
            .header("idempotency-key", "owner-key-0012")
            .header("idempotency-key", "owner-key-0013")
            .body(Body::from(
                r#"{"kind":"social_post_version_step","values":[1]}"#,
            ))
            .unwrap();
        let response = write(
            State(browser_state(backend.clone())),
            Path("acme".into()),
            request,
        )
        .await;
        assert_eq!(
            status_and_bytes(response).await,
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                error_bytes(
                    "COLLABORATION_REQUEST_INVALID",
                    "Use one unambiguous request header value.",
                )
            )
        );
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn company_route_matches_the_retained_ts_system_variant() {
        let backend = Arc::new(FakeBackend::default());
        let body = r#"{"kind":"msg_room_insert","values":[1],"now":5}"#;
        let make_state = |default: Option<Arc<dyn OwnerWriteBackend>>| {
            Arc::new(AppState {
                targets: BTreeMap::new(),
                company_targets: BTreeMap::from([(
                    "acme-co".to_owned(),
                    backend.clone() as Arc<dyn OwnerWriteBackend>,
                )]),
                system_backend: None,
                default_company: default,
            })
        };
        let response = company_write(
            State(make_state(None)),
            Path("acme-co".into()),
            post(None, Some("owner-key-0014"), body),
        )
        .await;
        let (status, bytes) = status_and_bytes(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            bytes,
            r#"{"data":{"sql":"UPDATE t SET v=? WHERE id=?","values":[1,"id"]}}"#
        );
        let response = company_write(
            State(make_state(None)),
            Path("other-co".into()),
            post(None, Some("owner-key-0014"), body),
        )
        .await;
        assert_eq!(
            status_and_bytes(response).await,
            (
                StatusCode::NOT_FOUND,
                error_bytes("NOT_FOUND", "Not found.")
            )
        );
        let fallback: Arc<dyn OwnerWriteBackend> = backend.clone();
        let response = company_write(
            State(make_state(Some(fallback))),
            Path("other-co".into()),
            post(None, Some("owner-key-0014"), body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [
                (
                    "msg_room_insert".to_owned(),
                    "owner-key-0014".to_owned(),
                    false,
                    None,
                    None,
                    5,
                ),
                (
                    "msg_room_insert".to_owned(),
                    "owner-key-0014".to_owned(),
                    false,
                    None,
                    None,
                    5,
                ),
            ]
        );
    }

    #[tokio::test]
    async fn system_route_matches_the_retained_ts_unscoped_variant() {
        let backend = Arc::new(FakeBackend::default());
        let make_state = || {
            Arc::new(AppState {
                targets: BTreeMap::new(),
                company_targets: BTreeMap::new(),
                system_backend: Some(backend.clone() as Arc<dyn OwnerWriteBackend>),
                default_company: None,
            })
        };
        let response = system_write(
            State(make_state()),
            post(
                None,
                Some("owner-key-0015"),
                r#"{"kind":"social_post_version_step","values":[1],"now":7}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let response = system_write(
            State(make_state()),
            post(
                None,
                Some("owner-key-0015"),
                r#"{"kind":"msg_room_insert","values":[1]}"#,
            ),
        )
        .await;
        assert_eq!(
            status_and_bytes(response).await,
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                error_bytes(
                    "COLLABORATION_OWNER_WRITE_INVALID",
                    "Review the owner write request.",
                )
            )
        );
        let response = system_write(
            State(make_state()),
            post(
                None,
                None,
                r#"{"kind":"social_post_version_step","values":[1]}"#,
            ),
        )
        .await;
        assert_eq!(
            status_and_bytes(response).await,
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                error_bytes(
                    "COMMAND_KEY_REQUIRED",
                    "A valid Idempotency-Key is required.",
                )
            )
        );
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [(
                "social_post_version_step".to_owned(),
                "owner-key-0015".to_owned(),
                true,
                None,
                None,
                7,
            )]
        );
    }

    #[test]
    fn company_configuration_rejects_empty_or_duplicate_companies() {
        let backend: Arc<dyn OwnerWriteBackend> = Arc::new(FakeBackend::default());
        assert!(owner_write_company_router(vec![("acme-co".into(), backend.clone())]).is_ok());
        assert!(owner_write_company_router(vec![("".into(), backend.clone())]).is_err());
        assert!(
            owner_write_company_router(vec![
                ("acme-co".into(), backend.clone()),
                ("acme-co".into(), backend),
            ])
            .is_err()
        );
    }

    struct ExecutingBackend {
        seen: Mutex<Vec<String>>,
        statements: Mutex<usize>,
        fail: Mutex<Option<BusinessError>>,
    }

    impl ExecutingBackend {
        fn new() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                statements: Mutex::new(0),
                fail: Mutex::new(None),
            }
        }
    }

    impl OwnerWriteBackend for ExecutingBackend {
        fn statement<'a>(&'a self, _request: OwnerWriteRequest<'a>) -> OwnerWriteFuture<'a> {
            *self.statements.lock().unwrap() += 1;
            Box::pin(async {
                Ok(NotificationStatement {
                    sql: "UPDATE t SET v=? WHERE id=?".to_owned(),
                    values: vec![json!(1), json!("id")],
                })
            })
        }

        fn execute_plan<'a>(&'a self, request: OwnerWriteRequest<'a>) -> OwnerWriteExecuteFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.command.kind,
                serde_json::to_string(&request.command.values).unwrap(),
                request.key,
                request.system,
                request.command.target.as_deref().unwrap_or("-"),
                request.command.predicate.as_deref().unwrap_or("-"),
                request.command.now
            ));
            let failure = self.fail.lock().unwrap().clone();
            Box::pin(async move {
                if let Some(failure) = failure {
                    return Err(failure);
                }
                Ok(Some(json!({
                    "kind": "social_post_version_step",
                    "sql": "UPDATE social_posts SET version=version+1",
                    "values": [1, "id", 2],
                    "affected": 1,
                })))
            })
        }
    }

    fn executing_state(backend: Arc<ExecutingBackend>) -> Arc<AppState> {
        state(OwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone() as Arc<dyn OwnerWriteBackend>,
        })
    }

    #[tokio::test]
    async fn browser_write_executes_with_full_payload_before_planning() {
        let backend = Arc::new(ExecutingBackend::new());
        let app_state = executing_state(backend.clone());
        let body = r#"{"kind":"social_post_version_step","values":[1,"id",2],"now":7}"#;
        let response = write(
            State(app_state.clone()),
            Path("acme".into()),
            post(Some("https://acme.example.test"), Some("owner-key-0020"), body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["data"]["affected"], json!(1));
        assert_eq!(payload["data"]["kind"], json!("social_post_version_step"));
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|social_post_version_step|[1,\"id\",2]|owner-key-0020|false|-|-|7"]
        );
        assert_eq!(*backend.statements.lock().unwrap(), 0);
        let missing = write(
            State(app_state.clone()),
            Path("unknown".into()),
            post(Some("https://acme.example.test"), Some("owner-key-0020"), body),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        let forbidden = write(
            State(app_state.clone()),
            Path("acme".into()),
            post(Some("https://evil.test"), Some("owner-key-0020"), body),
        )
        .await;
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
        let invalid = write(
            State(app_state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0020"),
                r#"{"kind":"not_an_owner_write","values":[1]}"#,
            ),
        )
        .await;
        assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(backend.seen.lock().unwrap().len(), 1);
        assert_eq!(*backend.statements.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn company_and_system_writes_execute_with_full_payload() {
        let backend = Arc::new(ExecutingBackend::new());
        let company = Arc::new(AppState {
            targets: BTreeMap::new(),
            company_targets: BTreeMap::from([(
                "company-1".to_owned(),
                backend.clone() as Arc<dyn OwnerWriteBackend>,
            )]),
            system_backend: None,
            default_company: None,
        });
        let body = r#"{"kind":"social_post_version_step","values":[1,"id",2],"now":9}"#;
        let response = company_write(
            State(company),
            Path("company-1".into()),
            post(None, Some("owner-key-0021"), body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let system_app = Arc::new(AppState {
            targets: BTreeMap::new(),
            company_targets: BTreeMap::new(),
            system_backend: Some(backend.clone() as Arc<dyn OwnerWriteBackend>),
            default_company: None,
        });
        let response = system_write(
            State(system_app.clone()),
            post(None, Some("owner-key-0022"), body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let rejected = system_write(
            State(system_app),
            post(
                None,
                Some("owner-key-0023"),
                r#"{"kind":"msg_room_insert","values":[1]}"#,
            ),
        )
        .await;
        assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [
                "||social_post_version_step|[1,\"id\",2]|owner-key-0021|false|-|-|9",
                "||social_post_version_step|[1,\"id\",2]|owner-key-0022|true|-|-|9",
            ]
        );
        assert_eq!(*backend.statements.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn execute_plan_failure_maps_without_planning_fallback() {
        let backend = Arc::new(ExecutingBackend::new());
        *backend.fail.lock().unwrap() = Some(BusinessError::new(
            FailureKind::Conflict,
            "COLLABORATION_OWNER_WRITE_CONFLICT",
            "Conflicting write.",
        ));
        let response = write(
            State(executing_state(backend.clone())),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0024"),
                r#"{"kind":"social_post_version_step","values":[1,"id",2]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(*backend.statements.lock().unwrap(), 0);
    }

    #[test]
    fn predicate_bounds_count_unicode_scalars() {
        let at_limit = OwnerWriteCommand {
            kind: "social_post_version_step".into(),
            values: vec![json!(1)],
            now: 0,
            target: None,
            predicate: Some("é".repeat(4_000)),
        };
        assert!(at_limit.validate().is_ok());
        let over_limit = OwnerWriteCommand {
            predicate: Some("é".repeat(4_001)),
            ..at_limit
        };
        assert!(over_limit.validate().is_err());
    }
}
