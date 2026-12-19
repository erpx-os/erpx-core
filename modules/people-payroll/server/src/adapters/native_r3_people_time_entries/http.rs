//! Owner-local axum ingress for the time-entry writes
//! `POST .../people/time-entries`,
//! `POST .../people/time-entries/{id}`,
//! `POST .../people/time-entries/{id}/reject` and
//! `POST .../people/time-entries/{id}/approve` (retained create
//! answers 201, the rest 200, `{data}` envelope). Origin fence,
//! `Idempotency-Key` presence gate (`IDEMPOTENCY_KEY_REQUIRED`)
//! and body schemas mirror the retained catch-all POST preamble;
//! the commit key-shape gate runs in the Pg units. No TypeScript
//! fallback.

use super::application::{
    AttachmentPort, TimePorts, TimeReads, TimeUnit, approve_entry, create_entry, reject_entry,
    update_entry,
};
use super::domain::{
    MAX_BODY, TimeActor, configuration_invalid, invalid, parse_create, parse_expected_version,
    parse_review, parse_update, valid_id, valid_slug,
};
use super::postgres::PgTimeEntries;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimeTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct TimeState {
    targets: BTreeMap<(String, String), (TimeTarget, Arc<TimePorts>)>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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

fn request_invalid() -> BusinessError {
    invalid(
        "PEOPLE_PAYROLL_TIME_ENTRIES_REQUEST_INVALID",
        "Use one bounded context header value.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(request_invalid()),
    }
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .map(ToOwned::to_owned)
        .ok_or_else(request_invalid)
}

fn actor(headers: &HeaderMap) -> Result<TimeActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(TimeActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

type Configured = BTreeMap<(String, String), (TimeTarget, Arc<TimePorts>)>;

fn configure(
    entries: impl IntoIterator<Item = (TimeTarget, Arc<TimePorts>)>,
) -> Result<Configured, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || target.origin.is_empty()
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    (target, ports),
                )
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

fn finish(configured: BTreeMap<(String, String), (TimeTarget, Arc<TimePorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/time-entries",
            post(create_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/time-entries/{id}",
            post(update_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/time-entries/{id}/reject",
            post(reject_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/time-entries/{id}/approve",
            post(approve_h),
        )
        .with_state(Arc::new(TimeState {
            targets: configured,
        }))
}

/// Native router with Pg owner reads/units per registered Holding
/// pool; the files attachment-binding port is composition-bound,
/// so there is no pool-only constructor — without it the slice
/// fails closed at configuration time rather than falling back.
pub fn router_with_attachment_port(
    targets: Vec<(TimeTarget, DatabasePool)>,
    attachments: Arc<dyn AttachmentPort>,
) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgTimeEntries::new(pool, attachments.clone()));
                (
                    target,
                    Arc::new(TimePorts {
                        reads: store.clone() as Arc<dyn TimeReads>,
                        attachments: attachments.clone(),
                        unit: store as Arc<dyn TimeUnit>,
                    }),
                )
            })
            .collect(),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(TimeTarget, Arc<TimePorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

struct Gate {
    ports: Arc<TimePorts>,
    actor: TimeActor,
    key: String,
}

async fn gate(
    state: &Arc<TimeState>,
    headers: &HeaderMap,
    slug: &str,
) -> Result<Gate, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    let (target, ports) = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .cloned()
        .ok_or_else(missing)?;
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin for this action.",
        ));
    }
    let key = unique_header(headers, KEY_HEADER)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required."))?
        .to_owned();
    let actor = actor(headers)?;
    Ok(Gate { ports, actor, key })
}

async fn body_of(request: Request) -> Result<serde_json::Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Use a bounded JSON body."))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| invalid("VALIDATION_FAILED", "Use a JSON object body."))
}

fn respond<T: serde::Serialize>(result: Result<T, BusinessError>, created: bool) -> Response {
    match result {
        Ok(data) => {
            let status = if created {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            (status, Json(serde_json::json!({"data": data}))).into_response()
        }
        Err(error) => error_response(error),
    }
}

fn entry_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "TIME_ENTRY_NOT_FOUND",
        "Time entry not found in your editable records.",
    )
}

async fn create_h(
    State(state): State<Arc<TimeState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_create(&body)?;
        create_entry(&gate.ports, &gate.actor, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result, true)
}

async fn update_h(
    State(state): State<Arc<TimeState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_update(&body)?;
        if !valid_id(&id) {
            return Err(entry_not_found());
        }
        update_entry(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result, false)
}

async fn reject_h(
    State(state): State<Arc<TimeState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_review(&body)?;
        if !valid_id(&id) {
            return Err(entry_not_found());
        }
        reject_entry(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result, false)
}

async fn approve_h(
    State(state): State<Arc<TimeState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let expected_version = parse_expected_version(&body)?;
        if !valid_id(&id) {
            return Err(entry_not_found());
        }
        approve_entry(
            &gate.ports,
            &gate.actor,
            &id,
            expected_version,
            &gate.key,
            now_ms(),
        )
        .await
    }
    .await;
    respond(result, false)
}

#[cfg(test)]
mod tests {
    use super::super::application::{AttachmentPort, TimeFuture, TimeUnit};
    use super::super::domain::{
        AttachmentBinding, CreateInput, EngagementRow, EntryRow, ReviewInput, TimeActor,
        TimeResult, UpdateInput,
    };
    use super::*;

    struct ProbeReads;

    impl TimeReads for ProbeReads {
        fn engagement_scoped<'a>(
            &'a self,
            _a: &'a TimeActor,
            _e: &'a str,
        ) -> TimeFuture<'a, Option<EngagementRow>> {
            Box::pin(async move {
                Ok(Some(EngagementRow {
                    version: 3,
                    user_id: Some("user-1".into()),
                    start_date: "2026-09-01".into(),
                    end_date: None,
                }))
            })
        }
        fn entry_scoped<'a>(
            &'a self,
            _a: &'a TimeActor,
            _e: &'a str,
        ) -> TimeFuture<'a, Option<EntryRow>> {
            Box::pin(async move {
                Ok(Some(EntryRow {
                    status: "submitted".into(),
                    start_date: "2026-09-01".into(),
                    end_date: None,
                }))
            })
        }
    }

    struct ProbeAttachments;

    impl AttachmentPort for ProbeAttachments {
        fn prepare<'a>(
            &'a self,
            _a: &'a TimeActor,
            _ids: &'a [String],
            _e: &'a str,
            _v: i64,
            _k: &'a str,
        ) -> TimeFuture<'a, AttachmentBinding> {
            Box::pin(async move { Ok(AttachmentBinding::default()) })
        }
    }

    struct ProbeUnit;

    impl TimeUnit for ProbeUnit {
        fn replay_create<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> TimeFuture<'a, Option<TimeResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_update<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> TimeFuture<'a, Option<TimeResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_create<'a>(
            &'a self,
            _a: &'a TimeActor,
            _i: &'a CreateInput,
            _g: &'a EngagementRow,
            key: &'a str,
            _n: i64,
        ) -> TimeFuture<'a, TimeResult> {
            let id = format!("time-{key}");
            Box::pin(async move {
                Ok(TimeResult {
                    id,
                    status: "submitted".into(),
                    version: 1,
                })
            })
        }
        fn commit_update<'a>(
            &'a self,
            _a: &'a TimeActor,
            entry_id: &'a str,
            input: &'a UpdateInput,
            _b: &'a AttachmentBinding,
            _k: &'a str,
            _n: i64,
        ) -> TimeFuture<'a, TimeResult> {
            let id = entry_id.to_owned();
            let version = input.expected_version + 1;
            Box::pin(async move {
                Ok(TimeResult {
                    id,
                    status: "submitted".into(),
                    version,
                })
            })
        }
        fn commit_reject<'a>(
            &'a self,
            _a: &'a TimeActor,
            entry_id: &'a str,
            input: &'a ReviewInput,
            _k: &'a str,
            _n: i64,
        ) -> TimeFuture<'a, TimeResult> {
            let id = entry_id.to_owned();
            let version = input.expected_version + 1;
            Box::pin(async move {
                Ok(TimeResult {
                    id,
                    status: "rejected".into(),
                    version,
                })
            })
        }
        fn commit_approve<'a>(
            &'a self,
            _a: &'a TimeActor,
            entry_id: &'a str,
            expected_version: i64,
            _k: &'a str,
            _n: i64,
        ) -> TimeFuture<'a, TimeResult> {
            let id = entry_id.to_owned();
            Box::pin(async move {
                Ok(TimeResult {
                    id,
                    status: "approved".into(),
                    version: expected_version + 1,
                })
            })
        }
    }

    fn ports() -> Arc<TimePorts> {
        Arc::new(TimePorts {
            reads: Arc::new(ProbeReads),
            attachments: Arc::new(ProbeAttachments),
            unit: Arc::new(ProbeUnit),
        })
    }

    fn target() -> TimeTarget {
        TimeTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports())]).is_ok());
        assert!(router_with_ports(vec![(target(), ports()), (target(), ports())]).is_err());
        assert!(router_with_ports(vec![]).is_err());
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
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
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    fn request(path: &str, key: Option<&str>, permissions: &str, body: &str) -> String {
        let mut lines = vec![
            format!("POST {path} HTTP/1.1"),
            "Host: acme.test".to_owned(),
            "Origin: https://acme.test".to_owned(),
            "x-erpx-context-company: co-1".to_owned(),
            "x-erpx-context-user: user-1".to_owned(),
            "x-erpx-context-assignment: asg-1".to_owned(),
            format!("x-erpx-context-permissions: {permissions}"),
            "Content-Type: application/json".to_owned(),
            format!("Content-Length: {}", body.len()),
            "Connection: close".to_owned(),
        ];
        if let Some(key) = key {
            lines.push(format!("Idempotency-Key: {key}"));
        }
        format!("{}\r\n\r\n{}", lines.join("\r\n"), body)
    }

    #[tokio::test]
    async fn create_answers_201_and_key_gate_and_manage_gate() {
        let router = router_with_ports(vec![(target(), ports())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await
                .unwrap();
        });
        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/time-entries",
                Some("key-0001"),
                "",
                "{\"engagementId\":\"eng-1\",\"workDate\":\"2026-09-03\",\"regularHours\":8}",
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(body["data"]["id"], "time-key-0001");
        assert_eq!(body["data"]["status"], "submitted");

        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/time-entries/time-key-0001/approve",
                Some("key-0002"),
                "",
                "{\"expectedVersion\":1}",
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "PERMISSION_REQUIRED");

        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/time-entries",
                None,
                "people.time.manage",
                "{}",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    }
}
