
use std::collections::BTreeMap;
use std::sync::Arc;

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;

use super::attachment_http::{
    AttachmentCreateSetHttpRequest, AttachmentReadHttpBackend, AttachmentReadHttpListRequest,
    ensure_empty_body,
};
use crate::domain::native_r3_attachment_sets as sets;


pub struct AttachmentSetsTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn AttachmentReadHttpBackend>,
}

struct AttachmentSetsState {
    targets: BTreeMap<(String, String), AttachmentSetsTarget>,
}

pub fn router(targets: Vec<AttachmentSetsTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !sets::valid_slug(&target.holding_slug)
            || !sets::valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(sets::PATH, get(list_sets).post(create_set))
        .with_state(Arc::new(AttachmentSetsState {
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

fn created(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::CREATED, Json(body)).into_response();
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

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FILES_ATTACHMENT_SETS_ROUTE_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "A valid Idempotency-Key is required.",
    )
}

fn owner_unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn json_body_limit() -> BusinessError {
    BusinessError::invalid("JSON_BODY_LIMIT", "The request body is too large.")
}

fn length_limit(error: &dyn std::error::Error) -> bool {
    let mut source = error.source();
    while let Some(current) = source {
        if current.to_string() == "length limit exceeded" {
            return true;
        }
        source = current.source();
    }
    false
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(sets::malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| sets::malformed()))
        .transpose()
}

fn target<'a>(
    state: &'a AttachmentSetsState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a AttachmentSetsTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn json_content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
    let value = unique_header(headers, header::CONTENT_TYPE)?.ok_or_else(sets::malformed)?;
    let mut parts = value.split(';');
    let media_type = parts.next().unwrap_or_default().trim();
    if !media_type.eq_ignore_ascii_case("application/json")
        || parts.any(|part| !part.trim().eq_ignore_ascii_case("charset=utf-8"))
    {
        return Err(sets::malformed());
    }
    Ok(())
}

fn declared_body_too_large(headers: &HeaderMap, limit: usize) -> Result<bool, BusinessError> {
    Ok(
        unique_header(headers, header::CONTENT_LENGTH)?.is_some_and(|value| {
            value
                .trim()
                .parse::<usize>()
                .is_ok_and(|declared| declared > limit)
        }),
    )
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let key = unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .ok_or_else(command_key_required)?;
    if !sets::valid_key(key) {
        return Err(command_key_required());
    }
    Ok(key.to_owned())
}


async fn list_sets(
    State(state): State<Arc<AttachmentSetsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        let values = sets::query_values(request.uri().query())?;
        let (filter, read_only) = sets::list_filter(&values)?;
        ensure_empty_body(request).await?;
        target
            .backend
            .list(AttachmentReadHttpListRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                filter: &filter,
                read_only,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateBody {
    target_type: String,
    target_id: String,
    component_kind: String,
    #[serde(default)]
    component_ref: Option<String>,
    purpose_key: String,
    expected_target_version: i64,
}

async fn create_set(
    State(state): State<Arc<AttachmentSetsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(sets::malformed());
        }
        let origin = unique_header(&headers, header::ORIGIN)?;
        if origin.is_some_and(|origin| origin != target.origin) {
            return Err(origin_forbidden());
        }
        json_content_type(&headers)?;
        if declared_body_too_large(&headers, sets::MAX_BODY_BYTES)? {
            return Err(json_body_limit());
        }
        let bytes = to_bytes(request.into_body(), sets::MAX_BODY_BYTES)
            .await
            .map_err(|error| {
                if length_limit(&error) {
                    json_body_limit()
                } else {
                    sets::validation_failed()
                }
            })?;
        let body: CreateBody =
            serde_json::from_slice(&bytes).map_err(|_| sets::validation_failed())?;
        sets::validate_create(
            &body.target_type,
            &body.target_id,
            &body.component_kind,
            body.component_ref.as_deref(),
            &body.purpose_key,
            body.expected_target_version,
        )?;
        let key = command_key(&headers)?;
        match sets::classify(&body.target_type) {
            sets::SetsRoute::Generic => {}
            sets::SetsRoute::Project => {
                return Err(owner_unavailable(
                    "NATIVE_PROJECT_FILES_REQUIRED",
                    "Project files are served by the native project file service.",
                ));
            }
            sets::SetsRoute::FieldServiceVisit => {
                return Err(owner_unavailable(
                    "FIELD_FILES_NATIVE_REQUIRED",
                    "The native Field file service is required.",
                ));
            }
            sets::SetsRoute::FinanceJournal | sets::SetsRoute::FinancePayment => {
                return Err(owner_unavailable(
                    "ATTACHMENT_OWNER_UNAVAILABLE",
                    "File evidence ownership is unavailable.",
                ));
            }
        }
        target
            .backend
            .create_set(AttachmentCreateSetHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                target_type: &body.target_type,
                target_id: &body.target_id,
                component_kind: &body.component_kind,
                component_ref: body.component_ref.as_deref(),
                purpose_key: &body.purpose_key,
                expected_target_version: body.expected_target_version,
                command_key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => created(reply.value()),
        Err(error) if error.code == "JSON_BODY_LIMIT" => {
            let mut response = error_response(error);
            *response.status_mut() = StatusCode::PAYLOAD_TOO_LARGE;
            response
        }
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::attachment_http::{
        AttachmentCommandHttpWithdrawRequest, AttachmentReadHttpFuture, AttachmentReadHttpReply,
        AttachmentReadHttpStatusRequest,
    };
    use super::*;
    use std::sync::Mutex;

    struct FakeBackend {
        calls: Mutex<Vec<String>>,
    }

    fn reply(data: serde_json::Value) -> AttachmentReadHttpReply {
        AttachmentReadHttpReply {
            data,
            context: serde_json::json!({"holdingSlug": "acme"}),
        }
    }

    impl AttachmentReadHttpBackend for FakeBackend {
        fn list<'a>(
            &'a self,
            request: AttachmentReadHttpListRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            Box::pin(async move {
                self.calls.lock().expect("mutex").push(format!(
                    "list:{}:{}:{}:{:?}",
                    request.filter.target_type(),
                    request.filter.target_id(),
                    request.read_only,
                    request.filter.expected_target_version()
                ));
                Ok(reply(serde_json::json!([{"id": "set-1"}])))
            })
        }

        fn status<'a>(
            &'a self,
            _: AttachmentReadHttpStatusRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            Box::pin(async { Err(missing()) })
        }

        fn withdraw<'a>(
            &'a self,
            _: AttachmentCommandHttpWithdrawRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            Box::pin(async { Err(missing()) })
        }

        fn create_set<'a>(
            &'a self,
            request: AttachmentCreateSetHttpRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            Box::pin(async move {
                self.calls.lock().expect("mutex").push(format!(
                    "create:{}:{}:{}:{}:{}:{}:{}",
                    request.target_type,
                    request.target_id,
                    request.component_kind,
                    request.component_ref.unwrap_or("-"),
                    request.purpose_key,
                    request.expected_target_version,
                    request.command_key
                ));
                Ok(reply(serde_json::json!({"id": "set-1"})))
            })
        }
    }

    fn target(backend: Arc<FakeBackend>) -> AttachmentSetsTarget {
        AttachmentSetsTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend,
        }
    }

    async fn serve(backend: Arc<FakeBackend>) -> (u16, tokio::task::JoinHandle<()>) {
        let router = router(vec![target(backend)]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let port = listener.local_addr().expect("addr").port();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (port, server)
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status");
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or(("", ""));
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
            head.to_owned(),
        )
    }

    fn addr(port: u16) -> std::net::SocketAddr {
        std::net::SocketAddr::from(([127, 0, 0, 1], port))
    }

    fn get(query: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/attachment-sets{query} HTTP/1.1\r\n\
             Host: acme.example.test\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
        )
    }

    const CREATE_BODY: &str = r#"{"targetType":"record_doc","targetId":"doc-1","componentKind":"record","purposeKey":"evidence","expectedTargetVersion":2}"#;

    fn post(
        origin: Option<&str>,
        key: Option<&str>,
        content_type: &str,
        body: &str,
        query: &str,
    ) -> String {
        let origin_line = origin.map(|value| format!("Origin: {value}\r\n")).unwrap_or_default();
        let key_line = key.map(|value| format!("Idempotency-Key: {value}\r\n")).unwrap_or_default();
        format!(
            "POST /api/v1/holdings/acme/attachment-sets{query} HTTP/1.1\r\n\
             Host: acme.example.test\r\n{origin_line}{key_line}\
             Content-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn get_serves_mounted_envelope_and_headers() {
        let backend = Arc::new(FakeBackend {
            calls: Mutex::new(Vec::new()),
        });
        let (port, server) = serve(backend.clone()).await;
        let (status, body, head) = http(
            addr(port),
            get("?targetType=record_doc&targetId=doc-1&expectedTargetVersion=2"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"][0]["id"], "set-1");
        assert_eq!(body["context"]["holdingSlug"], "acme");
        assert!(
            head.to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );
        assert_eq!(
            *backend.calls.lock().expect("mutex"),
            vec!["list:record_doc:doc-1:false:Some(2)".to_owned()]
        );
    }

    #[tokio::test]
    async fn get_fails_closed_without_target_or_on_unknown_host() {
        let backend = Arc::new(FakeBackend {
            calls: Mutex::new(Vec::new()),
        });
        let (port, server) = serve(backend.clone()).await;
        let (status, body, _) = http(addr(port), get("?targetType=record_doc")).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "ATTACHMENT_TARGET_REQUIRED");
        let (status, body, _) =
            http(addr(port), get("?targetType=record_doc&targetId=doc-1&bogus=1")).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "ATTACHMENT_REQUEST_INVALID");
        let wrong_host = get("?targetType=record_doc&targetId=doc-1")
            .replace("acme.example.test", "attacker.example.test");
        let (status, body, _) = http(addr(port), wrong_host).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        server.abort();
        assert!(backend.calls.lock().expect("mutex").is_empty());
    }

    #[tokio::test]
    async fn post_creates_with_retained_transport_contract() {
        let backend = Arc::new(FakeBackend {
            calls: Mutex::new(Vec::new()),
        });
        let (port, server) = serve(backend.clone()).await;
        let raw = post(
            Some("https://acme.example.test"),
            Some("command-key-1"),
            "application/json",
            CREATE_BODY,
            "",
        );
        let (status, body, _) = http(addr(port), raw).await;
        server.abort();
        assert_eq!(status, 201);
        assert_eq!(body["data"]["id"], "set-1");
        assert_eq!(
            *backend.calls.lock().expect("mutex"),
            vec!["create:record_doc:doc-1:record:-:evidence:2:command-key-1".to_owned()]
        );
    }

    #[tokio::test]
    async fn post_refuses_cross_product_targets_before_backend() {
        let backend = Arc::new(FakeBackend {
            calls: Mutex::new(Vec::new()),
        });
        let (port, server) = serve(backend.clone()).await;
        for (target_type, code) in [
            ("project", "NATIVE_PROJECT_FILES_REQUIRED"),
            ("field_service_visit", "FIELD_FILES_NATIVE_REQUIRED"),
            ("finance_journal", "ATTACHMENT_OWNER_UNAVAILABLE"),
            ("finance_payment", "ATTACHMENT_OWNER_UNAVAILABLE"),
        ] {
            let body = CREATE_BODY.replace("record_doc", target_type);
            let raw = post(
                Some("https://acme.example.test"),
                Some("command-key-1"),
                "application/json",
                &body,
                "",
            );
            let (status, body, _) = http(addr(port), raw).await;
            assert_eq!(status, 503, "target: {target_type}");
            assert_eq!(body["error"]["code"], code, "target: {target_type}");
        }
        server.abort();
        assert!(backend.calls.lock().expect("mutex").is_empty());
    }

    #[tokio::test]
    async fn post_fails_closed_on_origin_key_schema_and_query() {
        let backend = Arc::new(FakeBackend {
            calls: Mutex::new(Vec::new()),
        });
        let (port, server) = serve(backend.clone()).await;
        let cases: Vec<(String, u16, &str)> = vec![
            (
                post(
                    Some("https://attacker.example.test"),
                    Some("command-key-1"),
                    "application/json",
                    CREATE_BODY,
                    "",
                ),
                403,
                "ORIGIN_FORBIDDEN",
            ),
            (
                post(
                    Some("https://acme.example.test"),
                    None,
                    "application/json",
                    CREATE_BODY,
                    "",
                ),
                422,
                "COMMAND_KEY_REQUIRED",
            ),
            (
                post(
                    Some("https://acme.example.test"),
                    Some("short"),
                    "application/json",
                    CREATE_BODY,
                    "",
                ),
                422,
                "COMMAND_KEY_REQUIRED",
            ),
            (
                post(
                    Some("https://acme.example.test"),
                    Some("command-key-1"),
                    "text/plain",
                    CREATE_BODY,
                    "",
                ),
                422,
                "ATTACHMENT_REQUEST_INVALID",
            ),
            (
                post(
                    Some("https://acme.example.test"),
                    Some("command-key-1"),
                    "application/json",
                    CREATE_BODY,
                    "?x=1",
                ),
                422,
                "ATTACHMENT_REQUEST_INVALID",
            ),
            (
                post(
                    Some("https://acme.example.test"),
                    Some("command-key-1"),
                    "application/json",
                    &CREATE_BODY.replace("\"record\"", "\"chapter\""),
                    "",
                ),
                422,
                "VALIDATION_FAILED",
            ),
            (
                post(
                    Some("https://acme.example.test"),
                    Some("command-key-1"),
                    "application/json",
                    &CREATE_BODY.replace(
                        "\"expectedTargetVersion\":2}",
                        "\"expectedTargetVersion\":2,\"extra\":1}",
                    ),
                    "",
                ),
                422,
                "VALIDATION_FAILED",
            ),
            (
                post(
                    Some("https://acme.example.test"),
                    Some("command-key-1"),
                    "application/json",
                    &CREATE_BODY.replace("\"expectedTargetVersion\":2", "\"expectedTargetVersion\":0"),
                    "",
                ),
                422,
                "VALIDATION_FAILED",
            ),
        ];
        for (raw, want_status, want_code) in cases {
            let (status, body, _) = http(addr(port), raw).await;
            assert_eq!(status, want_status);
            assert_eq!(body["error"]["code"], want_code);
        }
        server.abort();
        assert!(backend.calls.lock().expect("mutex").is_empty());
    }

    #[tokio::test]
    async fn post_rejects_declared_oversize_body_before_parse() {
        let backend = Arc::new(FakeBackend {
            calls: Mutex::new(Vec::new()),
        });
        let (port, server) = serve(backend.clone()).await;
        let raw = format!(
            "POST /api/v1/holdings/acme/attachment-sets HTTP/1.1\r\n\
             Host: acme.example.test\r\nOrigin: https://acme.example.test\r\n\
             Idempotency-Key: command-key-1\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            sets::MAX_BODY_BYTES + 1
        );
        let (status, body, _) = http(addr(port), raw).await;
        server.abort();
        assert_eq!(status, 413);
        assert_eq!(body["error"]["code"], "JSON_BODY_LIMIT");
        assert!(backend.calls.lock().expect("mutex").is_empty());
    }

    #[tokio::test]
    async fn post_rejects_chunked_oversize_body_with_413() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let backend = Arc::new(FakeBackend {
            calls: Mutex::new(Vec::new()),
        });
        let (port, server) = serve(backend.clone()).await;
        let body = "a".repeat(sets::MAX_BODY_BYTES + 1);
        let raw = format!(
            "POST /api/v1/holdings/acme/attachment-sets HTTP/1.1\r\n\
             Host: acme.example.test\r\nOrigin: https://acme.example.test\r\n\
             Idempotency-Key: command-key-1\r\nContent-Type: application/json\r\n\
             Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n\
             {:x}\r\n{}\r\n0\r\n\r\n",
            body.len(),
            body
        );
        let mut stream = tokio::net::TcpStream::connect(addr(port))
            .await
            .expect("connect");
        let (mut reader, mut writer) = tokio::io::split(stream);
        let sent = tokio::spawn(async move {
            let _ = writer.write_all(raw.as_bytes()).await;
        });
        let mut bytes = Vec::new();
        let _ = reader.read_to_end(&mut bytes).await;
        let _ = sent.await;
        server.abort();
        let text = String::from_utf8_lossy(&bytes);
        let status: u16 = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status");
        let (_, payload) = text.split_once("\r\n\r\n").unwrap_or(("", ""));
        let payload: serde_json::Value =
            serde_json::from_str(payload).unwrap_or(serde_json::Value::Null);
        assert_eq!(status, 413);
        assert_eq!(payload["error"]["code"], "JSON_BODY_LIMIT");
        assert!(backend.calls.lock().expect("mutex").is_empty());
    }

    #[test]
    fn configuration_requires_exact_distinct_holdings() {
        let backend: Arc<dyn AttachmentReadHttpBackend> = Arc::new(FakeBackend {
            calls: Mutex::new(Vec::new()),
        });
        let one = |host: &str, slug: &str, origin: &str| AttachmentSetsTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            origin: origin.to_owned(),
            backend: backend.clone(),
        };
        assert!(
            router(vec![one("a.test", "acme", "https://a.test")]).is_ok()
        );
        assert!(
            router(vec![
                one("a.test", "acme", "https://a.test"),
                one("a.test", "acme", "https://a.test"),
            ])
            .is_err()
        );
        assert!(router(vec![]).is_err());
        assert!(router(vec![one("", "acme", "https://a.test")]).is_err());
        assert!(router(vec![one("a.test", "BAD", "https://a.test")]).is_err());
        assert!(router(vec![one("a.test", "acme", "http://a.test")]).is_err());
    }
}
