//! Owner-local axum ingress for `GET .../people/access[/tree|/entries|/
//! objects/{id}|/compare]`. Subpath dispatch, the `{data: ...}` envelope and
//! `Cache-Control` mirror the retired Next route; the pure projections live
//! in `domain`, the assembled data is a composition port, and the
//! `management` subpath stays with the native user-management service
//! (`GET .../iam/user-management`, identity-access owner, already mounted):
//! the gateway rewrite `/people/access/management=/iam/user-management`
//! owns that alias after cutover, so this router deliberately does not
//! serve it and unmatched subpaths keep the retained 404 answer.

use super::application::PeopleAccessDataPort;
use super::domain::{
    AccessActor, AccessData, AccessTarget, access_comparison, access_detail, access_entries,
    access_metadata, configuration_invalid, forbidden, invalid, not_found, resource_not_found,
    valid_id, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_SCOPE_KIND: HeaderName = HeaderName::from_static("x-erpx-context-scope-kind");
const CONTEXT_SCOPE_NODE: HeaderName = HeaderName::from_static("x-erpx-context-scope-node");

/// Everything the owner needs to serve people-access: the data assembly
/// port. Composition also injects [`PgPeopleAccessPeopleRead`] into that
/// assembly for the People-owned rows.
pub struct AccessPorts {
    pub data: Arc<dyn PeopleAccessDataPort>,
}

struct AppState {
    targets: BTreeMap<(String, String), Arc<AccessPorts>>,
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
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid("VALIDATION_FAILED", "Duplicate header."));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| invalid("VALIDATION_FAILED", "Invalid header."))
        })
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique(headers, name)?
        .filter(|v| valid_id(v))
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Missing context header."))?;
    Ok(value.to_owned())
}

fn actor(headers: &HeaderMap) -> Result<AccessActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let scope_kind = unique(headers, CONTEXT_SCOPE_KIND)?
        .filter(|v| matches!(*v, "holding" | "branch" | "department" | "team"))
        .unwrap_or("holding")
        .to_owned();
    let scope_node_id = unique(headers, CONTEXT_SCOPE_NODE)?
        .filter(|v| valid_id(v))
        .map(str::to_owned);
    Ok(AccessActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        scope_kind,
        scope_node_id,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (AccessTarget, Arc<AccessPorts>)>,
) -> Result<BTreeMap<(String, String), Arc<AccessPorts>>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), ports)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn finish(
    targets: BTreeMap<(String, String), Arc<AccessPorts>>,
    include_base: bool,
) -> Router {
    let mut router = Router::new();
    if include_base {
        router = router.route(
            "/api/v1/holdings/{holding_slug}/people/access",
            get(metadata),
        );
    }
    router
        .route(
            "/api/v1/holdings/{holding_slug}/people/access/tree",
            get(metadata),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/access/entries",
            get(entries),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/access/objects/{id}",
            get(detail),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/access/compare",
            get(compare),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/access/{*path}",
            get(unknown),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its data assembly port.
pub fn router(targets: Vec<(AccessTarget, Arc<AccessPorts>)>) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?, true))
}

/// Subpath-only variant for composition merges where another mounted
/// router owns the exact base `GET .../people/access` (the organization
/// access projection in PDA): merging [`router`] there would duplicate
/// the base route and panic. This variant registers only `tree`,
/// `entries`, `objects/{id}`, `compare` and the retained 404 catch-all,
/// which axum keeps disjoint from the exact base route.
pub fn router_without_base(
    targets: Vec<(AccessTarget, Arc<AccessPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?, false))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(AccessTarget, Arc<AccessPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a Arc<AccessPorts>, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(not_found)
}

fn ok(data: Value) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": data}))).into_response();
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

fn decode_query_component(value: &str) -> String {
    let spaced = value.replace('+', " ");
    let bytes = spaced.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `URLSearchParams` parity: percent-decoded keys/values, bare keys map to
/// an empty value, repeated keys keep every value (`getAll` for compare).
fn params(query: Option<&str>) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let Some(query) = query {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            out.entry(decode_query_component(key))
                .or_default()
                .push(decode_query_component(value));
        }
    }
    out
}

async fn with_data(
    state: &AppState,
    headers: &HeaderMap,
    slug: &str,
    run: impl FnOnce(&AccessData) -> Result<Value, BusinessError>,
) -> Result<Value, BusinessError> {
    let ports = ports_for(state, headers, slug)?;
    let who = actor(headers)?;
    if !who.has("iam.read") {
        return Err(forbidden());
    }
    let data = ports.data.data(&who).await?;
    run(&data)
}

async fn metadata(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = with_data(&state, &headers, &slug, |data| Ok(access_metadata(data))).await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn entries(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = params(request.uri().query());
    let node = query
        .get("node")
        .and_then(|v| v.first())
        .map(String::as_str);
    let q = query
        .get("q")
        .and_then(|v| v.first())
        .map(String::as_str)
        .unwrap_or("");
    let cursor = query
        .get("cursor")
        .and_then(|v| v.first())
        .map(String::as_str);
    let (node, q, cursor) = (
        node.map(str::to_owned),
        q.to_owned(),
        cursor.map(str::to_owned),
    );
    let result = with_data(&state, &headers, &slug, |data| {
        access_entries(data, node.as_deref(), &q, cursor.as_deref())
    })
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn detail(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = with_data(&state, &headers, &slug, |data| access_detail(data, &id)).await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

/// Retained catch-all answer for every subpath this owner does not serve
/// (including `management`, which the gateway rewrite sends to the native
/// user-management route instead).
async fn unknown() -> Response {
    error_response(resource_not_found())
}

async fn compare(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let ids = params(request.uri().query())
        .get("assignment")
        .cloned()
        .unwrap_or_default();
    let result = with_data(&state, &headers, &slug, |data| {
        access_comparison(data, &ids)
    })
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::AccessFuture;
    use super::super::domain::unavailable;
    use super::super::postgres::PgPeopleAccessPeopleRead;
    use super::*;

    struct FakeData;
    impl PeopleAccessDataPort for FakeData {
        fn data<'a>(&'a self, actor: &'a AccessActor) -> AccessFuture<'a, AccessData> {
            let data = AccessData {
                tree: vec![json!({"id":"root","parentId":null,"kind":"company"})],
                entries: vec![
                    json!({"id":"person:p-1","kind":"person","label":"Ada","userId":"u-1","personId":"p-1","nodes":["root"]}),
                ],
                assignments: vec![json!({"id":"as-1","user_id":"u-1","person_id":"p-1"})],
                root: "root".into(),
                full_directory: false,
                scope_kind: actor.scope_kind.clone(),
                scope_node_id: actor.scope_node_id.clone(),
                actor_user_id: actor.user_id.clone(),
                permissions: actor.permissions.clone(),
                overview: json!({"decisions":[],"catalog":[],"roles":[],"grantablePermissions":[],"groups":[],"mappings":[]}),
                identities: vec![],
                snapshots: vec![],
            };
            Box::pin(async move { Ok(data) })
        }
    }

    struct DownData;
    impl PeopleAccessDataPort for DownData {
        fn data<'a>(&'a self, _: &'a AccessActor) -> AccessFuture<'a, AccessData> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    fn ports(down: bool) -> Arc<AccessPorts> {
        Arc::new(AccessPorts {
            data: if down {
                Arc::new(DownData)
            } else {
                Arc::new(FakeData)
            },
        })
    }

    fn target() -> AccessTarget {
        AccessTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let code = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (code, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    async fn serve(ports: Arc<AccessPorts>, raw: String) -> (u16, Value) {
        let router = router_with_ports(vec![(target(), ports)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let result = http(addr, raw).await;
        server.abort();
        result
    }

    fn request(path: &str, permissions: &str) -> String {
        format!(
            "GET {path} HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-9\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: {permissions}\r\nConnection: close\r\n\r\n"
        )
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports(false))]).is_ok());
        assert!(
            router_with_ports(vec![(target(), ports(false)), (target(), ports(false))]).is_err()
        );
        let _ = PgPeopleAccessPeopleRead::new;
    }

    #[tokio::test]
    async fn subpaths_dispatch_and_gate_on_iam_read() {
        let base = "/api/v1/holdings/acme/people/access";
        let (code, body) = serve(ports(false), request(base, "iam.read")).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["root"], json!("root"));

        let (code, body) = serve(
            ports(false),
            request(&format!("{base}/entries"), "iam.read"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["total"], json!(1));

        let (code, _) = serve(
            ports(false),
            request(&format!("{base}/objects/person:p-1"), "iam.read"),
        )
        .await;
        assert_eq!(code, 200);

        let (code, body) = serve(
            ports(false),
            request(&format!("{base}/compare"), "iam.read"),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("COMPARISON_LIMIT"));

        let (code, _) = serve(ports(false), request(base, "people.read")).await;
        assert_eq!(code, 403);

        let (code, _) = serve(ports(true), request(base, "iam.read")).await;
        assert_eq!(code, 503);
    }

    #[tokio::test]
    async fn tree_compare_success_and_missing_object_follow_the_retained_route() {
        let base = "/api/v1/holdings/acme/people/access";
        let (code, body) = serve(ports(false), request(&format!("{base}/tree"), "iam.read")).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["root"], json!("root"));
        assert_eq!(body["data"]["currentUserId"], json!("u-9"));

        let (code, body) = serve(
            ports(false),
            request(&format!("{base}/compare?assignment=as-1"), "iam.read"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["assignments"][0]["id"], json!("as-1"));

        let (code, body) = serve(
            ports(false),
            request(&format!("{base}/objects/person:gone"), "iam.read"),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(body["error"]["code"], json!("ACCESS_OBJECT_NOT_FOUND"));

        // Percent-encoded search terms decode like `URLSearchParams`.
        let (code, body) = serve(
            ports(false),
            request(&format!("{base}/entries?q=%41da"), "iam.read"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["total"], json!(1));
    }

    #[tokio::test]
    async fn unserved_subpaths_keep_the_retained_not_found_answer() {
        let base = "/api/v1/holdings/acme/people/access";
        for suffix in ["/foo", "/objects", "/objects/a/b", "/management"] {
            let (code, body) = serve(
                ports(false),
                request(&format!("{base}{suffix}"), "iam.read"),
            )
            .await;
            assert_eq!(code, 404, "{suffix}");
            assert_eq!(body["error"]["code"], json!("NOT_FOUND"), "{suffix}");
            assert_eq!(
                body["error"]["message"],
                json!("People access resource not found."),
                "{suffix}"
            );
        }
        // The wildcard must not shadow the exact object route.
        let (code, _) = serve(
            ports(false),
            request(&format!("{base}/objects/person:p-1"), "iam.read"),
        )
        .await;
        assert_eq!(code, 200);
    }

    #[tokio::test]
    async fn subpath_router_serves_subpaths_without_the_base_route() {
        // Merge contract: PDA keeps the organization router on the exact
        // base path, so this variant must not register it (axum would
        // panic on the duplicate merge) while subpaths keep working.
        let router = router_without_base(vec![(target(), ports(false))]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let base = "/api/v1/holdings/acme/people/access";
        let (code, _) = http(addr, request(base, "iam.read")).await;
        assert_eq!(code, 404);
        let (code, body) = http(addr, request(&format!("{base}/tree"), "iam.read")).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["root"], json!("root"));
        server.abort();
    }

    #[test]
    fn full_router_panics_over_an_owned_base_but_subpath_router_merges() {
        // PDA already mounts the organization access router on the exact
        // base path; axum merge panics on the duplicate registration.
        let base_owner = || {
            Router::new()
                .route(
                    "/api/v1/holdings/{holding_slug}/people/access",
                    get(unknown),
                )
                .with_state(Arc::new(AppState {
                    targets: BTreeMap::new(),
                }))
        };
        let full = std::panic::AssertUnwindSafe(|| {
            router(vec![(target(), ports(false))]).unwrap().merge(base_owner())
        });
        assert!(std::panic::catch_unwind(full).is_err());
        let subpaths = router_without_base(vec![(target(), ports(false))])
            .unwrap()
            .merge(base_owner());
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| subpaths)).is_ok());
    }

    #[test]
    fn query_params_decode_like_url_search_params() {
        let parsed = params(Some(
            "node=root&q=a+b%20c&assignment=as-1&assignment=as-2&bare",
        ));
        assert_eq!(parsed["node"], vec!["root"]);
        assert_eq!(parsed["q"], vec!["a b c"]);
        assert_eq!(parsed["assignment"], vec!["as-1", "as-2"]);
        assert_eq!(parsed["bare"], vec![""]);
    }
}
