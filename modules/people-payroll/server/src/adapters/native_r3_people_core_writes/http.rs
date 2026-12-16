//! Owner-local axum ingress for the native R3 people core writes
//! (Table D D28-D34). Host/Holding targets, Company scope, payload
//! order and error mapping are owned here; PostgreSQL execution lives
//! in `postgres`. There is no TypeScript SQL fallback for these
//! operations.
//!
//! Transport order mirrors the retained handler: host/slug target,
//! context actor, JSON body, Idempotency-Key presence, schema parse,
//! then the application use case (permission gate inside).

use super::application::CoreWrites;
use super::domain::{
    CoreWriteActor, invalid, parse_assign_pay_group, parse_create_compensation,
    parse_create_engagement, parse_create_pay_group, parse_create_person,
    parse_transition_compensation, parse_transition_engagement, valid_id, valid_slug,
    write_unavailable,
};
use super::postgres::PgCoreWrites;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

pub const MAX_BODY: usize = 1_048_576;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_BETA: HeaderName = HeaderName::from_static("x-erpx-context-beta");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoreWritesTarget {
    pub host: String,
    pub holding_slug: String,
}

struct Pair {
    /// `None` only for the unbound test constructor; handlers fail
    /// closed with the write-unavailable error in that shape.
    writer: Option<Arc<dyn CoreWrites>>,
}

struct WritesState {
    targets: BTreeMap<(String, String), Arc<Pair>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_CORE_WRITES_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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

#[derive(serde::Serialize)]
struct WriteResponse {
    data: serde_json::Value,
}

fn configure_pairs(
    entries: impl IntoIterator<Item = (CoreWritesTarget, Arc<Pair>)>,
) -> Result<BTreeMap<(String, String), Arc<Pair>>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pair) in entries {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), pair)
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

fn finish(configured: BTreeMap<(String, String), Arc<Pair>>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/people",
            post(create_person_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/engagements",
            post(create_engagement_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/engagements/{engagement_id}/pay-group",
            post(assign_pay_group_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/engagements/{engagement_id}/transition",
            post(transition_engagement_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/compensation",
            post(create_compensation_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/compensation/{compensation_id}/transition",
            post(transition_compensation_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/pay-groups",
            post(create_pay_group_handler),
        )
        .with_state(Arc::new(WritesState {
            targets: configured,
        }))
}

/// Native router with one Pg owner writer per registered Holding pool.
/// This is the composition mount form.
pub fn router(targets: Vec<(CoreWritesTarget, DatabasePool)>) -> Result<Router, BusinessError> {
    Ok(finish(configure_pairs(targets.into_iter().map(
        |(target, pool)| {
            (
                target,
                Arc::new(Pair {
                    writer: Some(Arc::new(PgCoreWrites::new(pool)) as Arc<dyn CoreWrites>),
                }),
            )
        },
    ))?))
}

/// Writer-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(CoreWritesTarget, Arc<dyn CoreWrites>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure_pairs(targets.into_iter().map(
        |(target, writer)| {
            (
                target,
                Arc::new(Pair {
                    writer: Some(writer),
                }),
            )
        },
    ))?))
}

fn pair(state: &WritesState, headers: &HeaderMap, slug: &str) -> Result<Arc<Pair>, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .cloned()
        .ok_or_else(missing)
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid()),
    }
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned)
        .ok_or_else(invalid)
}

fn actor(headers: &HeaderMap) -> Result<CoreWriteActor, BusinessError> {
    let permissions: Vec<String> = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let role = unique_header(headers, CONTEXT_ROLE)?
        .filter(|value| valid_id(value))
        .unwrap_or_default()
        .to_owned();
    let beta_header = unique_header(headers, CONTEXT_BETA)?;
    let beta = match beta_header {
        Some(value) => value.trim().eq_ignore_ascii_case("true"),
        None => permissions.iter().any(|held| held == "beta"),
    };
    Ok(CoreWriteActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        role,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
        beta,
    })
}

/// Retained handler transport order: actor, JSON body, then the
/// Idempotency-Key presence check (`command(request)`).
fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique_header(headers, KEY_HEADER)?
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
        })
}

async fn json_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid())?;
    serde_json::from_slice(&bytes)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Request body must be valid JSON."))
}

fn respond(result: Result<(StatusCode, serde_json::Value), BusinessError>) -> Response {
    match result {
        Ok((status, data)) => (status, Json(WriteResponse { data })).into_response(),
        Err(error) => error_response(error),
    }
}

async fn create_person_handler(
    State(state): State<Arc<WritesState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?;
        let actor = actor(&headers)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let writer = pair.writer.as_ref().ok_or_else(write_unavailable)?;
        let input = parse_create_person(&body)?;
        Ok::<_, BusinessError>((
            StatusCode::CREATED,
            writer.create_person(&actor, &input, &key).await?,
        ))
    }
    .await;
    respond(result)
}

async fn create_engagement_handler(
    State(state): State<Arc<WritesState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?;
        let actor = actor(&headers)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let writer = pair.writer.as_ref().ok_or_else(write_unavailable)?;
        let input = parse_create_engagement(&body)?;
        Ok::<_, BusinessError>((
            StatusCode::CREATED,
            writer.create_engagement(&actor, &input, &key).await?,
        ))
    }
    .await;
    respond(result)
}

async fn assign_pay_group_handler(
    State(state): State<Arc<WritesState>>,
    Path((slug, engagement_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?;
        let actor = actor(&headers)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let writer = pair.writer.as_ref().ok_or_else(write_unavailable)?;
        let input = parse_assign_pay_group(&body)?;
        Ok::<_, BusinessError>((
            StatusCode::OK,
            writer
                .assign_pay_group(&actor, &engagement_id, &input, &key)
                .await?,
        ))
    }
    .await;
    respond(result)
}

async fn transition_engagement_handler(
    State(state): State<Arc<WritesState>>,
    Path((slug, engagement_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?;
        let actor = actor(&headers)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let writer = pair.writer.as_ref().ok_or_else(write_unavailable)?;
        let input = parse_transition_engagement(&body)?;
        Ok::<_, BusinessError>((
            StatusCode::OK,
            writer
                .transition_engagement(&actor, &engagement_id, &input, &key)
                .await?,
        ))
    }
    .await;
    respond(result)
}

async fn create_compensation_handler(
    State(state): State<Arc<WritesState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?;
        let actor = actor(&headers)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let writer = pair.writer.as_ref().ok_or_else(write_unavailable)?;
        let input = parse_create_compensation(&body)?;
        Ok::<_, BusinessError>((
            StatusCode::CREATED,
            writer.create_compensation(&actor, &input, &key).await?,
        ))
    }
    .await;
    respond(result)
}

async fn transition_compensation_handler(
    State(state): State<Arc<WritesState>>,
    Path((slug, compensation_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?;
        let actor = actor(&headers)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let writer = pair.writer.as_ref().ok_or_else(write_unavailable)?;
        let input = parse_transition_compensation(&body)?;
        Ok::<_, BusinessError>((
            StatusCode::OK,
            writer
                .transition_compensation(&actor, &compensation_id, &input, &key)
                .await?,
        ))
    }
    .await;
    respond(result)
}

async fn create_pay_group_handler(
    State(state): State<Arc<WritesState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?;
        let actor = actor(&headers)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let writer = pair.writer.as_ref().ok_or_else(write_unavailable)?;
        let input = parse_create_pay_group(&body)?;
        Ok::<_, BusinessError>((
            StatusCode::CREATED,
            writer.create_pay_group(&actor, &input, &key).await?,
        ))
    }
    .await;
    respond(result)
}

#[cfg(test)]
mod tests {
    use super::super::application::{CoreWriteFuture, CoreWrites};
    use super::super::domain::*;
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;

    struct Probe {
        fail: Option<BusinessError>,
        seen_beta: std::sync::Mutex<bool>,
    }

    impl Probe {
        fn ok(&self, value: serde_json::Value) -> CoreWriteFuture<'_, serde_json::Value> {
            let fail = self.fail.clone();
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                Ok(value)
            })
        }
    }

    impl CoreWrites for Probe {
        fn create_person<'a>(
            &'a self,
            _a: &'a CoreWriteActor,
            _i: &'a CreatePersonInput,
            _k: &'a str,
        ) -> CoreWriteFuture<'a, serde_json::Value> {
            self.ok(json!({"id":"person-1","legalName":"Jane Doe","status":"active","version":1}))
        }
        fn create_engagement<'a>(
            &'a self,
            _a: &'a CoreWriteActor,
            _i: &'a CreateEngagementInput,
            _k: &'a str,
        ) -> CoreWriteFuture<'a, serde_json::Value> {
            self.ok(json!({"id":"eng-1","personId":"person-1","status":"onboarding","version":1}))
        }
        fn assign_pay_group<'a>(
            &'a self,
            _a: &'a CoreWriteActor,
            e: &'a str,
            _i: &'a AssignPayGroupInput,
            _k: &'a str,
        ) -> CoreWriteFuture<'a, serde_json::Value> {
            let id = e.to_owned();
            let fail = self.fail.clone();
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                Ok(json!({"id": id, "version": 2}))
            })
        }
        fn transition_engagement<'a>(
            &'a self,
            a: &'a CoreWriteActor,
            e: &'a str,
            _i: &'a TransitionEngagementInput,
            _k: &'a str,
        ) -> CoreWriteFuture<'a, serde_json::Value> {
            *self.seen_beta.lock().unwrap() = a.beta;
            let id = e.to_owned();
            let fail = self.fail.clone();
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                Ok(json!({"id": id, "status": "active", "version": 2}))
            })
        }
        fn create_compensation<'a>(
            &'a self,
            _a: &'a CoreWriteActor,
            _i: &'a CreateCompensationInput,
            k: &'a str,
        ) -> CoreWriteFuture<'a, serde_json::Value> {
            self.ok(json!({"id": format!("comp-{k}"), "status": "draft", "version": 1}))
        }
        fn transition_compensation<'a>(
            &'a self,
            _a: &'a CoreWriteActor,
            c: &'a str,
            _i: &'a TransitionCompensationInput,
            _k: &'a str,
        ) -> CoreWriteFuture<'a, serde_json::Value> {
            let id = c.to_owned();
            let fail = self.fail.clone();
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                Ok(json!({"id": id, "status": "approved", "version": 2}))
            })
        }
        fn create_pay_group<'a>(
            &'a self,
            _a: &'a CoreWriteActor,
            _i: &'a CreatePayGroupInput,
            _k: &'a str,
        ) -> CoreWriteFuture<'a, serde_json::Value> {
            self.ok(json!({"id":"paygrp-1","status":"active"}))
        }
    }

    fn target(host: &str, slug: &str) -> CoreWritesTarget {
        CoreWritesTarget {
            host: host.into(),
            holding_slug: slug.into(),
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

    fn post(route: &str, key: Option<&str>, permissions: &str, beta: bool, body: &str) -> String {
        let key_line = key
            .map(|value| format!("idempotency-key: {value}\r\n"))
            .unwrap_or_default();
        let beta_line = if beta {
            "x-erpx-context-beta: true\r\n"
        } else {
            ""
        };
        format!(
            "POST {route} HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n{key_line}x-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assign-1\r\nx-erpx-context-role: hr\r\nx-erpx-context-permissions: {permissions}\r\n{beta_line}content-type: application/json\r\ncontent-length: {}\r\n\r\n{}",
            body.len(),
            body
        )
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        let probe: Arc<dyn CoreWrites> = Arc::new(Probe {
            fail: None,
            seen_beta: std::sync::Mutex::new(false),
        });
        assert!(router_with_ports(vec![(target("acme.test", "acme"), probe.clone())]).is_ok());
        assert!(
            router_with_ports(vec![
                (target("acme.test", "acme"), probe.clone()),
                (target("acme.test", "acme"), probe.clone()),
            ])
            .is_err()
        );
        assert!(router_with_ports(vec![]).is_err());
        assert!(router_with_ports(vec![(target("acme.test", "Acme"), probe)]).is_err());
    }

    #[tokio::test]
    async fn routes_statuses_and_transport_gates() {
        let probe = Arc::new(Probe {
            fail: None,
            seen_beta: std::sync::Mutex::new(false),
        });
        let writer: Arc<dyn CoreWrites> = probe.clone();
        let router = router_with_ports(vec![(target("acme.test", "acme"), writer)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let base = "/api/v1/holdings/acme/people";

        let created = http(
            addr,
            post(
                &format!("{base}/people"),
                Some("cmd-5001"),
                "people.manage",
                false,
                r#"{"legalName":"Jane Doe","countryCode":"TH"}"#,
            ),
        )
        .await;
        assert_eq!(created.0, 201);
        assert_eq!(created.1["data"]["legalName"], json!("Jane Doe"));

        let engaged = http(addr, post(&format!("{base}/engagements"), Some("cmd-5002"), "people.manage", false, r#"{"personId":"person-1","workerType":"employee","employmentType":"salaried","startDate":"2026-01-01","jobTitle":"Clerk","currency":"THB"}"#)).await;
        assert_eq!(engaged.0, 201);
        assert_eq!(engaged.1["data"]["status"], json!("onboarding"));

        let assigned = http(
            addr,
            post(
                &format!("{base}/engagements/eng-1/pay-group"),
                Some("cmd-5003"),
                "people.manage",
                false,
                r#"{"payGroupId":null,"expectedVersion":1}"#,
            ),
        )
        .await;
        assert_eq!(assigned.0, 200);
        assert_eq!(assigned.1["data"]["version"], json!(2));

        let transitioned = http(
            addr,
            post(
                &format!("{base}/engagements/eng-1/transition"),
                Some("cmd-5004"),
                "people.manage",
                true,
                r#"{"status":"active","expectedVersion":1}"#,
            ),
        )
        .await;
        assert_eq!(transitioned.0, 200);
        assert_eq!(transitioned.1["data"]["status"], json!("active"));
        assert!(*probe.seen_beta.lock().unwrap());

        let comp = http(addr, post(&format!("{base}/compensation"), Some("cmd-5005"), "people.manage", false, r#"{"engagementId":"eng-1","effectiveFrom":"2026-01-01","payFrequency":"monthly","currency":"USD"}"#)).await;
        assert_eq!(comp.0, 201);
        assert_eq!(comp.1["data"]["id"], json!("comp-cmd-5005"));

        let comp_t = http(
            addr,
            post(
                &format!("{base}/compensation/comp-1/transition"),
                Some("cmd-5006"),
                "people.compensation.approve",
                false,
                r#"{"status":"approved","expectedVersion":1}"#,
            ),
        )
        .await;
        assert_eq!(comp_t.0, 200);
        assert_eq!(comp_t.1["data"]["status"], json!("approved"));

        let group = http(
            addr,
            post(
                &format!("{base}/pay-groups"),
                Some("cmd-5007"),
                "payroll.prepare",
                false,
                r#"{"name":"Monthly","countryCode":"TH","currency":"THB","frequency":"monthly"}"#,
            ),
        )
        .await;
        assert_eq!(group.0, 201);

        let no_key = http(
            addr,
            post(
                &format!("{base}/people"),
                None,
                "people.manage",
                false,
                r#"{"legalName":"Jane","countryCode":"TH"}"#,
            ),
        )
        .await;
        assert_eq!(no_key.0, 422);
        assert_eq!(no_key.1["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");

        let bad_json = http(
            addr,
            post(
                &format!("{base}/people"),
                Some("cmd-5008"),
                "people.manage",
                false,
                "{nope",
            ),
        )
        .await;
        assert_eq!(bad_json.0, 422);
        assert_eq!(bad_json.1["error"]["code"], "INVALID_JSON");

        let bad_schema = http(
            addr,
            post(
                &format!("{base}/people"),
                Some("cmd-5009"),
                "people.manage",
                false,
                r#"{"legalName":"Jane","countryCode":"THA"}"#,
            ),
        )
        .await;
        assert_eq!(bad_schema.0, 422);
        assert_eq!(bad_schema.1["error"]["code"], "VALIDATION_FAILED");

        let wrong_host = http(
            addr,
            post(
                &format!("{base}/people"),
                Some("cmd-5010"),
                "people.manage",
                false,
                r#"{"legalName":"Jane","countryCode":"TH"}"#,
            )
            .replace("Host: acme.test", "Host: other.test"),
        )
        .await;
        assert_eq!(wrong_host.0, 404);

        server.abort();
    }
}
