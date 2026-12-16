//! Owner-local axum ingress for `GET .../people/hr-settings`. Query zod
//! bounds, the one-branch refinement, the `{data: ...}` envelope and
//! `Cache-Control` mirror the retained Next route; branch payload assembly
//! is a composition port (see `application`).

use super::application::HrSettingsDataPort;
use super::domain::{
    HrActor, HrQuery, HrTarget, configuration_invalid, full_company, invalid_hr_setting, not_found,
    parse_query, require_permissions, valid_id, valid_slug, visible_topics,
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
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

/// Everything the owner needs to serve HR settings: the branch assembly
/// port. Composition injects [`super::postgres::PgHrRepository`] into that
/// assembly for the People-owned rows.
pub struct HrPorts {
    pub data: Arc<dyn HrSettingsDataPort>,
}

struct AppState {
    targets: BTreeMap<(String, String), Arc<HrPorts>>,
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
        return Err(invalid_hr_setting());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_hr_setting()))
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique(headers, name)?
        .filter(|v| valid_id(v))
        .ok_or_else(invalid_hr_setting)?;
    Ok(value.to_owned())
}

fn actor(headers: &HeaderMap) -> Result<HrActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(HrActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        branch_id: unique(headers, WORKSPACE_BRANCH)?
            .filter(|value| valid_id(value))
            .map(str::to_owned),
        department_id: unique(headers, WORKSPACE_DEPARTMENT)?
            .filter(|value| valid_id(value))
            .map(str::to_owned),
    })
}

fn configure(
    entries: impl IntoIterator<Item = (HrTarget, Arc<HrPorts>)>,
) -> Result<BTreeMap<(String, String), Arc<HrPorts>>, BusinessError> {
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

fn finish(targets: BTreeMap<(String, String), Arc<HrPorts>>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/hr-settings",
            get(data),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its branch assembly port.
pub fn router(targets: Vec<(HrTarget, Arc<HrPorts>)>) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(targets: Vec<(HrTarget, Arc<HrPorts>)>) -> Result<Router, BusinessError> {
    router(targets)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a Arc<HrPorts>, BusinessError> {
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

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |at: usize| -> Option<u8> {
                    let digit = |byte: u8| -> Option<u8> {
                        match byte {
                            b'0'..=b'9' => Some(byte - b'0'),
                            b'a'..=b'f' => Some(byte - b'a' + 10),
                            b'A'..=b'F' => Some(byte - b'A' + 10),
                            _ => None,
                        }
                    };
                    Some(digit(bytes[at])? * 16 + digit(bytes[at + 1])?)
                };
                match hex(index + 1) {
                    Some(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    None => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Retained `Object.fromEntries(searchParams)`: percent-decoded, a bare
/// key yields `""`, and the last occurrence of a repeated key wins.
fn params(query: Option<&str>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(query) = query {
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            out.insert(percent_decode(key), percent_decode(value));
        }
    }
    out
}

async fn data(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let ports = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let query = parse_query(&params(query.as_deref()))?;
        // Retained application gates (`application/people-hr-settings.ts`):
        // topics read Company-scope only; each branch names its
        // permissions before any port runs.
        match &query {
            HrQuery::Topics => {
                full_company(&who)?;
                return Ok(json!({"topics": visible_topics(&who)}));
            }
            HrQuery::Topic(topic) => {
                full_company(&who)?;
                if matches!(topic.as_str(), "levels" | "templates" | "lifecycle") {
                    require_permissions(&who, &["people.manage", "organization.manage"])?;
                }
            }
            HrQuery::Editor | HrQuery::Engagement(_) | HrQuery::Impact(_) => {
                require_permissions(&who, &["people.manage"])?;
            }
            HrQuery::Position(_) => {
                require_permissions(&who, &["people.manage", "organization.manage"])?;
            }
        }
        ports.data.data(&who, &query).await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::{HrFuture, HrSettingsDataPort};
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        seen: Arc<Mutex<Vec<HrQuery>>>,
    }

    impl HrSettingsDataPort for Recorder {
        fn data<'a>(&'a self, _: &'a HrActor, query: &'a HrQuery) -> HrFuture<'a, Value> {
            let seen = self.seen.clone();
            let query = query.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(query);
                Ok(json!({"topics": ["leave"]}))
            })
        }
    }

    struct Down;

    impl HrSettingsDataPort for Down {
        fn data<'a>(&'a self, _: &'a HrActor, _: &'a HrQuery) -> HrFuture<'a, Value> {
            Box::pin(async move { Err(super::super::domain::unavailable()) })
        }
    }

    fn target() -> HrTarget {
        HrTarget {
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

    async fn serve(ports: Arc<HrPorts>, raw: String) -> (u16, Value) {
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

    fn request(query: &str) -> String {
        request_with(
            query,
            "people.manage,organization.manage",
            "Connection: close",
        )
    }

    fn request_with(query: &str, permissions: &str, tail: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/people/hr-settings?{query} HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: {permissions}\r\n{tail}\r\n\r\n"
        )
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        let ports = Arc::new(HrPorts {
            data: Arc::new(Recorder::default()),
        });
        assert!(router_with_ports(vec![(target(), ports.clone())]).is_ok());
        assert!(router_with_ports(vec![(target(), ports.clone()), (target(), ports)]).is_err());
        assert!(router_with_ports(vec![]).is_err());
    }

    #[tokio::test]
    async fn branches_dispatch_and_validate_like_the_retained_route() {
        let recorder = Recorder::default();
        let seen = recorder.seen.clone();
        let ports = Arc::new(HrPorts {
            data: Arc::new(recorder),
        });
        for (raw, expected) in [
            ("topic=leave", HrQuery::Topic("leave".into())),
            ("editor=person", HrQuery::Editor),
            ("engagement=e-1", HrQuery::Engagement("e-1".into())),
            ("position=p-1", HrQuery::Position("p-1".into())),
            (
                "impact=e-1%2Ce-2",
                HrQuery::Impact(vec!["e-1".into(), "e-2".into()]),
            ),
        ] {
            let (code, body) = serve(ports.clone(), request(raw)).await;
            assert_eq!(code, 200, "query {raw}");
            assert_eq!(body["data"]["topics"][0], "leave");
            assert_eq!(seen.lock().unwrap().last().unwrap(), &expected);
        }
        // The no-topic list is owner-local: Company scope plus the
        // retained per-topic permission filter, without the port.
        let seen_before = seen.lock().unwrap().len();
        let (code, body) = serve(ports.clone(), request("")).await;
        assert_eq!(code, 200);
        assert_eq!(
            body["data"]["topics"],
            json!(["levels", "templates", "lifecycle"])
        );
        assert_eq!(seen.lock().unwrap().len(), seen_before);

        // Branch-scoped actors cannot read topics at all.
        let scoped = request_with(
            "topic=leave",
            "people.manage,organization.manage",
            "x-erpx-workspace-department: dept-1\r\nConnection: close",
        );
        let (code, body) = serve(ports.clone(), scoped).await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], "COMPANY_SCOPE_REQUIRED");

        // Each branch names its permissions before the port runs.
        for (raw, permissions) in [
            ("topic=levels", "people.manage"),
            ("position=p-1", "people.manage"),
            ("engagement=e-1", "leave.policy.manage"),
            ("editor=person", "organization.manage"),
            ("impact=e-1", "organization.manage"),
        ] {
            let (code, body) = serve(
                ports.clone(),
                request_with(raw, permissions, "Connection: close"),
            )
            .await;
            assert_eq!(code, 403, "query {raw}");
            assert_eq!(body["error"]["code"], "HR_SETTINGS_FORBIDDEN");
        }
        assert_eq!(seen.lock().unwrap().len(), seen_before);

        // Repeated keys: the last wins, as `Object.fromEntries` did.
        let (code, _) = serve(ports.clone(), request("topic=bogus&topic=leave")).await;
        assert_eq!(code, 200);
        assert_eq!(
            seen.lock().unwrap().last().unwrap(),
            &HrQuery::Topic("leave".into())
        );

        for raw in [
            "topic=bogus",
            "topic=leave&engagement=e-1",
            "impact=e-1,,e-2",
        ] {
            let (code, body) = serve(ports.clone(), request(raw)).await;
            assert_eq!(code, 422, "query {raw}");
            assert_eq!(body["error"]["code"], "INVALID_HR_SETTING");
        }
    }

    #[tokio::test]
    async fn unavailable_port_fails_closed() {
        let ports = Arc::new(HrPorts {
            data: Arc::new(Down),
        });
        let (code, body) = serve(ports, request("topic=leave")).await;
        assert_eq!(code, 503);
        assert_eq!(
            body["error"]["code"],
            "PEOPLE_PAYROLL_HR_SETTINGS_UNAVAILABLE"
        );
    }
}
