//! Native HTTP ingress for the physical Asset register.
//!
//! Transport facts only: registered Host/Holding targets, origin, idempotency,
//! bounded JSON and error mapping. Normal Account session resolution, current
//! Company/branch/department scope and the serializable owner unit are supplied
//! by the composition backend, which must implement `AssetHttpBackend`.
use crate::register::application::{AssetDetail, AssetRegisterFilter, AssetWorkspace};
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type AssetHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetRenderedContext {
    pub user_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub revision: i64,
    pub role: String,
    pub assignment_scope_kind: String,
    pub modules: Vec<String>,
    pub permissions: Vec<String>,
    pub expires_at: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct AssetWorkspaceResponse {
    pub data: AssetWorkspace,
    pub context: AssetRenderedContext,
}

#[derive(Clone, Debug, Serialize)]
pub struct AssetDetailResponse {
    pub data: AssetDetail,
    pub context: AssetRenderedContext,
}

#[derive(Clone, Debug, Serialize)]
pub struct AssetCommandResponse {
    pub data: Value,
    pub context: AssetRenderedContext,
}

pub enum AssetHttpReadReply {
    Workspace(Box<AssetWorkspaceResponse>),
    Detail(Box<AssetDetailResponse>),
}

pub struct AssetHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: Option<&'a str>,
    pub filter: AssetRegisterFilter,
}

pub struct AssetHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// Bounded raw JSON bytes. The composition backend owns parsing so it can
    /// retain the original UTF-16 units used by the Workflow fingerprint.
    pub body: &'a [u8],
    pub key: &'a CommandKey,
}

/// Composition-owned authentication, scope and owner-unit adapter. The owner
/// router never mints an actor or a Company.
pub trait AssetHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: AssetHttpReadRequest<'a>,
    ) -> AssetHttpFuture<'a, AssetHttpReadReply>;
    fn command<'a>(
        &'a self,
        request: AssetHttpCommandRequest<'a>,
    ) -> AssetHttpFuture<'a, AssetCommandResponse>;
}

pub struct AssetHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn AssetHttpBackend>,
}

struct AssetHttpState {
    targets: BTreeMap<(String, String), AssetHttpTarget>,
}

#[derive(Deserialize)]
struct AssetReadQuery {
    id: Option<String>,
    search: Option<String>,
    category: Option<String>,
    status: Option<String>,
    unit: Option<String>,
}

fn read_filter(query: &AssetReadQuery) -> Result<AssetRegisterFilter, BusinessError> {
    AssetRegisterFilter::new(
        query.search.as_deref().unwrap_or(""),
        query.category.as_deref().unwrap_or(""),
        query.status.as_deref().unwrap_or(""),
        query.unit.as_deref().unwrap_or(""),
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "ASSET_COMMAND_REQUIRED",
        "Choose a current Asset registration or lifecycle action.",
    )
}

fn unique_header(
    headers: &HeaderMap,
    name: axum::http::header::HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "ASSET_REQUEST_INVALID",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value.to_str().map_err(|_| {
                BusinessError::invalid("ASSET_REQUEST_INVALID", "Use a valid request header.")
            })
        })
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        if rest.is_empty()
            || rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@'))
        {
            return false;
        }
        // The keyed development container serves exact Holding origins on its
        // local HTTPS port. Production origins remain port-free.
        if let Some((host, port)) = rest.rsplit_once(':') {
            return host.ends_with(".erpx.localhost") && port == "3443";
        }
        true
    })
}

pub fn asset_router(targets: Vec<AssetHttpTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "ASSETS_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/assets",
            get(read).post(command),
        )
        .with_state(Arc::new(AssetHttpState {
            targets: configured,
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
    if error.code == "ASSET_REGISTRATION_MONEY_INTERNAL" {
        return (StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error":{"code":"INTERNAL_ERROR","message":"The request could not be completed."}})))
            .into_response();
    }
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded<T: Serialize>(body: &T) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, axum::http::HeaderValue::from_static(value));
    }
    response
}

fn target<'a>(
    state: &'a AssetHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a AssetHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn read(
    State(state): State<Arc<AssetHttpState>>,
    Path(slug): Path<String>,
    Query(query): Query<AssetReadQuery>,
    request: Request,
) -> Response {
    let public = match unique_header(request.headers(), header::HeaderName::from_static("x-erpx-api-transport")) {
        Ok(value) => value == Some("public"),
        Err(error) => return error_response(error),
    };
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let id = query.id.as_deref().map(RecordId::new).transpose()?;
        let filter = read_filter(&query)?;
        target
            .backend
            .read(AssetHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
                id: id.as_ref().map(RecordId::as_str),
                filter,
            })
            .await
    }
    .await;
    match result {
        Ok(AssetHttpReadReply::Workspace(reply)) => bounded(&reply),
        Ok(AssetHttpReadReply::Detail(reply)) => bounded(&reply),
        Err(error) if public => error_response(public_error(error)),
        Err(error) => error_response(error),
    }
}

async fn command(
    State(state): State<Arc<AssetHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let public = match unique_header(request.headers(), header::HeaderName::from_static("x-erpx-api-transport")) {
        Ok(value) => value == Some("public"),
        Err(error) => return error_response(error),
    };
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if unique_header(request.headers(), header::ORIGIN)?
            .is_some_and(|value| value != target.origin)
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique_header(
            request.headers(),
            axum::http::HeaderName::from_static("idempotency-key"),
        )?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
        })
        .and_then(CommandKey::new)?;
        if !unique_header(request.headers(), header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(malformed());
        }
        let headers = request.headers().clone();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller Asset command.")
            })?;
        target
            .backend
            .command(AssetHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                body: &body,
                key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) if public => bounded(&serde_json::json!({"data": reply.data})),
        Ok(reply) => bounded(&reply),
        Err(error) if public => error_response(public_error(error)),
        Err(error) => error_response(error),
    }
}

fn public_error(error: BusinessError) -> BusinessError {
    match error.kind {
        FailureKind::Unauthenticated => BusinessError::new(
            error.kind, "UNAUTHENTICATED", "Sign in to continue.",
        ),
        FailureKind::NotFound if error.code == "ASSET_NOT_FOUND" => BusinessError::new(
            error.kind, "ASSET_NOT_FOUND", "Asset not found in this scope.",
        ),
        FailureKind::NotFound if error.code != "ASSETS_SOURCE_NOT_FOUND" => BusinessError::new(
            error.kind, "NOT_FOUND", "Asset not found in this scope.",
        ),
        FailureKind::Unavailable
            if !matches!(error.code, "ASSET_REGISTRATION_MONEY_INTERNAL"
                | "PACKAGE_ENFORCEMENT_CONFIGURATION" | "PACKAGE_ENFORCEMENT_ENVIRONMENT") =>
        {
            BusinessError::new(
                error.kind, "NATIVE_ASSETS_UNAVAILABLE", "The native Assets service is unavailable.",
            )
        }
        _ if error.code == "ASSET_NOT_FOUND" => BusinessError::new(
            error.kind, "ASSET_NOT_FOUND", "Asset not found in this scope.",
        ),
        _ => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(
        search: Option<&str>,
        category: Option<&str>,
        status: Option<&str>,
        unit: Option<&str>,
    ) -> AssetReadQuery {
        AssetReadQuery {
            id: None,
            search: search.map(str::to_owned),
            category: category.map(str::to_owned),
            status: status.map(str::to_owned),
            unit: unit.map(str::to_owned),
        }
    }

    #[test]
    fn read_filter_builds_packaged_params_and_defaults_empty() {
        let filter = read_filter(&query(
            Some(" pump "),
            Some("motor"),
            Some("in_service"),
            Some("branch-1"),
        ))
        .unwrap();
        assert_eq!(filter.search, "pump");
        assert_eq!(filter.category, "motor");
        assert_eq!(filter.status, "in_service");
        assert_eq!(filter.unit, "branch-1");
        assert_eq!(
            read_filter(&query(None, None, None, None)).unwrap(),
            AssetRegisterFilter::default()
        );
    }

    #[test]
    fn read_filter_rejects_overlong_parts() {
        let long = "a".repeat(201);
        for query in [
            query(Some(&long), None, None, None),
            query(None, Some(&long), None, None),
            query(None, None, Some(&long), None),
            query(None, None, None, Some(&long)),
        ] {
            assert_eq!(
                read_filter(&query).unwrap_err().code,
                "ASSET_REGISTER_FILTER_INVALID"
            );
        }
    }

    #[test]
    fn public_error_preserves_asset_not_found_with_generic_message() {
        let kept = public_error(BusinessError::new(
            FailureKind::NotFound,
            "ASSET_NOT_FOUND",
            "Synthetic detail.",
        ));
        assert_eq!(kept.kind, FailureKind::NotFound);
        assert_eq!(kept.code, "ASSET_NOT_FOUND");
        assert_eq!(kept.message, "Asset not found in this scope.");
        let generic = public_error(BusinessError::new(
            FailureKind::NotFound,
            "SYNTHETIC_NOT_FOUND",
            "Synthetic detail.",
        ));
        assert_eq!(generic.code, "NOT_FOUND");
        assert_eq!(generic.message, "Asset not found in this scope.");
        let source = public_error(BusinessError::new(
            FailureKind::NotFound,
            "ASSETS_SOURCE_NOT_FOUND",
            "Synthetic source.",
        ));
        assert_eq!(source.code, "ASSETS_SOURCE_NOT_FOUND");
        assert_eq!(source.message, "Synthetic source.");
        let wrong_kind = public_error(BusinessError::new(
            FailureKind::Conflict,
            "ASSET_NOT_FOUND",
            "Synthetic detail leak.",
        ));
        assert_eq!(wrong_kind.kind, FailureKind::Conflict);
        assert_eq!(wrong_kind.code, "ASSET_NOT_FOUND");
        assert_eq!(wrong_kind.message, "Asset not found in this scope.");
    }

    struct Missing(BusinessError);

    impl AssetHttpBackend for Missing {
        fn read<'a>(
            &'a self,
            _: AssetHttpReadRequest<'a>,
        ) -> AssetHttpFuture<'a, AssetHttpReadReply> {
            let error = self.0.clone();
            Box::pin(async move { Err(error) })
        }

        fn command<'a>(
            &'a self,
            _: AssetHttpCommandRequest<'a>,
        ) -> AssetHttpFuture<'a, AssetCommandResponse> {
            let error = self.0.clone();
            Box::pin(async move { Err(error) })
        }
    }

    fn missing_target(host: &str, slug: &str, error: BusinessError) -> AssetHttpTarget {
        AssetHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: format!("https://{host}"),
            backend: Arc::new(Missing(error)),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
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
        )
    }

    #[tokio::test]
    async fn public_missing_asset_reads_and_commands_are_sanitized_private_passthrough() {
        let router = asset_router(vec![
            missing_target(
                "acme.example.test",
                "acme",
                BusinessError::new(
                    FailureKind::NotFound,
                    "ASSET_NOT_FOUND",
                    "Synthetic detail leak.",
                ),
            ),
            missing_target(
                "generic.example.test",
                "generic",
                BusinessError::new(
                    FailureKind::NotFound,
                    "SYNTHETIC_NOT_FOUND",
                    "Synthetic detail leak.",
                ),
            ),
            missing_target(
                "source.example.test",
                "source",
                BusinessError::new(
                    FailureKind::NotFound,
                    "ASSETS_SOURCE_NOT_FOUND",
                    "Synthetic source.",
                ),
            ),
            missing_target(
                "wrong.example.test",
                "wrong",
                BusinessError::new(
                    FailureKind::Conflict,
                    "ASSET_NOT_FOUND",
                    "Synthetic detail leak.",
                ),
            ),
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        let transport = |public: bool| {
            if public {
                "x-erpx-api-transport: public\r\n"
            } else {
                ""
            }
        };
        let get = |host: &str, slug: &str, public: bool| {
            format!(
                "GET /api/v1/holdings/{slug}/assets?id=missing-asset HTTP/1.1\r\nHost: {host}\r\n{}Connection: close\r\n\r\n",
                transport(public)
            )
        };
        let post = |host: &str, slug: &str, public: bool| {
            format!(
                "POST /api/v1/holdings/{slug}/assets HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\nIdempotency-Key: asset-missing-key\r\nContent-Type: application/json\r\n{}Connection: close\r\nContent-Length: 2\r\n\r\n{{}}",
                transport(public)
            )
        };
        let sanitized = serde_json::json!({
            "error": {"code": "ASSET_NOT_FOUND", "message": "Asset not found in this scope."}
        });
        for raw in [
            get("acme.example.test", "acme", true),
            post("acme.example.test", "acme", true),
        ] {
            let (status, body) = http(addr, raw).await;
            assert_eq!(status, 404);
            assert_eq!(body, sanitized);
            assert!(!body.to_string().contains("Synthetic"), "{body}");
        }
        for raw in [
            get("acme.example.test", "acme", false),
            post("acme.example.test", "acme", false),
        ] {
            let (status, body) = http(addr, raw).await;
            assert_eq!(status, 404);
            assert_eq!(body["error"]["code"], "ASSET_NOT_FOUND");
            assert_eq!(body["error"]["message"], "Synthetic detail leak.");
        }
        let (status, body) = http(addr, get("generic.example.test", "generic", true)).await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            serde_json::json!({
                "error": {"code": "NOT_FOUND", "message": "Asset not found in this scope."}
            })
        );
        let (status, body) = http(addr, get("source.example.test", "source", true)).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "ASSETS_SOURCE_NOT_FOUND");
        assert_eq!(body["error"]["message"], "Synthetic source.");
        for raw in [
            get("wrong.example.test", "wrong", true),
            post("wrong.example.test", "wrong", true),
        ] {
            let (status, body) = http(addr, raw).await;
            assert_eq!(status, 409);
            assert_eq!(body, sanitized);
            assert!(!body.to_string().contains("Synthetic"), "{body}");
        }
        let (status, body) = http(addr, get("wrong.example.test", "wrong", false)).await;
        assert_eq!(status, 409);
        assert_eq!(body["error"]["code"], "ASSET_NOT_FOUND");
        assert_eq!(body["error"]["message"], "Synthetic detail leak.");
        server.abort();
    }
}
