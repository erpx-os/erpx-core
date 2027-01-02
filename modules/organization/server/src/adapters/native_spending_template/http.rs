//! Owner-local axum ingress for the native spending-template save.

use crate::adapters::native_spending_template::application::{SpendingStore, handle};
use crate::adapters::native_spending_template::domain::{
    SpendingException, SpendingInput, SpendingQuery, invalid, valid_id,
};
use crate::adapters::native_spending_template::postgres::PgSpendingTemplate;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::post, serde_json, to_bytes,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_SCOPE: HeaderName = HeaderName::from_static("x-erpx-context-scope");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");
const IDEMPOTENCY: HeaderName = HeaderName::from_static("idempotency-key");
const MAX_BODY: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct LaneTarget {
    pub host: String,
    pub holding_slug: String,
}

struct LaneState {
    targets: BTreeMap<(String, String), Arc<dyn SpendingStore>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ORGANIZATION_SPENDING_TEMPLATE_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn response_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_SPENDING_TEMPLATE_RESPONSE_INVALID",
        "The native spending-template save could not be encoded.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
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

fn values(headers: &HeaderMap, name: HeaderName) -> Result<Vec<String>, BusinessError> {
    match unique_header(headers, name)? {
        Some(value) => Ok(value
            .split(',')
            .map(|item| item.trim().to_owned())
            .filter(|item| !item.is_empty())
            .collect()),
        None => Ok(Vec::new()),
    }
}

fn actor(headers: &HeaderMap) -> Result<SpendingQuery, BusinessError> {
    let required = |name: HeaderName| {
        unique_header(headers, name)?
            .filter(|value| valid_id(value))
            .ok_or_else(invalid)
            .map(str::to_owned)
    };
    Ok(SpendingQuery {
        company: required(CONTEXT_COMPANY)?,
        user: required(CONTEXT_USER)?,
        assignment: required(CONTEXT_ASSIGNMENT)?,
        permissions: values(headers, CONTEXT_PERMISSIONS)?,
        scope: required(CONTEXT_SCOPE)?,
        branch: unique_header(headers, CONTEXT_BRANCH)?.map(str::to_owned),
        department: unique_header(headers, CONTEXT_DEPARTMENT)?.map(str::to_owned),
    })
}

fn text(value: &serde_json::Value, key: &str) -> Option<String> {
    match value.get(key) {
        Some(serde_json::Value::Null) | None => None,
        Some(serde_json::Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => Some(String::new()),
    }
}

fn parse_input(body: &[u8]) -> Result<SpendingInput, BusinessError> {
    let value: serde_json::Value = serde_json::from_slice(body).map_err(|_| invalid())?;
    let expected_version = value.get("expectedVersion").and_then(serde_json::Value::as_i64).ok_or_else(invalid)?;
    let reason = value.get("reason").and_then(serde_json::Value::as_str).ok_or_else(invalid)?.to_owned();
    let raw = value.get("exceptions").and_then(serde_json::Value::as_array).ok_or_else(invalid)?;
    let mut exceptions = Vec::with_capacity(raw.len());
    for row in raw {
        let position_id = text(row, "positionId");
        let request_kind = text(row, "requestKind");
        let supervisor = text(row, "supervisorUserId");
        if position_id.as_deref() == Some("") || request_kind.as_deref() == Some("") || supervisor.as_deref() == Some("") {
            return Err(invalid());
        }
        exceptions.push(SpendingException {
            position_id,
            request_kind,
            action: row.get("action").and_then(serde_json::Value::as_str).ok_or_else(invalid)?.to_owned(),
            supervisor_user_id: supervisor,
            reason: row.get("reason").and_then(serde_json::Value::as_str).ok_or_else(invalid)?.to_owned(),
        });
    }
    Ok(SpendingInput { expected_version, reason, exceptions })
}

fn router_with_stores(
    targets: Vec<(LaneTarget, Arc<dyn SpendingStore>)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, store) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), store)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/spending-template",
            post(save),
        )
        .with_state(Arc::new(LaneState { targets: configured })))
}

pub fn router(pool: DatabasePool, targets: Vec<LaneTarget>) -> Result<Router, BusinessError> {
    let store: Arc<dyn SpendingStore> = Arc::new(PgSpendingTemplate::new(pool));
    router_with_stores(
        targets
            .into_iter()
            .map(|target| (target, store.clone()))
            .collect(),
    )
}

pub fn router_for_holdings(
    targets: Vec<(LaneTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    router_with_stores(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store: Arc<dyn SpendingStore> = Arc::new(PgSpendingTemplate::new(pool));
                (target, store)
            })
            .collect(),
    )
}

async fn save(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let store = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let key = unique_header(request.headers(), IDEMPOTENCY)?
            .ok_or_else(invalid)?
            .to_owned();
        let query = actor(request.headers())?;
        let bytes = to_bytes(request.into_body(), MAX_BODY)
            .await
            .map_err(|_| invalid())?;
        let input = parse_input(&bytes)?;
        let envelope = handle(store.as_ref(), &query, &input, &key).await?;
        serde_json::to_value(envelope).map_err(|_| response_invalid())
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
    use crate::adapters::native_spending_template::application::{SaveOutcome, StoreFuture};

    struct Stub {
        outcome: SaveOutcome,
    }

    impl SpendingStore for Stub {
        fn save<'a>(&'a self, _: &'a SpendingQuery, _: &'a SpendingInput, _: &'a str, _: &'a str, _: i64) -> StoreFuture<'a, SaveOutcome> {
            let outcome = self.outcome.clone();
            Box::pin(async move { Ok(outcome) })
        }
    }

    fn ok_outcome() -> SaveOutcome {
        SaveOutcome {
            authority: true,
            selector_invalid: false,
            inactive_position: None,
            supervisor_required: false,
            guard_ok: true,
            replay: None,
        }
    }

    fn router_with(outcome: SaveOutcome) -> Router {
        let store: Arc<dyn SpendingStore> = Arc::new(Stub { outcome });
        router_with_stores(vec![(
            LaneTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
            },
            store,
        )])
        .unwrap()
    }

    fn header_end(bytes: &[u8]) -> Option<usize> {
        bytes.windows(4).position(|window| window == b"\r\n\r\n")
    }

    fn content_length(headers: &[u8]) -> Option<usize> {
        String::from_utf8_lossy(headers).lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().ok())
                .flatten()
        })
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        // Read exactly the declared body length: completion never depends on
        // the server closing the socket, so a keep-alive response cannot
        // deadlock the test until timeout. The write side stays open until
        // the response arrives; a half-close races the server's read of the
        // request body and can drop the connection before any response.
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 4096];
        let read = async {
            loop {
                if let Some(end) = header_end(&bytes) {
                    if let Some(length) = content_length(&bytes[..end]) {
                        if bytes.len() >= end + 4 + length {
                            break;
                        }
                    }
                }
                let count = stream.read(&mut chunk).await.unwrap();
                if count == 0 {
                    break;
                }
                bytes.extend_from_slice(&chunk[..count]);
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), read)
            .await
            .expect("native spending-template response timed out");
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

    async fn spawn(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    const BODY: &str = r#"{"expectedVersion":1,"reason":"Company default routing","exceptions":[{"positionId":"pos-1","requestKind":null,"action":"skip_supervisor","supervisorUserId":null,"reason":"No supervisor needed"}]}"#;
    const PATH: &str = "/api/v1/holdings/acme/people/organization/spending-template";

    fn raw_request(
        host: &str,
        path: &str,
        permissions: Option<&str>,
        keys: &[&str],
        body: &str,
    ) -> String {
        let mut raw = format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assignment-1\r\n",
            body.len()
        );
        if let Some(permissions) = permissions {
            raw.push_str(&format!("x-erpx-context-permissions: {permissions}\r\n"));
        }
        for key in keys {
            raw.push_str(&format!("idempotency-key: {key}\r\n"));
        }
        raw.push_str("x-erpx-context-scope: holding\r\nConnection: close\r\n\r\n");
        raw.push_str(body);
        raw
    }

    fn request(host: &str, key: Option<&str>) -> String {
        let keys: Vec<&str> = key.into_iter().collect();
        raw_request(host, PATH, Some("organization.manage"), &keys, BODY)
    }

    async fn stop(server: tokio::task::JoinHandle<()>) {
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn exact_holding_save_succeeds_and_failures_fail_closed() {
        let (addr, server) = spawn(router_with(ok_outcome())).await;
        let (status, body) = http(addr, request("acme.example.test", Some("command-key-1"))).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["id"], "acme-co");
        assert_eq!(body["data"]["version"], 2);

        let wrong_host = http(addr, request("other.example.test", Some("command-key-1"))).await;
        assert_eq!(wrong_host.0, 404);
        let wrong_slug = http(
            addr,
            raw_request(
                "acme.example.test",
                "/api/v1/holdings/other/people/organization/spending-template",
                Some("organization.manage"),
                &["command-key-1"],
                BODY,
            ),
        )
        .await;
        assert_eq!(wrong_slug.0, 404);
        let no_key = http(addr, request("acme.example.test", None)).await;
        assert_eq!(no_key.0, 422);
        let duplicate_key = http(
            addr,
            raw_request(
                "acme.example.test",
                PATH,
                Some("organization.manage"),
                &["command-key-1", "command-key-1"],
                BODY,
            ),
        )
        .await;
        assert_eq!(duplicate_key.0, 422);
        let no_permission = http(
            addr,
            raw_request("acme.example.test", PATH, None, &["command-key-1"], BODY),
        )
        .await;
        assert_eq!(no_permission.0, 403);
        assert_eq!(no_permission.1["error"]["code"], "COMPANY_AUTHORITY_REQUIRED");
        let with_query = http(
            addr,
            raw_request(
                "acme.example.test",
                &format!("{PATH}?refresh=1"),
                Some("organization.manage"),
                &["command-key-1"],
                BODY,
            ),
        )
        .await;
        assert_eq!(with_query.0, 422);
        let bad_json = http(
            addr,
            raw_request(
                "acme.example.test",
                PATH,
                Some("organization.manage"),
                &["command-key-1"],
                "{not-json",
            ),
        )
        .await;
        assert_eq!(bad_json.0, 422);
        stop(server).await;

        for (outcome, status, code) in [
            (
                SaveOutcome { authority: false, ..ok_outcome() },
                403,
                "COMPANY_AUTHORITY_REQUIRED",
            ),
            (
                SaveOutcome { selector_invalid: true, ..ok_outcome() },
                422,
                "EXCEPTION_SELECTOR_REQUIRED",
            ),
            (
                SaveOutcome { inactive_position: Some("pos-1".into()), ..ok_outcome() },
                422,
                "POSITION_INVALID",
            ),
            (
                SaveOutcome { supervisor_required: true, ..ok_outcome() },
                422,
                "SUPERVISOR_REQUIRED",
            ),
            (
                SaveOutcome { guard_ok: false, ..ok_outcome() },
                409,
                "SPENDING_TEMPLATE_CHANGED",
            ),
        ] {
            let (addr, server) = spawn(router_with(outcome)).await;
            let (actual, body) = http(addr, request("acme.example.test", Some("command-key-1"))).await;
            assert_eq!(actual, status);
            assert_eq!(body["error"]["code"], code);
            stop(server).await;
        }
    }

    #[tokio::test]
    async fn exact_replay_returns_the_stored_result_with_200() {
        let replayed = SaveOutcome {
            replay: Some(("acme-co".into(), 7)),
            ..ok_outcome()
        };
        let (addr, server) = spawn(router_with(replayed)).await;
        let (status, body) = http(addr, request("acme.example.test", Some("command-key-1"))).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["id"], "acme-co");
        assert_eq!(body["data"]["version"], 7);
        stop(server).await;
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let store: Arc<dyn SpendingStore> = Arc::new(Stub { outcome: ok_outcome() });
        let target = LaneTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
        };
        match router_with_stores(Vec::new()) {
            Err(error) => assert_eq!(error.code, "ORGANIZATION_SPENDING_TEMPLATE_CONFIG_INVALID"),
            Ok(_) => panic!("empty targets must fail configuration"),
        }
        assert!(
            router_with_stores(vec![(target.clone(), store.clone()), (target.clone(), store.clone())])
                .is_err()
        );
        assert!(router_with_stores(vec![(
            LaneTarget { holding_slug: "Acme".into(), ..target.clone() },
            store.clone(),
        )])
        .is_err());
        assert!(router_with_stores(vec![(
            LaneTarget { host: String::new(), ..target },
            store,
        )])
        .is_err());
    }
}
