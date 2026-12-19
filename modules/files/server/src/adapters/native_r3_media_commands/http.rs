//! Exact Holding axum routes for the three media-publication commands. The
//! router owns only transport: one bounded JSON body, the registered Host and
//! Origin, a bounded Idempotency-Key and bounded identity headers. The owner
//! application and SQLx store own every business decision and statement.

use std::{collections::BTreeMap, sync::Arc};

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;

use super::application::{
    CommandContext, CommandTarget, PublicationCommandStore, approve as approve_command,
    reorder as reorder_command, revoke as revoke_command,
};
use super::domain::{parse_order, parse_reason};
use super::postgres::PgPublicationCommandStore;
use crate::adapters::native_media_publications::PublicationEnvironment;
use crate::domain::attachment_features::require_attachments_v2;

const BODY_LIMIT: usize = 64 * 1024;
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_MODULES: HeaderName = HeaderName::from_static("x-erpx-context-modules");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

struct TargetState {
    origin: String,
    store: Arc<dyn PublicationCommandStore>,
    environment: PublicationEnvironment,
}

struct AppState {
    targets: BTreeMap<(String, String), TargetState>,
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn publication_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PUBLICATION_NOT_FOUND",
        "Media publication not found.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

fn valid_origin(origin: &str) -> bool {
    let rest = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"));
    rest.is_some_and(|host| {
        !host.is_empty()
            && !host.bytes().any(|byte| {
                byte.is_ascii_whitespace() || matches!(byte, b'/' | b'?' | b'#' | b'@' | b'\\')
            })
    })
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid(
            "MEDIA_PUBLICATIONS_INVALID",
            "Use one bounded request.",
        ));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| invalid("MEDIA_PUBLICATIONS_INVALID", "Use one bounded request."))
        })
        .transpose()
}

fn identity(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique_header(headers, name)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .ok_or_else(|| invalid("MEDIA_PUBLICATIONS_INVALID", "Use one bounded request."))?;
    Ok(value.to_owned())
}

/// Bounded non-empty identity without the `RecordId` alphabet (assignment ids).
fn bounded_identity(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    identity(headers, name)
}

fn optional_slug(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if !value.is_empty() && value.chars().count() <= 128 => {
            Ok(Some(value.to_owned()))
        }
        Some(_) => Err(invalid(
            "MEDIA_PUBLICATIONS_INVALID",
            "Use one bounded request.",
        )),
    }
}

fn modules(headers: &HeaderMap) -> Result<Vec<String>, BusinessError> {
    let Some(value) = unique_header(headers, CONTEXT_MODULES)? else {
        return Ok(Vec::new());
    };
    if value.len() > 4096 {
        return Err(invalid(
            "MEDIA_PUBLICATIONS_INVALID",
            "Use one bounded request.",
        ));
    }
    let parsed: Vec<String> = value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    if parsed.len() > 128 || parsed.iter().any(|item| item.chars().count() > 128) {
        return Err(invalid(
            "MEDIA_PUBLICATIONS_INVALID",
            "Use one bounded request.",
        ));
    }
    Ok(parsed)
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

fn payload(value: Value) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": value}))).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

fn target_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a TargetState, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn body(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Request body must be valid JSON."))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| invalid("VALIDATION_FAILED", "Request body must be valid JSON."))
}

type CommandRun = for<'a> fn(
    &'a dyn PublicationCommandStore,
    &'a CommandContext,
    &'a Value,
    Option<(&'a str, &'a str)>,
    &'a PublicationEnvironment,
) -> super::application::CommandFuture<'a, Value>;

struct CommandCall<'a> {
    origin: &'a str,
    environment: &'a PublicationEnvironment,
    parse_body: bool,
    target_type: Option<&'a str>,
    target_id: Option<&'a str>,
    run: CommandRun,
}

async fn command(
    request: Request,
    store: Arc<dyn PublicationCommandStore>,
    call: CommandCall<'_>,
) -> Response {
    let CommandCall {
        origin,
        environment,
        parse_body,
        target_type,
        target_id,
        run,
    } = call;
    let result = async {
        let headers = request.headers().clone();
        if let Some(found) = unique_header(&headers, header::ORIGIN)?
            && found != origin {
                return Err(origin_forbidden());
            }
        let key = unique_header(&headers, KEY_HEADER)?
            .ok_or_else(|| {
                invalid(
                    "COMMAND_KEY_REQUIRED",
                    "A valid Idempotency-Key is required.",
                )
            })
            .and_then(|value| {
                CommandKey::new(value).map_err(|_| {
                    invalid(
                        "COMMAND_KEY_REQUIRED",
                        "A valid Idempotency-Key is required.",
                    )
                })
            })?;
        let company = identity(&headers, CONTEXT_COMPANY)?;
        let user = identity(&headers, CONTEXT_USER)?;
        let holding_id = identity(&headers, CONTEXT_HOLDING)?;
        let assignment_id = bounded_identity(&headers, CONTEXT_ASSIGNMENT)?;
        let branch_slug = optional_slug(&headers, WORKSPACE_BRANCH)?;
        let department_slug = optional_slug(&headers, WORKSPACE_DEPARTMENT)?;
        let modules = modules(&headers)?;
        let permissions = unique_header(&headers, CONTEXT_PERMISSIONS)?
            .unwrap_or("")
            .split(',')
            .filter(|value| !value.is_empty())
            .map(|value| value.trim().to_owned())
            .collect::<Vec<_>>();
        // Approve carries no body (the retained client sends none); order
        // and revoke parse one bounded JSON body.
        let value = if parse_body {
            body(request).await?
        } else {
            Value::Null
        };
        let ctx = CommandContext {
            company,
            user,
            holding_id,
            assignment_id,
            branch_slug,
            department_slug,
            modules,
            permissions,
            key: key.as_str().to_owned(),
            now: now_millis(),
        };
        let resource = target_type.zip(target_id);
        run(store.as_ref(), &ctx, &value, resource, environment).await
    }
    .await;
    match result {
        Ok(value) => payload(value),
        Err(error) => error_response(error),
    }
}

fn now_millis() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(0)
}

async fn order(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = (|| {
        let target = target_for(&state, request.headers(), &slug)?;
        Ok((
            target.store.clone(),
            target.origin.clone(),
            target.environment.clone(),
        ))
    })();
    match result {
        Err(error) => error_response(error),
        Ok((store, origin, environment)) => {
            command(
                request,
                store,
                CommandCall {
                    origin: &origin,
                    environment: &environment,
                    parse_body: true,
                    target_type: None,
                    target_id: None,
                    run: |store, ctx, value, _, environment| {
                    let input = parse_order(value);
                    Box::pin(async move {
                        let input = input?;
                        require_attachments_v2(&**environment)?;
                        reorder_command(store, ctx, &input).await
                    })
                },
                },
            )
            .await
        }
    }
}

async fn approve(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = (|| {
        let target = target_for(&state, request.headers(), &slug)?;
        if !valid_resource_id(&id) {
            return Err(publication_not_found());
        }
        Ok((
            target.store.clone(),
            target.origin.clone(),
            target.environment.clone(),
        ))
    })();
    match result {
        Err(error) => error_response(error),
        Ok((store, origin, environment)) => {
            command(
                request,
                store,
                CommandCall {
                    origin: &origin,
                    environment: &environment,
                    parse_body: false,
                    target_type: None,
                    target_id: Some(&id),
                    run: |store, ctx, _, resource, environment| {
                    let id = resource.map(|(_, id)| id.to_owned())
                        .unwrap_or_default();
                    Box::pin(async move {
                        require_attachments_v2(&**environment)?;
                        approve_command(store, ctx, &id).await
                    })
                },
                },
            )
            .await
        }
    }
}

async fn revoke(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = (|| {
        let target = target_for(&state, request.headers(), &slug)?;
        if !valid_resource_id(&id) {
            return Err(publication_not_found());
        }
        Ok((
            target.store.clone(),
            target.origin.clone(),
            target.environment.clone(),
        ))
    })();
    match result {
        Err(error) => error_response(error),
        Ok((store, origin, environment)) => {
            command(
                request,
                store,
                CommandCall {
                    origin: &origin,
                    environment: &environment,
                    parse_body: true,
                    target_type: None,
                    target_id: Some(&id),
                    run: |store, ctx, value, resource, environment| {
                    let reason = parse_reason(value);
                    let id = resource.map(|(_, id)| id.to_owned())
                        .unwrap_or_default();
                    Box::pin(async move {
                        let reason = reason?;
                        require_attachments_v2(&**environment)?;
                        revoke_command(store, ctx, &id, &reason).await
                    })
                },
                },
            )
            .await
        }
    }
}

fn valid_resource_id(id: &str) -> bool {
    !id.is_empty() && id.chars().count() <= 180
}

fn configure(
    entries: impl IntoIterator<
        Item = (
            CommandTarget,
            Arc<dyn PublicationCommandStore>,
            PublicationEnvironment,
        ),
    >,
) -> Result<Arc<AppState>, BusinessError> {
    let mut targets = BTreeMap::new();
    for (target, store, environment) in entries {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || targets
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    TargetState {
                        origin: target.origin,
                        store,
                        environment,
                    },
                )
                .is_some()
        {
            return Err(invalid(
                "MEDIA_PUBLICATIONS_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if targets.is_empty() {
        return Err(invalid(
            "MEDIA_PUBLICATIONS_CONFIG_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Arc::new(AppState { targets }))
}

/// Router from pre-built owner ports with an injected environment. The lead
/// mounts it once per Holding.
pub fn media_commands_router_bundle(
    entries: impl IntoIterator<
        Item = (
            CommandTarget,
            Arc<dyn PublicationCommandStore>,
            PublicationEnvironment,
        ),
    >,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/media-publications/order",
            post(order),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/media-publications/{publication_id}/approve",
            post(approve),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/media-publications/{publication_id}/revoke",
            post(revoke),
        )
        .with_state(configure(entries)?))
}

/// Router from pre-built owner ports; the environment reads the process
/// environment exactly as the retained TS `ports.environment()` default.
pub fn media_commands_router(
    entries: impl IntoIterator<Item = (CommandTarget, Arc<dyn PublicationCommandStore>)>,
) -> Result<Router, BusinessError> {
    let environment: PublicationEnvironment = Arc::new(|key: &str| std::env::var(key).ok());
    media_commands_router_bundle(
        entries
            .into_iter()
            .map(|(target, store)| (target, store, environment.clone())),
    )
}

/// Per-holding constructor: one Pg store per registered Holding pool.
pub fn media_commands_router_for_holdings(
    targets: Vec<(CommandTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    media_commands_router(targets.into_iter().map(|(target, pool)| {
        let store: Arc<dyn PublicationCommandStore> =
            Arc::new(PgPublicationCommandStore::new(pool));
        (target, store)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::adapters::native_r3_media_commands::{CommandFuture, OrderInput};

    struct Noop;
    impl PublicationCommandStore for Noop {
        fn reorder(&self, _: &CommandContext, _: &OrderInput) -> CommandFuture<'_, Value> {
            Box::pin(async { Ok(serde_json::json!({"orderVersion":2})) })
        }
        fn approve(&self, _: &CommandContext, _: &str) -> CommandFuture<'_, Value> {
            Box::pin(async { Ok(Value::Null) })
        }
        fn revoke(&self, _: &CommandContext, _: &str, _: &str) -> CommandFuture<'_, Value> {
            Box::pin(async { Ok(Value::Null) })
        }
    }

    #[test]
    fn configuration_rejects_duplicate_and_unregistered_targets() {
        let store = Arc::new(Noop) as Arc<dyn PublicationCommandStore>;
        let target = CommandTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
        };
        assert!(media_commands_router(vec![(target.clone(), store.clone())]).is_ok());
        assert!(
            media_commands_router(vec![(target.clone(), store.clone()), (target, store),]).is_err()
        );
        assert!(media_commands_router(Vec::new()).is_err());
    }

    #[test]
    fn validation_helpers_match_the_next_handlers() {
        assert!(valid_slug("acme-holding_1"));
        assert!(!valid_slug("Acme"));
        assert!(valid_origin("https://acme.example.test"));
        assert!(!valid_origin("https://acme.example.test/path"));
    }

    #[test]
    fn error_envelope_and_status_match_the_next_handlers() {
        let response = error_response(invalid(
            "COMMAND_KEY_REQUIRED",
            "A valid Idempotency-Key is required.",
        ));
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = payload(serde_json::json!({"orderVersion":2}));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let response = error_response(origin_forbidden());
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let response = error_response(publication_not_found());
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    struct Recording {
        approvals: Arc<std::sync::Mutex<u32>>,
    }

    impl PublicationCommandStore for Recording {
        fn reorder(&self, _: &CommandContext, _: &OrderInput) -> CommandFuture<'_, Value> {
            Box::pin(async { Ok(Value::Null) })
        }
        fn approve(&self, _: &CommandContext, _: &str) -> CommandFuture<'_, Value> {
            *self.approvals.lock().unwrap() += 1;
            Box::pin(async { Ok(serde_json::json!({"state":"approved"})) })
        }
        fn revoke(&self, _: &CommandContext, _: &str, _: &str) -> CommandFuture<'_, Value> {
            Box::pin(async { Ok(Value::Null) })
        }
    }

    fn env(pairs: &[(&str, &str)]) -> PublicationEnvironment {
        let map: BTreeMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect();
        Arc::new(move |key| map.get(key).cloned())
    }

    async fn serve_recording(
        probe: Recording,
        environment: PublicationEnvironment,
    ) -> (u16, tokio::task::JoinHandle<()>) {
        use erpx_platform_runtime_server::public::http_support::serve;
        let target = CommandTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
        };
        let store: Arc<dyn PublicationCommandStore> = Arc::new(probe);
        let router = media_commands_router_bundle(vec![(target, store, environment)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr.port(), server)
    }

    async fn raw_http(addr: std::net::SocketAddr, raw: &str) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        (status, text)
    }

    fn approve_request() -> String {
        format!(
            "POST /api/v1/holdings/acme/media-publications/pub-1/approve HTTP/1.1\r\n\
             Host: acme.example.test\r\n\
             Origin: https://acme.example.test\r\n\
             Idempotency-Key: key-12345678\r\n\
             x-erpx-context-company: company-1\r\n\
             x-erpx-context-user: user-1\r\n\
             x-erpx-context-holding: holding-1\r\n\
             x-erpx-context-assignment: assignment-1\r\n\
             x-erpx-context-permissions: records.review\r\n\
             Content-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    #[tokio::test]
    async fn approve_accepts_the_bodiless_client_request() {
        let approvals = Arc::new(std::sync::Mutex::new(0));
        let (port, server) = serve_recording(
            Recording {
                approvals: approvals.clone(),
            },
            env(&[("ERPX_ATTACHMENTS_V2", "true")]),
        )
        .await;
        let (status, raw) = raw_http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &approve_request(),
        )
        .await;
        server.abort();
        assert_eq!(status, 200, "{raw}");
        assert_eq!(*approvals.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn approve_is_refused_before_the_store_when_v2_is_disabled() {
        let approvals = Arc::new(std::sync::Mutex::new(0));
        let (port, server) = serve_recording(
            Recording {
                approvals: approvals.clone(),
            },
            env(&[]),
        )
        .await;
        let (status, raw) = raw_http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &approve_request(),
        )
        .await;
        server.abort();
        assert_eq!(status, 404, "{raw}");
        assert!(raw.contains("ATTACHMENTS_DISABLED"), "{raw}");
        assert_eq!(*approvals.lock().unwrap(), 0);
    }
}
