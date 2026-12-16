//! Owner-local HTTP ingress for the native member-profile view read.
//!
//! Transport facts only: exact registered Host/Holding target, the path
//! user id, and the retained `before`/`beforeId` cursor query (parsed with
//! JavaScript `Number` semantics, exactly as the retained route parses it).
//! The retained GET carries no Origin or Idempotency-Key check, so none is
//! applied here. Normal Account session resolution (`requireWorkContext`),
//! current IAM authority and the foreign owner facts remain composition
//! responsibilities behind [`MemberProfileViewHttpBackend`]. This module
//! never mints a session, actor or Holding scope.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, header, routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type MemberProfileViewHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

pub struct MemberProfileViewHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub user_id: &'a str,
    pub before: Option<i64>,
    pub before_id: Option<&'a str>,
    pub headers: &'a HeaderMap,
}

/// Composition-owned Account/IAM/session and owner-facts adapter. The router
/// never mints a session, actor, Company or permission.
pub trait MemberProfileViewHttpBackend: Send + Sync {
    fn view<'a>(
        &'a self,
        request: MemberProfileViewHttpRequest<'a>,
    ) -> MemberProfileViewHttpFuture<'a>;
}

pub struct MemberProfileViewHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn MemberProfileViewHttpBackend>,
}

struct MemberProfileViewHttpState {
    targets: BTreeMap<(String, String), MemberProfileViewHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ORGANIZATION_MEMBER_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(missing());
    }
    first
        .map(|value| value.to_str().map_err(|_| missing()))
        .transpose()
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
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
    state: &'a MemberProfileViewHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a MemberProfileViewHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// Router is mounted by the composition root after it implements the backend
/// with the normal Account session and current Work context.
pub fn member_profile_view_router(
    targets: Vec<MemberProfileViewHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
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
        .route(
            "/api/v1/holdings/{holding_slug}/profiles/{user_id}",
            get(view_profile),
        )
        .with_state(Arc::new(MemberProfileViewHttpState {
            targets: configured,
        })))
}

async fn view_profile(
    State(state): State<Arc<MemberProfileViewHttpState>>,
    Path((slug, user_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    view_profile_request(state, slug, user_id, request).await
}

async fn view_profile_request(
    state: Arc<MemberProfileViewHttpState>,
    slug: String,
    user_id: String,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let (before, before_id) = parse_view_query(query.as_deref());
        target
            .backend
            .view(MemberProfileViewHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                user_id: &user_id,
                before,
                before_id: before_id.as_deref(),
                headers: &headers,
            })
            .await
            .map(|data| serde_json::json!({"data": data}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

/// Retained cursor parsing: `before` survives only as a safe positive
/// integer `Number`; `beforeId` is the first decoded value, empty included.
fn parse_view_query(query: Option<&str>) -> (Option<i64>, Option<String>) {
    let mut before_raw: Option<String> = None;
    let mut before_id: Option<String> = None;
    if let Some(query) = query {
        for part in query.split('&') {
            if part.is_empty() {
                continue;
            }
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            match form_decode(key).as_str() {
                "before" if before_raw.is_none() => before_raw = Some(form_decode(value)),
                "beforeId" if before_id.is_none() => {
                    before_id = Some(form_decode(value))
                }
                _ => {}
            }
        }
    }
    let before = before_raw
        .filter(|raw| !raw.is_empty())
        .and_then(|raw| js_number(&raw))
        .filter(|value| value.is_finite() && value.fract() == 0.0)
        .filter(|value| *value >= 1.0 && *value <= 9_007_199_254_740_991.0)
        .map(|value| value as i64);
    (before, before_id)
}

fn form_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => out.push(b' '),
            b'%' if index + 2 < bytes.len() => {
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push(high << 4 | low);
                        index += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// JavaScript `Number(string)` for the forms a query value can take: trimmed
/// decimal, `Infinity`, and unsigned radix literals. Anything else is NaN,
/// which the caller's safe-integer filter drops, as the retained route does.
fn js_number(raw: &str) -> Option<f64> {
    let trimmed = raw.trim_matches(|character: char| {
        character == '\u{feff}' || character.is_whitespace()
    });
    if trimmed.is_empty() {
        return Some(0.0);
    }
    if let Some(rest) = radix_digits(trimmed, b'x') {
        return u64::from_str_radix(rest, 16).ok().map(|value| value as f64);
    }
    if let Some(rest) = radix_digits(trimmed, b'o') {
        return u64::from_str_radix(rest, 8).ok().map(|value| value as f64);
    }
    if let Some(rest) = radix_digits(trimmed, b'b') {
        return u64::from_str_radix(rest, 2).ok().map(|value| value as f64);
    }
    match trimmed {
        "Infinity" | "+Infinity" => Some(f64::INFINITY),
        "-Infinity" => Some(f64::NEG_INFINITY),
        _ => trimmed.parse::<f64>().ok(),
    }
}

fn radix_digits<'a>(value: &'a str, marker: u8) -> Option<&'a str> {
    let bytes = value.as_bytes();
    if bytes.len() > 2
        && bytes[0] == b'0'
        && bytes[1].eq_ignore_ascii_case(&marker)
    {
        Some(&value[2..])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::Mutex;

    struct Noop;
    impl MemberProfileViewHttpBackend for Noop {
        fn view<'a>(
            &'a self,
            _: MemberProfileViewHttpRequest<'a>,
        ) -> MemberProfileViewHttpFuture<'a> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend = Arc::new(Noop);
        let target = || MemberProfileViewHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            backend: backend.clone(),
        };
        assert!(member_profile_view_router(vec![target()]).is_ok());
        assert!(member_profile_view_router(vec![target(), target()]).is_err());
        assert!(member_profile_view_router(vec![]).is_err());
        assert!(member_profile_view_router(vec![MemberProfileViewHttpTarget {
            holding_slug: "Acme".into(),
            ..target()
        }])
        .is_err());
    }

    #[test]
    fn cursor_query_matches_retained_route_parsing() {
        assert_eq!(parse_view_query(None), (None, None));
        assert_eq!(parse_view_query(Some("")), (None, None));
        assert_eq!(parse_view_query(Some("before=42")), (Some(42), None));
        assert_eq!(parse_view_query(Some("before=")), (None, None));
        assert_eq!(parse_view_query(Some("before=%20")), (None, None));
        assert_eq!(parse_view_query(Some("before=0")), (None, None));
        assert_eq!(parse_view_query(Some("before=-5")), (None, None));
        assert_eq!(parse_view_query(Some("before=1.5")), (None, None));
        assert_eq!(parse_view_query(Some("before=abc")), (None, None));
        assert_eq!(parse_view_query(Some("before=+42")), (Some(42), None));
        assert_eq!(parse_view_query(Some("before=%2042%20")), (Some(42), None));
        assert_eq!(parse_view_query(Some("before=0x10")), (Some(16), None));
        assert_eq!(
            parse_view_query(Some("before=9007199254740991")),
            (Some(9_007_199_254_740_991), None)
        );
        assert_eq!(parse_view_query(Some("before=9007199254740992")), (None, None));
        assert_eq!(
            parse_view_query(Some("beforeId=p9&before=7")),
            (Some(7), Some("p9".into()))
        );
        assert_eq!(parse_view_query(Some("beforeId=")), (None, Some(String::new())));
        assert_eq!(
            parse_view_query(Some("beforeId=p+1&beforeId=p2")),
            (None, Some("p 1".into()))
        );
        assert_eq!(
            parse_view_query(Some("before=7&before=9")),
            (Some(7), None)
        );
    }

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: bool,
    }
    impl MemberProfileViewHttpBackend for Probe {
        fn view<'a>(
            &'a self,
            request: MemberProfileViewHttpRequest<'a>,
        ) -> MemberProfileViewHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{:?}:{:?}",
                    request.user_id,
                    request.before,
                    request.before_id
                ));
                if self.fail {
                    return Err(BusinessError::new(
                        FailureKind::NotFound,
                        "PROFILE_NOT_FOUND",
                        "This profile is unavailable.",
                    ));
                }
                Ok(serde_json::json!({"userId": request.user_id, "own": true}))
            })
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, serde_json::Value) {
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
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        let parsed = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
        (status, text, parsed)
    }

    #[tokio::test]
    async fn actual_router_serves_view_and_maps_errors() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = member_profile_view_router(vec![MemberProfileViewHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            backend: Arc::new(Probe {
                seen: seen.clone(),
                fail: false,
            }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let (status, text, body) = http(
            addr,
            "GET /api/v1/holdings/acme/profiles/u1?before=42&beforeId=p9 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n".into(),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["userId"], "u1");
        assert_eq!(body["data"]["own"], true);
        assert!(text.to_lowercase().contains("cache-control: private, no-store"));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["u1:Some(42):Some(\"p9\")".to_owned()]
        );
        let (status, _, body) = http(
            addr,
            "GET /api/v1/holdings/acme/profiles/u1 HTTP/1.1\r\nHost: other.example.test\r\nConnection: close\r\n\r\n".into(),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let _ = server.abort();

        let router = member_profile_view_router(vec![MemberProfileViewHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            backend: Arc::new(Probe {
                seen: Arc::new(Mutex::new(Vec::new())),
                fail: true,
            }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let (status, _, body) = http(
            addr,
            "GET /api/v1/holdings/acme/profiles/u1 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n".into(),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "PROFILE_NOT_FOUND");
        assert_eq!(body["error"]["message"], "This profile is unavailable.");
        let _ = server.abort();
    }
}
