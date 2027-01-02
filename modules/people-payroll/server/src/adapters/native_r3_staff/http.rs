//! Owner-local axum ingress for the staff-settings branch of
//! `GET .../people/hr-settings`: only `topic=levels` is mounted here (the
//! other five topics stay with `native_r3_people_core`). The retained
//! handler requires `people.manage` + `organization.manage`, answers
//! `{data: {topic, levels, defaults}}` and sends `Cache-Control:
//! private, no-store`; all three are reproduced here.

use super::application::{StaffDefaultsPort, StaffLevelsRead};
use super::domain::{
    StaffActor, StaffTarget, configuration_invalid, forbidden, invalid, not_found, valid_id,
    valid_slug,
};
use super::postgres::PgStaffLevelsRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");

/// Everything the owner needs to serve the levels topic. Composition
/// injects the Pg levels reader and the organization defaults port.
pub struct StaffPorts {
    pub levels: Arc<dyn StaffLevelsRead>,
    pub defaults: Arc<dyn StaffDefaultsPort>,
}

impl StaffPorts {
    pub fn with_pg(pool: DatabasePool, defaults: Arc<dyn StaffDefaultsPort>) -> Arc<Self> {
        Arc::new(Self {
            levels: Arc::new(PgStaffLevelsRead::new(pool)),
            defaults,
        })
    }
}

struct AppState {
    targets: BTreeMap<(String, String), Arc<StaffPorts>>,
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

fn actor(headers: &HeaderMap) -> Result<StaffActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(StaffActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (StaffTarget, Arc<StaffPorts>)>,
) -> Result<BTreeMap<(String, String), Arc<StaffPorts>>, BusinessError> {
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

fn finish(targets: BTreeMap<(String, String), Arc<StaffPorts>>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/hr-settings",
            get(levels_topic),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its levels reader and defaults port.
pub fn router(targets: Vec<(StaffTarget, Arc<StaffPorts>)>) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(StaffTarget, Arc<StaffPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a Arc<StaffPorts>, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(not_found)
}

fn topic(query: Option<&str>) -> Option<String> {
    let query = query?;
    for pair in query.split('&') {
        if let Some((key, value)) = pair.split_once('=')
            && key == "topic" {
            return Some(value.replace('+', " ").replace("%20", " "));
        }
    }
    None
}

async fn levels_topic(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let ports = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        if topic(query.as_deref()).as_deref() != Some("levels") {
            return Err(not_found());
        }
        if !who.has("people.manage") || !who.has("organization.manage") {
            return Err(forbidden());
        }
        let levels = ports.levels.levels(&who.company_id).await?;
        let defaults = ports.defaults.leave_defaults(&who.company_id).await?;
        Ok::<Value, BusinessError>(json!({
            "topic": "levels",
            "levels": levels,
            "defaults": defaults,
        }))
    }
    .await;
    match result {
        Ok(value) => {
            let mut response = (StatusCode::OK, Json(json!({"data": value}))).into_response();
            for (name, val) in [
                (header::CACHE_CONTROL, "private, no-store"),
                (header::REFERRER_POLICY, "no-referrer"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ] {
                response
                    .headers_mut()
                    .insert(name, HeaderValue::from_static(val));
            }
            response
        }
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::StaffFuture;
    use super::super::domain::unavailable;
    use super::*;

    struct FakeLevels;
    impl StaffLevelsRead for FakeLevels {
        fn levels<'a>(&'a self, _: &'a str) -> StaffFuture<'a, Vec<Value>> {
            Box::pin(async move {
                Ok(vec![
                    json!({"id": "lvl-1", "name": "Senior", "rank": 3, "active": 1}),
                ])
            })
        }
    }

    struct FakeDefaults;
    impl StaffDefaultsPort for FakeDefaults {
        fn leave_defaults<'a>(&'a self, _: &'a str) -> StaffFuture<'a, Value> {
            Box::pin(async move { Ok(json!({"annual": 15})) })
        }
    }

    struct DownDefaults;
    impl StaffDefaultsPort for DownDefaults {
        fn leave_defaults<'a>(&'a self, _: &'a str) -> StaffFuture<'a, Value> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    fn ports(down: bool) -> Arc<StaffPorts> {
        Arc::new(StaffPorts {
            levels: Arc::new(FakeLevels),
            defaults: if down {
                Arc::new(DownDefaults)
            } else {
                Arc::new(FakeDefaults)
            },
        })
    }

    fn target() -> StaffTarget {
        StaffTarget {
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

    async fn serve(ports: Arc<StaffPorts>, raw: String) -> (u16, Value) {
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

    fn request(query: &str, permissions: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/people/hr-settings?{query} HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: {permissions}\r\nConnection: close\r\n\r\n"
        )
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports(false))]).is_ok());
        assert!(
            router_with_ports(vec![(target(), ports(false)), (target(), ports(false))]).is_err()
        );
    }

    #[tokio::test]
    async fn levels_topic_gates_and_envelopes() {
        let (code, body) = serve(
            ports(false),
            request("topic=levels", "people.manage,organization.manage"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["topic"], json!("levels"));
        assert_eq!(body["data"]["levels"][0]["name"], json!("Senior"));
        assert_eq!(body["data"]["defaults"]["annual"], json!(15));

        // Other topics belong to native_r3_people_core, not this slice.
        let (code, _) = serve(
            ports(false),
            request("topic=leave", "people.manage,organization.manage"),
        )
        .await;
        assert_eq!(code, 404);

        let (code, _) = serve(ports(false), request("topic=levels", "people.manage")).await;
        assert_eq!(code, 403);

        let (code, _) = serve(
            ports(true),
            request("topic=levels", "people.manage,organization.manage"),
        )
        .await;
        assert_eq!(code, 503);
    }
}
