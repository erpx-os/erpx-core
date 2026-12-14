//! Native HTTP ingress for the Operations workspace route
//! (`GET|POST /operations`), collaboration slice.
//!
//! Transport facts only, mirroring the retained route in
//! `products/apps/ui/.../operations/route.ts`: first-value `id` query read,
//! origin-if-present then Idempotency-Key then the 65536-byte bounded body
//! (`422 VALIDATION_FAILED`), `422 INVALID_JSON`, the
//! `OPERATIONS_ENTITY_REQUIRED` entity rule, and the create-side Field
//! classification. The workspace/detail/command reads and the Field
//! probes/merges belong to the operations and field-service owners behind
//! [`OperationsHttpBackend`]; every default fails closed with
//! `NATIVE_OPERATIONS_UNAVAILABLE` until composition binds them. This
//! crate never flips those flags.
//!
//! G-O1 (pin packet §3, Option A): the operations owner registers the
//! identical `GET|POST /operations` path, so composition must mount
//! exactly one of the two routers for it — never both (axum rejects a
//! duplicate `(path, method)` merge). This collaboration router is the
//! replacement target: at the lead landing it replaces the owner merge
//! (with the bound backend and the retargeted gate arm); until then it
//! stays unmounted and the owner router remains the live mount.
use crate::adapters::collaboration_work_http::canonical_destination_links;
use crate::adapters::http_ingress::{bounded, error_response, unique_header, valid_origin};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, body::to_bytes, header, routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

/// TS `boundedCommandBody` cap (streamed bytes before JSON parsing).
const COMMAND_BODY_LIMIT: usize = 65_536;
const KEY_HEADER: header::HeaderName = header::HeaderName::from_static("idempotency-key");

pub type OperationsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_OPERATIONS_UNAVAILABLE",
        "The native Operations reader is unavailable.",
    )
}

#[derive(Clone, Debug)]
pub enum OperationsReadKind {
    Workspace,
    Detail { id: String },
}

pub struct OperationsHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: OperationsReadKind,
}

/// Merged Field detail for the `404` fallback branch. Composition owns the
/// retained workspace/detail validation; this port returns the complete
/// merged payload or `Ok(None)` when no Field record applies.
pub struct OperationsHttpFieldDetailRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: &'a str,
}

pub struct OperationsHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// Original bounded command bytes, forwarded verbatim like the TS route.
    pub body: &'a str,
    pub input: &'a Value,
    pub key: CommandKey,
}

/// Field-owned command execution. `body` is the original bounded bytes.
pub struct OperationsHttpFieldCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a str,
    pub input: &'a Value,
    pub key: CommandKey,
}

/// Composition-owned operations/field adapter. Every method defaults to
/// the fail-closed retained behavior, so an unbound target can never serve
/// a partial workspace.
pub trait OperationsHttpBackend: Send + Sync {
    fn workspace<'a>(
        &'a self,
        _request: OperationsHttpReadRequest<'a>,
    ) -> OperationsHttpFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
    fn detail<'a>(
        &'a self,
        _request: OperationsHttpReadRequest<'a>,
    ) -> OperationsHttpFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
    fn command<'a>(
        &'a self,
        _request: OperationsHttpCommandRequest<'a>,
    ) -> OperationsHttpFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
    /// Field detail fallback for a `404` detail read. `Ok(None)` keeps the
    /// original not-found error.
    fn field_detail<'a>(
        &'a self,
        _request: OperationsHttpFieldDetailRequest<'a>,
    ) -> OperationsHttpFuture<'a, Option<Value>> {
        Box::pin(async { Ok(None) })
    }
    /// Field-owned command execution. `Ok(None)` falls through to
    /// [`Self::command`] (the stored-row probe answered "not Field").
    fn field_command<'a>(
        &'a self,
        _request: OperationsHttpFieldCommandRequest<'a>,
    ) -> OperationsHttpFuture<'a, Option<Value>> {
        Box::pin(async { Ok(None) })
    }
}

#[derive(Clone)]
pub struct OperationsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn OperationsHttpBackend>,
}

pub struct OperationsHttpState {
    targets: BTreeMap<(String, String), OperationsHttpTarget>,
}

impl OperationsHttpState {
    /// Validate exact distinct registered Holding targets.
    pub fn new(targets: Vec<OperationsHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.host, &target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "OPERATIONS_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn target<'a>(
    state: &'a OperationsHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a OperationsHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// TS route entity rule: the command is a JSON object naming a `policy` or
/// an `exception` command.
pub fn operations_entity(input: &Value) -> Result<(), BusinessError> {
    match input.get("entity") {
        Some(Value::String(entity)) if matches!(entity.as_str(), "policy" | "exception") => Ok(()),
        _ => Err(BusinessError::invalid(
            "OPERATIONS_ENTITY_REQUIRED",
            "Choose a policy or exception command.",
        )),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperationsFieldClass {
    /// Create-side Field ownership is decidable from the command alone.
    FieldOwned,
    NotOwned,
    /// A stored row id must be probed by composition (`nativeFieldPolicy`
    /// or `nativeFieldException` in the retained route).
    NeedsProbe,
}

/// Create-side Field classification, mirroring the retained route: a
/// string `id` needs the stored-row probe; a policy create is Field-owned
/// when `sourceKinds` includes `field_service_order`; an exception create
/// when `source.kind` is `field_service_order`.
pub fn operations_field_class(input: &Value) -> OperationsFieldClass {
    if matches!(input.get("id"), Some(Value::String(_))) {
        return OperationsFieldClass::NeedsProbe;
    }
    match input.get("entity").and_then(Value::as_str) {
        Some("policy") => {
            let owned = input
                .get("sourceKinds")
                .and_then(Value::as_array)
                .is_some_and(|kinds| {
                    kinds
                        .iter()
                        .any(|kind| kind.as_str() == Some("field_service_order"))
                });
            if owned {
                OperationsFieldClass::FieldOwned
            } else {
                OperationsFieldClass::NotOwned
            }
        }
        Some("exception") => {
            let owned = input
                .get("source")
                .and_then(|source| source.get("kind"))
                .and_then(Value::as_str)
                == Some("field_service_order");
            if owned {
                OperationsFieldClass::FieldOwned
            } else {
                OperationsFieldClass::NotOwned
            }
        }
        _ => OperationsFieldClass::NotOwned,
    }
}

/// TS `URLSearchParams` first-value read for the `id` query parameter.
fn query_id(request: &Request) -> Option<String> {
    let raw = request.uri().query()?;
    url::form_urlencoded::parse(raw.as_bytes())
        .find(|(name, _)| name == "id")
        .map(|(_, value)| value.into_owned())
}

pub fn operations_router(targets: Vec<OperationsHttpTarget>) -> Result<Router, BusinessError> {
    let state = OperationsHttpState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/operations",
            get(read_operations).post(command_operations),
        )
        .with_state(Arc::new(state)))
}

/// Workspace/detail read. A detail `404` falls back to the merged Field
/// detail port (the retained route's field-service branch); every other
/// failure passes through unchanged.
pub async fn read_operations(
    State(state): State<Arc<OperationsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let id = query_id(&request);
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let read = |kind: OperationsReadKind| OperationsHttpReadRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            kind,
        };
        match id {
            None => {
                target
                    .backend
                    .workspace(read(OperationsReadKind::Workspace))
                    .await
            }
            Some(id) => match target
                .backend
                .detail(read(OperationsReadKind::Detail { id: id.clone() }))
                .await
            {
                Ok(data) => Ok(data),
                Err(error) if error.kind == FailureKind::NotFound => {
                    match target
                        .backend
                        .field_detail(OperationsHttpFieldDetailRequest {
                            host: &target.host,
                            holding_slug: &target.holding_slug,
                            headers: &headers,
                            id: &id,
                        })
                        .await
                    {
                        Ok(Some(data)) => Ok(data),
                        Ok(None) => Err(error),
                        Err(field_error) => Err(field_error),
                    }
                }
                Err(error) => Err(error),
            },
        }
    }
    .await;
    match result {
        Ok(data) => bounded(canonical_destination_links(&data)),
        Err(error) => error_response(error),
    }
}

fn key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

/// Strict Field-branch origin rule: the `Origin` header must equal the
/// application origin exactly (a missing header fails).
fn require_exact_origin(headers: &HeaderMap, expected: &str) -> Result<(), BusinessError> {
    match unique_header(headers, header::ORIGIN)? {
        Some(value) if value == expected => Ok(()),
        _ => Err(origin_forbidden()),
    }
}

async fn run_command(
    target: &OperationsHttpTarget,
    headers: &HeaderMap,
    body: &str,
    input: &Value,
    key: CommandKey,
) -> Result<Value, BusinessError> {
    target
        .backend
        .command(OperationsHttpCommandRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            body,
            input,
            key,
        })
        .await
}

/// Operations command. Transport order mirrors the retained route:
/// origin-if-present, key presence, bounded body, JSON parse, entity rule,
/// Field classification, then the Field branch (with its strict origin
/// pre-check, before any Field execution) or the operations command port.
/// Success payloads pass through `canonicalDestinationLinks`.
pub async fn command_operations(
    State(state): State<Arc<OperationsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if let Some(origin) = unique_header(&headers, header::ORIGIN)?
            && origin != target.origin
        {
            return Err(origin_forbidden());
        }
        let key_text = unique_header(&headers, KEY_HEADER)?
            .unwrap_or("")
            .to_owned();
        if key_text.is_empty() {
            return Err(key_required());
        }
        let bytes = to_bytes(request.into_body(), COMMAND_BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid(
                    "VALIDATION_FAILED",
                    "The command exceeds its bounded input.",
                )
            })?;
        let body = String::from_utf8_lossy(&bytes).into_owned();
        let input: Value = serde_json::from_slice(body.as_bytes())
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use a JSON command."))?;
        operations_entity(&input)?;
        let key = CommandKey::new(key_text).map_err(|_| key_required())?;
        match operations_field_class(&input) {
            OperationsFieldClass::FieldOwned | OperationsFieldClass::NeedsProbe => {
                // Retained native branch: exact origin required before any
                // Field execution (a missing header fails here).
                require_exact_origin(&headers, &target.origin)?;
                match target
                    .backend
                    .field_command(OperationsHttpFieldCommandRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        body: &body,
                        input: &input,
                        key: key.clone(),
                    })
                    .await?
                {
                    Some(data) => Ok(data),
                    None => run_command(target, &headers, &body, &input, key.clone()).await,
                }
            }
            OperationsFieldClass::NotOwned => {
                run_command(target, &headers, &body, &input, key.clone()).await
            }
        }
    }
    .await;
    match result {
        Ok(data) => bounded(canonical_destination_links(&data)),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        seen: Arc<Mutex<Vec<String>>>,
        workspace_data: Option<Value>,
        detail_data: Option<Value>,
        detail_error: Option<BusinessError>,
        command_data: Option<Value>,
        field_detail_data: Option<Value>,
        field_command_data: Option<Value>,
    }

    fn entity_of(input: &Value) -> String {
        input
            .get("entity")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    impl OperationsHttpBackend for FakeBackend {
        fn workspace<'a>(
            &'a self,
            _request: OperationsHttpReadRequest<'a>,
        ) -> OperationsHttpFuture<'a, Value> {
            self.seen.lock().unwrap().push("workspace".into());
            let data = self.workspace_data.clone();
            Box::pin(async move { Ok(data.unwrap_or_else(|| json!({"rows": []}))) })
        }
        fn detail<'a>(
            &'a self,
            request: OperationsHttpReadRequest<'a>,
        ) -> OperationsHttpFuture<'a, Value> {
            let OperationsReadKind::Detail { id } = request.kind else {
                unreachable!()
            };
            self.seen.lock().unwrap().push(format!("detail:{id}"));
            let data = self.detail_data.clone();
            let error = self.detail_error.clone();
            Box::pin(async move {
                if let Some(error) = error {
                    return Err(error);
                }
                Ok(data.unwrap_or_else(|| json!({"id": id})))
            })
        }
        fn command<'a>(
            &'a self,
            request: OperationsHttpCommandRequest<'a>,
        ) -> OperationsHttpFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("command:{}", entity_of(request.input)));
            let data = self.command_data.clone();
            Box::pin(async move { Ok(data.unwrap_or_else(|| json!({"via": "operations"}))) })
        }
        fn field_detail<'a>(
            &'a self,
            request: OperationsHttpFieldDetailRequest<'a>,
        ) -> OperationsHttpFuture<'a, Option<Value>> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("field-detail:{}", request.id));
            let data = self.field_detail_data.clone();
            Box::pin(async move { Ok(data) })
        }
        fn field_command<'a>(
            &'a self,
            request: OperationsHttpFieldCommandRequest<'a>,
        ) -> OperationsHttpFuture<'a, Option<Value>> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("field-command:{}", entity_of(request.input)));
            let data = self.field_command_data.clone();
            Box::pin(async move { Ok(data) })
        }
    }

    struct MinimalBackend;
    impl OperationsHttpBackend for MinimalBackend {}

    async fn start_backend(backend: Arc<dyn OperationsHttpBackend>) -> std::net::SocketAddr {
        let router = operations_router(vec![OperationsHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, Value, String) {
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
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(Value::Null),
            text,
        )
    }

    fn get(path: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n")
    }

    fn post_with_origin(body: &str, key: Option<&str>, origin: Option<&str>) -> String {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/operations HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(origin) = origin {
            raw.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        raw
    }

    fn post(body: &str, key: Option<&str>, origin: bool) -> String {
        post_with_origin(body, key, origin.then_some("https://acme.example.test"))
    }

    #[test]
    fn field_class_and_entity_mirror_the_retained_route() {
        assert_eq!(
            operations_field_class(&json!({"entity":"policy","id":"p1"})),
            OperationsFieldClass::NeedsProbe
        );
        assert_eq!(
            operations_field_class(
                &json!({"entity":"policy","sourceKinds":["field_service_order"]})
            ),
            OperationsFieldClass::FieldOwned
        );
        assert_eq!(
            operations_field_class(&json!({"entity":"policy","sourceKinds":["crm_lead"]})),
            OperationsFieldClass::NotOwned
        );
        assert_eq!(
            operations_field_class(
                &json!({"entity":"exception","source":{"kind":"field_service_order"}})
            ),
            OperationsFieldClass::FieldOwned
        );
        assert_eq!(
            operations_field_class(&json!({"entity":"exception","source":{"kind":"crm_lead"}})),
            OperationsFieldClass::NotOwned
        );
        assert_eq!(
            operations_field_class(&json!({"entity":"exception"})),
            OperationsFieldClass::NotOwned
        );
        for input in [
            json!({"entity":"bogus"}),
            json!({"entity":7}),
            json!({}),
            json!([]),
        ] {
            let error = operations_entity(&input).unwrap_err();
            assert_eq!(error.code, "OPERATIONS_ENTITY_REQUIRED", "{input}");
            assert_eq!(error.message, "Choose a policy or exception command.");
        }
        assert!(operations_entity(&json!({"entity":"policy"})).is_ok());
        assert!(operations_entity(&json!({"entity":"exception"})).is_ok());
    }

    #[tokio::test]
    async fn workspace_and_detail_reads_canonicalize() {
        let backend = Arc::new(FakeBackend {
            workspace_data: Some(json!({"href": "/operations/exc-1", "rows": []})),
            ..FakeBackend::default()
        });
        let addr = start_backend(backend).await;
        let (status, body, _) = http(addr, &get("/api/v1/holdings/acme/operations")).await;
        assert_eq!(status, 200);
        assert_eq!(
            body["data"]["href"],
            "/projects-routines/operations/exc-1/overview"
        );
        let (status, body, _) = http(addr, &get("/api/v1/holdings/acme/operations?id=exc-1")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["id"], "exc-1");
    }

    #[tokio::test]
    async fn detail_404_falls_back_to_the_merged_field_detail() {
        let backend = Arc::new(FakeBackend {
            detail_error: Some(BusinessError::new(
                FailureKind::NotFound,
                "OPERATION_NOT_FOUND",
                "The operation is unavailable.",
            )),
            field_detail_data: Some(json!({"merged": true, "row": {"id": "exc-1"}})),
            ..FakeBackend::default()
        });
        let seen = backend.seen.clone();
        let addr = start_backend(backend).await;
        let (status, body, _) = http(addr, &get("/api/v1/holdings/acme/operations?id=exc-1")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["merged"], true);
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["detail:exc-1".to_owned(), "field-detail:exc-1".to_owned()]
        );
    }

    #[tokio::test]
    async fn detail_404_without_field_passes_through() {
        let backend = Arc::new(FakeBackend {
            detail_error: Some(BusinessError::new(
                FailureKind::NotFound,
                "OPERATION_NOT_FOUND",
                "The operation is unavailable.",
            )),
            ..FakeBackend::default()
        });
        let addr = start_backend(backend).await;
        let (status, body, _) = http(addr, &get("/api/v1/holdings/acme/operations?id=exc-1")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "OPERATION_NOT_FOUND");
    }

    #[tokio::test]
    async fn default_ports_fail_closed() {
        let addr = start_backend(Arc::new(MinimalBackend)).await;
        let (status, body, _) = http(addr, &get("/api/v1/holdings/acme/operations")).await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_OPERATIONS_UNAVAILABLE");
        assert_eq!(
            body["error"]["message"],
            "The native Operations reader is unavailable."
        );
        let (status, body, _) = http(
            addr,
            &post(r#"{"entity":"policy"}"#, Some("ops-key-000001"), true),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_OPERATIONS_UNAVAILABLE");
    }

    #[tokio::test]
    async fn post_validation_order_matches_the_retained_route() {
        let backend = Arc::new(FakeBackend::default());
        let addr = start_backend(backend.clone()).await;
        let (status, body, _) = http(addr, &post(r#"{"entity":"policy"}"#, None, true)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(body["error"]["message"], "Idempotency-Key is required.");
        let (status, body, _) = http(addr, &post("not-json", Some("ops-key-000001"), true)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        assert_eq!(body["error"]["message"], "Use a JSON command.");
        for payload in [
            r#"{"entity":"bogus"}"#,
            r#"{}"#,
            r#"{"entity":"policy","id":"p1"}"#,
        ] {
            // The probe-shaped payload is valid here; the bogus ones are not.
            let (status, body, _) = http(addr, &post(payload, Some("ops-key-000001"), true)).await;
            if payload.contains("bogus") || payload == "{}" {
                assert_eq!(status, 422, "{payload}");
                assert_eq!(body["error"]["code"], "OPERATIONS_ENTITY_REQUIRED");
            } else {
                assert_eq!(status, 200, "{payload}");
            }
        }
        assert_eq!(
            *backend.seen.lock().unwrap(),
            vec![
                "field-command:policy".to_owned(),
                "command:policy".to_owned()
            ]
        );
    }

    #[tokio::test]
    async fn field_owned_command_and_strict_origin_precheck() {
        let backend = Arc::new(FakeBackend {
            field_command_data: Some(json!({"via": "field"})),
            ..FakeBackend::default()
        });
        let seen = backend.seen.clone();
        let addr = start_backend(backend).await;
        let payload = r#"{"entity":"exception","source":{"kind":"field_service_order","id":"o1"}}"#;
        let (status, body, _) = http(addr, &post(payload, Some("ops-key-000002"), true)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["via"], "field");
        // Without an Origin header the first check passes (origin-if-present)
        // but the retained native-branch strict pre-check forbids the
        // request before any Field execution.
        let (status, body, _) = http(addr, &post(payload, Some("ops-key-000002"), false)).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        assert_eq!(body["error"]["message"], "Use the application origin.");
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["field-command:exception".to_owned()]
        );
        // A non-Field exception create goes to the operations command port.
        let (status, body, _) = http(
            addr,
            &post(
                r#"{"entity":"exception","source":{"kind":"crm_lead","id":"l1"}}"#,
                Some("ops-key-000003"),
                true,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["via"], "operations");
    }

    #[tokio::test]
    async fn bad_origin_performs_zero_execution() {
        let backend = Arc::new(FakeBackend {
            field_command_data: Some(json!({"via": "field"})),
            ..FakeBackend::default()
        });
        let seen = backend.seen.clone();
        let addr = start_backend(backend).await;
        let field = r#"{"entity":"exception","source":{"kind":"field_service_order","id":"o1"}}"#;
        let probe = r#"{"entity":"policy","id":"p1"}"#;
        let operations = r#"{"entity":"exception","source":{"kind":"crm_lead","id":"l1"}}"#;
        let evil = Some("https://evil.example.test");
        for (payload, raw) in [
            // Missing origin fails the strict Field pre-check.
            (field, post(field, Some("ops-key-000010"), false)),
            (probe, post(probe, Some("ops-key-000011"), false)),
            // Wrong origin fails the origin-if-present check on any branch.
            (field, post_with_origin(field, Some("ops-key-000012"), evil)),
            (probe, post_with_origin(probe, Some("ops-key-000013"), evil)),
            (
                operations,
                post_with_origin(operations, Some("ops-key-000014"), evil),
            ),
        ] {
            let (status, body, _) = http(addr, &raw).await;
            assert_eq!(status, 403, "{payload}");
            assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN", "{payload}");
            assert_eq!(
                body["error"]["message"], "Use the application origin.",
                "{payload}"
            );
            assert!(
                seen.lock().unwrap().is_empty(),
                "bad-origin request executed: {payload}"
            );
        }
        // The strict rule applies only to the Field branch: a missing
        // origin still reaches the operations command port.
        let (status, body, _) = http(addr, &post(operations, Some("ops-key-000015"), false)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["via"], "operations");
        assert_eq!(*seen.lock().unwrap(), vec!["command:exception".to_owned()]);
        // A correct origin still executes the Field branch.
        let (status, body, _) = http(addr, &post(field, Some("ops-key-000016"), true)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["via"], "field");
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "command:exception".to_owned(),
                "field-command:exception".to_owned()
            ]
        );
    }
}
