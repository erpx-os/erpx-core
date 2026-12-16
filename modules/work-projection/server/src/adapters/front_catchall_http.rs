//! Native HTTP ingress for
//! `GET|POST|PUT /api/v1/front/{holdingSlug}/{companySlug}/{app}/{...path}`.
//!
//! Transport only: exact registered Host targets (each with its public
//! origin for the retained `assertOrigin` guard), bounded bodies, header
//! extraction, and the `{data}` / `{error}` envelopes with
//! `Cache-Control: private, no-store` and `canonicalDestinationLinks`
//! decoration on JSON replies. Dispatch, guards and reply pins live in
//! `application/front_catchall.rs`; every owner leg is a composition port
//! behind `FrontCatchAllBackend`. Unknown hosts fail closed with the
//! route's plain 404.

use crate::application::front_catchall::{
    handle_front_get, handle_front_post, handle_front_put, FrontCatchAllBackend,
    FrontCatchAllRequest, FrontCatchAllResponse, FrontHeaderFacts,
};
use crate::domain::destination_links::canonical_destination_links;
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes, header, routing::get, routing::post, routing::put, serde_json, HeaderMap,
    HeaderName, HeaderValue, IntoResponse, Json, Request, Response, Router, State, StatusCode,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Request-body ceiling at this ingress. Quick-access keeps its retained
/// 8 KB bound inside the application; attachment uploads stay under the
/// files owner's declared-size bound, enforced by its port.
const BODY_LIMIT: usize = 16 * 1024 * 1024;

/// One registered Front host target: exact Host, its public origin, and
/// the composition backend for that holding deployment.
pub struct FrontCatchAllTarget {
    pub host: String,
    pub origin: String,
    pub backend: Arc<dyn FrontCatchAllBackend>,
}

struct FrontCatchAllState {
    targets: BTreeMap<String, FrontCatchAllTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FRONT_CATCHALL_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Front Host targets.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn status(kind: FailureKind, code: &str) -> StatusCode {
    // Codes the retained handlers emitted with their own HTTP status.
    match code {
        "INTERNAL_ERROR" => return StatusCode::INTERNAL_SERVER_ERROR,
        "BODY_TOO_LARGE" | "REQUEST_TOO_LARGE" | "INPUT_TOO_LARGE" => {
            return StatusCode::PAYLOAD_TOO_LARGE;
        }
        _ => {}
    }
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
        status(error.kind, &error.code),
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}

fn duplicate_header() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Duplicate header.")
}

fn unique_header<'a>(
    headers: &'a HeaderMap,
    name: HeaderName,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(duplicate_header());
    }
    first
        .map(|value| value.to_str().map_err(|_| duplicate_header()))
        .transpose()
}

fn registered_origin_ok(origin: &str, host: &str) -> bool {
    if host.is_empty()
        || host
            .bytes()
            .any(|byte| matches!(byte, b'/' | b':' | b' ' | b'?' | b'#' | b'@'))
    {
        return false;
    }
    let Some(rest) = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
    else {
        return false;
    };
    if rest == host {
        return true;
    }
    rest.strip_prefix(host).is_some_and(|port| {
        port.len() > 1
            && port.starts_with(':')
            && port[1..].bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn header_facts(headers: &HeaderMap) -> Result<FrontHeaderFacts, BusinessError> {
    Ok(FrontHeaderFacts {
        host: unique_header(headers, header::HOST)?.map(str::to_owned),
        origin: unique_header(headers, header::ORIGIN)?.map(str::to_owned),
        cookie: unique_header(headers, header::COOKIE)?.map(str::to_owned),
        idempotency_key: unique_header(headers, HeaderName::from_static("idempotency-key"))?
            .map(str::to_owned),
        front_company: unique_header(headers, HeaderName::from_static("x-erpx-front-company"))?
            .map(str::to_owned),
        front_location: unique_header(headers, HeaderName::from_static("x-erpx-front-location"))?
            .map(str::to_owned),
        handover_version: unique_header(
            headers,
            HeaderName::from_static("x-erpx-handover-version"),
        )?
        .map(str::to_owned),
        content_type: unique_header(headers, header::CONTENT_TYPE)?.map(str::to_owned),
    })
}

fn render(response: FrontCatchAllResponse) -> Response {
    match response {
        FrontCatchAllResponse::Json(mut data) => {
            canonical_destination_links(&mut data);
            let mut reply =
                (StatusCode::OK, Json(serde_json::json!({"data": data}))).into_response();
            reply.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            reply
        }
        FrontCatchAllResponse::Raw(raw) => {
            let status =
                StatusCode::from_u16(raw.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            let mut reply = Response::new(
                erpx_platform_runtime_server::public::http_support::body::Body::from(raw.body),
            );
            *reply.status_mut() = status;
            let mut has_cache = false;
            for (name, value) in &raw.headers {
                if let (Ok(name), Ok(value)) = (
                    HeaderName::from_bytes(name.as_bytes()),
                    HeaderValue::from_str(value),
                ) {
                    if name == header::CACHE_CONTROL {
                        has_cache = true;
                    }
                    reply.headers_mut().insert(name, value);
                }
            }
            if !has_cache {
                reply.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("private, no-store"),
                );
            }
            reply
        }
    }
}

async fn dispatch(state: &FrontCatchAllState, request: Request, method: FrontMethod) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let facts = header_facts(&headers)?;
        let host = facts
            .host
            .clone()
            .filter(|value| !value.is_empty())
            .ok_or_else(not_found)?;
        let target = state.targets.get(&host).ok_or_else(not_found)?;
        let uri = request.uri();
        let segments = front_segments(uri.path())?;
        let query = parse_query(uri.query().unwrap_or_default());
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| BusinessError::invalid("REQUEST_TOO_LARGE", "This request is too large."))?
            .to_vec();
        let invocation = FrontCatchAllRequest {
            holding_slug: segments[0].clone(),
            company_slug: segments[1].clone(),
            app_raw: segments[2].clone(),
            segments: segments[3..].to_vec(),
            query,
            headers: facts,
            origin_target: target.origin.clone(),
            body,
        };
        match method {
            FrontMethod::Get => handle_front_get(target.backend.as_ref(), &invocation).await,
            FrontMethod::Post => handle_front_post(target.backend.as_ref(), &invocation).await,
            FrontMethod::Put => handle_front_put(target.backend.as_ref(), &invocation).await,
        }
    }
    .await;
    match result {
        Ok(response) => render(response),
        Err(error) => error_response(error),
    }
}

#[derive(Clone, Copy)]
enum FrontMethod {
    Get,
    Post,
    Put,
}

async fn front_get(State(state): State<Arc<FrontCatchAllState>>, request: Request) -> Response {
    dispatch(&state, request, FrontMethod::Get).await
}

async fn front_post(State(state): State<Arc<FrontCatchAllState>>, request: Request) -> Response {
    dispatch(&state, request, FrontMethod::Post).await
}

async fn front_put(State(state): State<Arc<FrontCatchAllState>>, request: Request) -> Response {
    dispatch(&state, request, FrontMethod::Put).await
}

/// Build the Front catch-all router over exact distinct Host targets.
/// The `{*tail}` capture is parsed by `front_segments`; fewer than the
/// three route params is the retained plain 404.
pub fn front_catch_all_router(targets: Vec<FrontCatchAllTarget>) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if !registered_origin_ok(&target.origin, &target.host)
            || map.insert(target.host.clone(), target).is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if map.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/front/{*tail}",
            get(front_get).post(front_post).put(front_put),
        )
        .with_state(Arc::new(FrontCatchAllState { targets: map })))
}

/// Split `/api/v1/front/{holding}/{company}/{app}/{...path}` into decoded
/// segments. A single trailing slash (empty final segment) collapses to
/// the empty catch-all path, matching `[[...path]]` optionality; interior
/// empty segments are preserved for the classifier to refuse.
fn front_segments(path: &str) -> Result<Vec<String>, BusinessError> {
    let Some(tail) = path.strip_prefix("/api/v1/front/") else {
        return Err(not_found());
    };
    let mut segments: Vec<String> = tail
        .split('/')
        .map(|part| percent_decode(part, false))
        .collect();
    if segments.last().is_some_and(|s| s.is_empty()) && segments.len() > 3 {
        // Drop exactly one trailing empty (the trailing-slash form), but
        // keep `.../pms/` (3 params + empty) collapsing to the same.
        segments.pop();
    }
    if segments.len() < 3 {
        return Err(not_found());
    }
    Ok(segments)
}

fn parse_query(query: &str) -> Vec<(String, String)> {
    if query.is_empty() {
        return Vec::new();
    }
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (percent_decode(key, true), percent_decode(value, true)),
            None => (percent_decode(pair, true), String::new()),
        })
        .collect()
}

/// Percent-decode one segment (`+` is a space only in query strings).
/// Malformed escapes stay literal.
fn percent_decode(value: &str, plus_as_space: bool) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len()
                && (bytes[index + 1] as char).is_ascii_hexdigit()
                && (bytes[index + 2] as char).is_ascii_hexdigit() =>
            {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                    .expect("hex digits are ASCII");
                out.push(u8::from_str_radix(hex, 16).expect("checked hex"));
                index += 3;
            }
            b'+' if plus_as_space => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::front_catchall::{
        FrontActorFacts, FrontBrandFacts, FrontCatchAllFuture, FrontHeaderFacts as Facts,
        FrontRoleStateFacts,
    };
    use serde_json::json;

    struct Fake;

    impl FrontCatchAllBackend for Fake {
        fn brand<'a>(
            &'a self,
            _holding: &'a str,
            company: &'a str,
            _headers: &'a Facts,
        ) -> FrontCatchAllFuture<'a, Option<FrontBrandFacts>> {
            let found = (company == "beta").then(|| FrontBrandFacts {
                company_id: "co-1".into(),
            });
            Box::pin(async move { Ok(found) })
        }

        fn ensure_role_state<'a>(
            &'a self,
            _request: crate::application::front_catchall::FrontEnsureRoleRequest<'a>,
        ) -> FrontCatchAllFuture<'a, FrontRoleStateFacts> {
            Box::pin(async move {
                Ok(FrontRoleStateFacts {
                    access_user_id: "user-1".into(),
                    access_session_id: "sess-1".into(),
                    access_expires_at: Some(99),
                    options: Vec::new(),
                    selection_revision: Some(3),
                    selection_assignment_id: Some("asg-1".into()),
                    selection_assignment_version: Some(7),
                    selected_assignment_id: Some("asg-1".into()),
                    selected_assignment_version: Some(7),
                })
            })
        }

        fn work_context<'a>(
            &'a self,
            _request: crate::application::front_catchall::FrontWorkContextRequest<'a>,
        ) -> FrontCatchAllFuture<'a, FrontActorFacts> {
            Box::pin(async move {
                Ok(FrontActorFacts {
                    user_id: "user-1".into(),
                    session_id: "sess-1".into(),
                    holding_id: "h-1".into(),
                    holding_slug: "acme".into(),
                    company_id: "co-1".into(),
                    branch_id: None,
                    department_id: None,
                    assignment_id: Some("asg-1".into()),
                    role: "frontdesk".into(),
                    authority: json!({"revision": 1}),
                    iam: json!({"permissions": ["pms.read"]}),
                })
            })
        }

        fn money_context<'a>(
            &'a self,
            _actor: &'a FrontActorFacts,
            _headers: &'a FrontHeaderFacts,
        ) -> FrontCatchAllFuture<'a, serde_json::Value> {
            Box::pin(async move { Ok(json!({"currency": "THB"})) })
        }
    }

    fn router() -> Router {
        front_catch_all_router(vec![FrontCatchAllTarget {
            host: "acme.example.test".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Fake),
        }])
        .unwrap()
    }

    async fn exchange(
        addr: std::net::SocketAddr,
        request: String,
    ) -> (u16, String, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_lowercase();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            head,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    #[tokio::test]
    async fn router_serves_catch_all_and_fails_closed() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router()).await;
        });

        let roles = exchange(
            addr,
            "GET /api/v1/front/acme/beta/pms/roles HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        assert_eq!(roles.0, 200);
        assert!(roles.1.contains("cache-control: private, no-store"));
        assert_eq!(roles.2["data"]["companyId"], "co-1");
        assert_eq!(roles.2["data"]["valid"], true);

        let money = exchange(
            addr,
            "GET /api/v1/front/acme/beta/pos/money HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        assert_eq!(money.0, 200);
        assert_eq!(money.2["data"]["canConfirmRate"], false);

        let unknown_host = exchange(
            addr,
            "GET /api/v1/front/acme/beta/pms/roles HTTP/1.1\r\nHost: other.example.test\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        assert_eq!(unknown_host.0, 404);
        assert_eq!(unknown_host.2["error"]["code"], "NOT_FOUND");

        let forbidden = exchange(
            addr,
            "GET /api/v1/front/acme/beta/pms/admin/tools HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        assert_eq!(forbidden.0, 403);
        assert_eq!(forbidden.2["error"]["code"], "FRONT_ROUTE_FORBIDDEN");

        let bad_origin = exchange(
            addr,
            "POST /api/v1/front/acme/beta/pms/roles HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                .to_owned(),
        )
        .await;
        assert_eq!(bad_origin.0, 403);
        assert_eq!(bad_origin.2["error"]["code"], "ORIGIN_FORBIDDEN");

        let put_gate = exchange(
            addr,
            "PUT /api/v1/front/acme/beta/pos/uploads/u1 HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned(),
        )
        .await;
        assert_eq!(put_gate.0, 404);
        assert_eq!(put_gate.2["error"]["message"], "Hotel upload not found.");
    }

    #[test]
    fn segment_parsing_decodes_and_collapses_trailing_slash() {
        assert_eq!(
            front_segments("/api/v1/front/acme/beta%20co/pms/money").unwrap(),
            ["acme", "beta co", "pms", "money"]
        );
        assert_eq!(
            front_segments("/api/v1/front/acme/beta/pms/").unwrap(),
            ["acme", "beta", "pms"]
        );
        assert_eq!(
            front_segments("/api/v1/front/acme/beta/pms").unwrap(),
            ["acme", "beta", "pms"]
        );
        assert!(front_segments("/api/v1/front/acme/beta").is_err());
        assert!(front_segments("/api/v1/other/acme/beta/pms").is_err());
        assert_eq!(
            parse_query("a=1&a=2&b=hello+world&c"),
            vec![
                ("a".to_owned(), "1".to_owned()),
                ("a".to_owned(), "2".to_owned()),
                ("b".to_owned(), "hello world".to_owned()),
                ("c".to_owned(), String::new()),
            ]
        );
    }

    #[test]
    fn target_validation_rejects_wildcards_and_duplicates() {
        assert!(front_catch_all_router(vec![]).is_err());
        assert!(front_catch_all_router(vec![FrontCatchAllTarget {
            host: "acme.example.test".into(),
            origin: "https://other.example.test".into(),
            backend: Arc::new(Fake),
        }])
        .is_err());
        assert!(front_catch_all_router(vec![
            FrontCatchAllTarget {
                host: "acme.example.test".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(Fake),
            },
            FrontCatchAllTarget {
                host: "acme.example.test".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(Fake),
            },
        ])
        .is_err());
    }
}
