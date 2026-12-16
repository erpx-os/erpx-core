//! Owner-local axum ingress for the organization writes
//! `POST .../people/organization/levels/{id}/default-leave` and
//! `POST .../people/organization/acceptance/submit|review|revoke`
//! (retained answers are 200 `{data}`). Origin fence,
//! `Idempotency-Key` presence gate and body schemas mirror the
//! retained catch-all POST preamble; the commit key-shape gate
//! runs in the Pg units. No TypeScript fallback.

use super::application::{
    OrgPorts, OrgReads, OrgUnit, review_acceptance, revoke_acceptance, save_level_leave,
    submit_acceptance,
};
use super::domain::{
    MAX_BODY, OrgActor, configuration_invalid, invalid, parse_decision, parse_leave, parse_revoke,
    parse_submit, valid_id, valid_slug,
};
use super::postgres::PgOrgWrites;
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
const CONTEXT_SCOPE: HeaderName = HeaderName::from_static("x-erpx-context-scope");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OrgTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct OrgState {
    targets: BTreeMap<(String, String), (OrgTarget, Arc<OrgPorts>)>,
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
        "PEOPLE_PAYROLL_ORG_WRITES_REQUEST_INVALID",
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

fn actor(headers: &HeaderMap) -> Result<OrgActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let branch_id = optional_id(headers, WORKSPACE_BRANCH)?;
    let department_id = optional_id(headers, WORKSPACE_DEPARTMENT)?;
    let scope_kind = match unique_header(headers, CONTEXT_SCOPE)? {
        Some(value) if valid_id(value) => value.to_owned(),
        Some(_) => return Err(request_invalid()),
        // Retained WorkContext derivation when the scope header is not
        // forwarded: workspace ids imply a scoped assignment.
        None if department_id.is_some() => "department".to_owned(),
        None if branch_id.is_some() => "branch".to_owned(),
        None => "holding".to_owned(),
    };
    Ok(OrgActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        branch_id,
        department_id,
        scope_kind,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (OrgTarget, Arc<OrgPorts>)>,
) -> Result<BTreeMap<(String, String), (OrgTarget, Arc<OrgPorts>)>, BusinessError> {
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

fn finish(configured: BTreeMap<(String, String), (OrgTarget, Arc<OrgPorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/levels/{level_id}/default-leave",
            post(leave_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/acceptance/submit",
            post(submit_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/acceptance/review",
            post(review_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/acceptance/revoke",
            post(revoke_h),
        )
        .with_state(Arc::new(OrgState {
            targets: configured,
        }))
}

/// Native router with one Pg owner store per registered Holding pool.
pub fn router(targets: Vec<(OrgTarget, DatabasePool)>) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgOrgWrites::new(pool));
                (
                    target,
                    Arc::new(OrgPorts {
                        reads: store.clone() as Arc<dyn OrgReads>,
                        unit: store as Arc<dyn OrgUnit>,
                    }),
                )
            })
            .collect(),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(OrgTarget, Arc<OrgPorts>)>,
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
    ports: Arc<OrgPorts>,
    actor: OrgActor,
    key: String,
}

async fn gate(
    state: &Arc<OrgState>,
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

fn respond(result: Result<serde_json::Value, BusinessError>) -> Response {
    match result {
        Ok(data) => (StatusCode::OK, Json(serde_json::json!({"data": data}))).into_response(),
        Err(error) => error_response(error),
    }
}

async fn leave_h(
    State(state): State<Arc<OrgState>>,
    Path((slug, level_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_leave(&body)?;
        if !valid_id(&level_id) {
            return Err(invalid("LEVEL_NOT_FOUND", "Choose an active staff level."));
        }
        save_level_leave(
            &gate.ports,
            &gate.actor,
            &level_id,
            &input,
            &gate.key,
            now_ms(),
        )
        .await
    }
    .await;
    respond(result)
}

async fn submit_h(
    State(state): State<Arc<OrgState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_submit(&body)?;
        submit_acceptance(&gate.ports, &gate.actor, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result)
}

async fn review_h(
    State(state): State<Arc<OrgState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_decision(&body)?;
        review_acceptance(&gate.ports, &gate.actor, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result)
}

async fn revoke_h(
    State(state): State<Arc<OrgState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_revoke(&body)?;
        revoke_acceptance(&gate.ports, &gate.actor, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result)
}

#[cfg(test)]
mod tests {
    use super::super::application::{OrgFuture, OrgReads, OrgUnit};
    use super::super::domain::{
        AcceptanceChecks, AcceptanceRow, DecisionInput, LeaveInput, RevokeInput, SubmitInput,
    };
    use super::*;
    use serde_json::json;

    struct FakeReads;

    impl OrgReads for FakeReads {
        fn company_authority<'a>(
            &'a self,
            _actor: &'a OrgActor,
            _permission: &'a str,
            _now_ms: i64,
        ) -> OrgFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn level_number<'a>(
            &'a self,
            _actor: &'a OrgActor,
            _level_id: &'a str,
        ) -> OrgFuture<'a, Option<i64>> {
            Box::pin(async move { Ok(Some(2)) })
        }
        fn leave_types<'a>(&'a self, _actor: &'a OrgActor) -> OrgFuture<'a, Vec<(String, String)>> {
            Box::pin(async move {
                Ok(vec![
                    ("t1".into(), "annual".into()),
                    ("t2".into(), "sick".into()),
                ])
            })
        }
        fn leave_version<'a>(
            &'a self,
            _actor: &'a OrgActor,
            _level_id: &'a str,
        ) -> OrgFuture<'a, i64> {
            Box::pin(async move { Ok(1) })
        }
        fn acceptance_checks<'a>(
            &'a self,
            _actor: &'a OrgActor,
        ) -> OrgFuture<'a, AcceptanceChecks> {
            Box::pin(async move {
                Ok(AcceptanceChecks {
                    company_status: Some("active".into()),
                    company_name: Some("Acme".into()),
                    branches: 1,
                    levels: 6,
                    ceo: 1,
                    incomplete: 0,
                })
            })
        }
        fn acceptance_current<'a>(
            &'a self,
            _actor: &'a OrgActor,
        ) -> OrgFuture<'a, Option<AcceptanceRow>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct FakeUnit;

    impl OrgUnit for FakeUnit {
        fn replay<'a>(
            &'a self,
            _key: &'a str,
            _operation: &'a str,
            _record_id: &'a str,
            _hash: &str,
        ) -> OrgFuture<'a, Option<serde_json::Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_leave<'a>(
            &'a self,
            _actor: &'a OrgActor,
            _level_id: &'a str,
            input: &'a LeaveInput,
            _level_number: i64,
            _types: &'a [(String, String)],
            _today: &'a str,
            _key: &'a str,
            _now_ms: i64,
        ) -> OrgFuture<'a, serde_json::Value> {
            let version = input.expected_version + 1;
            Box::pin(async move {
                Ok(
                    json!({"id": "level-leave-k", "version": version, "policyVersionId": "policy-k"}),
                )
            })
        }
        fn commit_submit<'a>(
            &'a self,
            actor: &'a OrgActor,
            _input: &'a SubmitInput,
            _current_version: Option<i64>,
            record_version: i64,
            _key: &'a str,
            _now_ms: i64,
        ) -> OrgFuture<'a, serde_json::Value> {
            let company = actor.company_id.clone();
            Box::pin(async move {
                Ok(json!({"companyId": company, "status": "submitted", "version": record_version}))
            })
        }
        fn commit_review<'a>(
            &'a self,
            _actor: &'a OrgActor,
            _input: &'a DecisionInput,
            _requested_by: &'a str,
            _version: i64,
            _status: &'a str,
            _key: &'a str,
            _now_ms: i64,
        ) -> OrgFuture<'a, serde_json::Value> {
            Box::pin(async move { Ok(json!({})) })
        }
        fn commit_revoke<'a>(
            &'a self,
            _actor: &'a OrgActor,
            _input: &'a RevokeInput,
            _version: i64,
            _key: &'a str,
            _now_ms: i64,
        ) -> OrgFuture<'a, serde_json::Value> {
            Box::pin(async move { Ok(json!({})) })
        }
    }

    fn test_router() -> Router {
        let target = OrgTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        };
        router_with_ports(vec![(
            target,
            Arc::new(OrgPorts {
                reads: Arc::new(FakeReads),
                unit: Arc::new(FakeUnit),
            }),
        )])
        .unwrap()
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

    fn post(path: &str, body: &str, key: Option<&str>, permission: &str) -> String {
        let key_line = key
            .map(|value| format!("Idempotency-Key: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.test\r\nOrigin: https://acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assign-1\r\nx-erpx-context-permissions: {permission}\r\n{key_line}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn wire_leave_and_submit_execute_and_fail_closed_without_key() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, test_router())
                    .await;
        });
        let leave = post(
            "/api/v1/holdings/acme/people/organization/levels/lvl-2/default-leave",
            "{\"annualDays\":6,\"sickDays\":30,\"expectedVersion\":1}",
            Some("key-0001"),
            "leave.policy.manage",
        );
        let (status, body) = http(addr, leave).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["version"], 2);
        assert_eq!(body["data"]["policyVersionId"], "policy-k");

        let submit = post(
            "/api/v1/holdings/acme/people/organization/acceptance/submit",
            "{\"reason\":\"setup complete\"}",
            Some("key-0002"),
            "",
        );
        let (status, body) = http(addr, submit).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], "submitted");

        let no_key = post(
            "/api/v1/holdings/acme/people/organization/acceptance/submit",
            "{\"reason\":\"setup complete\"}",
            None,
            "",
        );
        let (status, body) = http(addr, no_key).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");

        let crossed = post(
            "/api/v1/holdings/northstar/people/organization/acceptance/submit",
            "{\"reason\":\"setup complete\"}",
            Some("key-0003"),
            "",
        );
        assert_eq!(http(addr, crossed).await.0, 404);
        server.abort();
    }
}
