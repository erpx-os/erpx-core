//! Owner-local axum ingress for the lifecycle writes
//! `POST .../people/lifecycle/settings`,
//! `POST .../people/lifecycle/rehire`,
//! `POST .../people/lifecycle/placements/{id}/cancel` and
//! `POST .../people/lifecycle/cases/{id}/cancel` (retained status
//! 200, `{data}` envelope, no cache header on these branches).
//! Origin fence, `Idempotency-Key` presence gate
//! (`IDEMPOTENCY_KEY_REQUIRED`) and strict body schemas mirror the
//! retained catch-all POST preamble; the commit key-shape gate runs
//! in the Pg units. No TypeScript fallback.

use super::application::{
    LifecyclePorts, LifecycleReads, LifecycleUnit, OrgGraphGuardPort, cancel_case, create_rehire,
    save_settings,
};
use super::domain::{
    LifecycleActor, MAX_BODY, configuration_invalid, invalid, parse_expected_version, parse_rehire,
    parse_settings, valid_id, valid_slug,
};
use super::postgres::PgLifecycleWrites;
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
pub struct LifecycleTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

type Configured = BTreeMap<(String, String), (LifecycleTarget, Arc<LifecyclePorts>)>;

struct LifecycleState {
    targets: Configured,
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
        "PEOPLE_PAYROLL_LIFECYCLE_WRITES_REQUEST_INVALID",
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

fn actor(headers: &HeaderMap) -> Result<LifecycleActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(LifecycleActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (LifecycleTarget, Arc<LifecyclePorts>)>,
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

fn finish(
    configured: BTreeMap<(String, String), (LifecycleTarget, Arc<LifecyclePorts>)>,
) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/settings",
            post(settings_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/rehire",
            post(rehire_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/placements/{id}/cancel",
            post(cancel_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/lifecycle/cases/{id}/cancel",
            post(cancel_h),
        )
        .with_state(Arc::new(LifecycleState {
            targets: configured,
        }))
}

/// Native router with Pg owner reads/units per registered Holding
/// pool; the Organization graph-snapshot port is composition-bound,
/// so there is no pool-only constructor — without it the slice
/// fails closed at configuration time rather than falling back.
pub fn router_with_org_guard(
    targets: Vec<(LifecycleTarget, DatabasePool)>,
    org: Arc<dyn OrgGraphGuardPort>,
) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgLifecycleWrites::new(pool));
                (
                    target,
                    Arc::new(LifecyclePorts {
                        reads: store.clone() as Arc<dyn LifecycleReads>,
                        org: org.clone(),
                        unit: store as Arc<dyn LifecycleUnit>,
                    }),
                )
            })
            .collect(),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(LifecycleTarget, Arc<LifecyclePorts>)>,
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
    ports: Arc<LifecyclePorts>,
    actor: LifecycleActor,
    key: String,
}

async fn gate(
    state: &Arc<LifecycleState>,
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

fn respond<T: serde::Serialize>(result: Result<T, BusinessError>) -> Response {
    match result {
        Ok(data) => Json(serde_json::json!({"data": data})).into_response(),
        Err(error) => error_response(error),
    }
}

async fn settings_h(
    State(state): State<Arc<LifecycleState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_settings(&body)?;
        save_settings(&gate.ports, &gate.actor, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result)
}

async fn rehire_h(
    State(state): State<Arc<LifecycleState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_rehire(&body)?;
        create_rehire(&gate.ports, &gate.actor, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result)
}

async fn cancel_h(
    State(state): State<Arc<LifecycleState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let expected_version = parse_expected_version(&body)?;
        if !valid_id(&id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "CASE_NOT_FOUND",
                "Lifecycle case not found.",
            ));
        }
        cancel_case(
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
    respond(result)
}

#[cfg(test)]
mod tests {
    use super::super::application::{
        LifecycleFuture, LifecycleReads, LifecycleUnit, OrgGraphGuardPort,
    };
    use super::super::domain::{
        CancelResult, CaseRow, LifecycleActor, OldEngagementRow, PositionRow, RehireInput,
        RehirePlan, RehireResult, SettingsInput, SettingsResult, valid_id,
    };
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;

    struct ProbeReads;

    impl LifecycleReads for ProbeReads {
        fn old_engagement<'a>(
            &'a self,
            _c: &'a str,
            _e: &'a str,
            _p: &'a str,
        ) -> LifecycleFuture<'a, Option<OldEngagementRow>> {
            Box::pin(async move {
                Ok(Some(OldEngagementRow {
                    version: 4,
                    status: "ended".into(),
                    person_status: "suspended".into(),
                    branch_id: Some("br-1".into()),
                    department_id: None,
                    worker_type: "employee".into(),
                    employment_type: "salaried".into(),
                    currency: "THB".into(),
                }))
            })
        }
        fn rehire_position<'a>(
            &'a self,
            _c: &'a str,
            _p: &'a str,
        ) -> LifecycleFuture<'a, Option<PositionRow>> {
            Box::pin(async move {
                Ok(Some(PositionRow {
                    branch_id: None,
                    department_id: None,
                    level_id: "lv-1".into(),
                    title: "Engineer".into(),
                }))
            })
        }
        fn case_row<'a>(
            &'a self,
            _c: &'a str,
            _id: &'a str,
        ) -> LifecycleFuture<'a, Option<CaseRow>> {
            Box::pin(async move {
                Ok(Some(CaseRow {
                    status: "scheduled".into(),
                    effective_at: 9_999_999_999_999,
                    definition: "{\"personId\":\"p-1\",\"engagementId\":\"e-1\"}".into(),
                }))
            })
        }
        fn engagement_scope<'a>(
            &'a self,
            _e: &'a str,
            _p: &'a str,
            _c: &'a str,
        ) -> LifecycleFuture<'a, Option<(Option<String>, Option<String>)>> {
            Box::pin(async move { Ok(Some((Some("br-1".into()), None))) })
        }
    }

    struct ProbeOrg;

    impl OrgGraphGuardPort for ProbeOrg {
        fn snapshot<'a>(&'a self, _c: &'a str) -> LifecycleFuture<'a, String> {
            Box::pin(async move { Ok("{}".to_owned()) })
        }
    }

    struct ProbeUnit;

    impl LifecycleUnit for ProbeUnit {
        fn replay_settings<'a>(
            &'a self,
            actor: &'a LifecycleActor,
            record_id: &'a str,
            _key: &'a str,
            hash: &str,
        ) -> LifecycleFuture<'a, Option<SettingsResult>> {
            assert_eq!(record_id, actor.company_id);
            assert!(!actor.user_id.is_empty());
            assert!(!hash.is_empty());
            Box::pin(async move { Ok(None) })
        }
        fn replay_rehire<'a>(
            &'a self,
            actor: &'a LifecycleActor,
            record_id: &'a str,
            key: &'a str,
            hash: &str,
        ) -> LifecycleFuture<'a, Option<RehireResult>> {
            assert!(!actor.company_id.is_empty());
            assert!(!actor.user_id.is_empty());
            assert_eq!(record_id, format!("eng-rehire-{key}"));
            assert!(!hash.is_empty());
            Box::pin(async move { Ok(None) })
        }
        fn replay_cancel<'a>(
            &'a self,
            actor: &'a LifecycleActor,
            record_id: &'a str,
            _key: &'a str,
            hash: &str,
        ) -> LifecycleFuture<'a, Option<CancelResult>> {
            assert!(!actor.company_id.is_empty());
            assert!(!actor.user_id.is_empty());
            assert!(valid_id(record_id));
            assert!(!hash.is_empty());
            Box::pin(async move { Ok(None) })
        }
        fn commit_settings<'a>(
            &'a self,
            _a: &'a LifecycleActor,
            input: &'a SettingsInput,
            _k: &'a str,
            _n: i64,
        ) -> LifecycleFuture<'a, SettingsResult> {
            let version = input.expected_version + 1;
            Box::pin(async move { Ok(SettingsResult { version }) })
        }
        fn commit_rehire<'a>(
            &'a self,
            _a: &'a LifecycleActor,
            _i: &'a RehireInput,
            _k: &'a str,
            plan: &'a RehirePlan,
            _s: &'a str,
            _n: i64,
        ) -> LifecycleFuture<'a, RehireResult> {
            let result = plan.result.clone();
            Box::pin(async move { Ok(result) })
        }
        fn commit_cancel<'a>(
            &'a self,
            _a: &'a LifecycleActor,
            case_id: &'a str,
            _v: i64,
            _k: &'a str,
            _n: i64,
        ) -> LifecycleFuture<'a, CancelResult> {
            let id = case_id.to_owned();
            Box::pin(async move {
                Ok(CancelResult {
                    id,
                    status: "cancelled".into(),
                })
            })
        }
    }

    fn target() -> LifecycleTarget {
        LifecycleTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    fn ports() -> Arc<LifecyclePorts> {
        Arc::new(LifecyclePorts {
            reads: Arc::new(ProbeReads),
            org: Arc::new(ProbeOrg),
            unit: Arc::new(ProbeUnit),
        })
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

    fn post(
        path: &str,
        body: &str,
        key: Option<&str>,
        origin: Option<&str>,
        perms: &str,
    ) -> String {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/people/{path} HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: asg-1\r\nx-erpx-context-permissions: {perms}\r\n",
            body.len()
        );
        if let Some(origin) = origin {
            raw.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        raw.push_str(&format!("\r\n{body}"));
        raw
    }

    const SETTINGS_BODY: &str = r#"{"expectedVersion":0,"itAssigneeId":null,"onboardingTasks":[],"offboardingTasks":["ab"]}"#;
    const REHIRE_BODY: &str = r#"{"personId":"p-1","engagementId":"e-1","positionId":"pos-1","startDate":"2026-03-01","reason":"Returning engineer"}"#;
    const CANCEL_BODY: &str = r#"{"expectedVersion":2}"#;

    #[tokio::test]
    async fn router_serves_lifecycle_writes_and_gates_like_retained_routes() {
        let router = router_with_ports(vec![(target(), ports())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });

        let settings = http(
            addr,
            post(
                "lifecycle/settings",
                SETTINGS_BODY,
                Some("key-0001"),
                None,
                "organization.manage",
            ),
        )
        .await;
        assert_eq!(settings.0, 200);
        assert_eq!(settings.1["data"]["version"], json!(1));

        let wrong_perm = http(
            addr,
            post(
                "lifecycle/settings",
                SETTINGS_BODY,
                Some("key-0001"),
                None,
                "people.manage",
            ),
        )
        .await;
        assert_eq!(wrong_perm.0, 403);
        assert_eq!(wrong_perm.1["error"]["code"], json!("PERMISSION_REQUIRED"));

        let rehire = http(
            addr,
            post(
                "lifecycle/rehire",
                REHIRE_BODY,
                Some("key-0001"),
                None,
                "people.manage",
            ),
        )
        .await;
        assert_eq!(rehire.0, 200);
        assert_eq!(rehire.1["data"]["id"], json!("eng-rehire-key-0001"));
        assert_eq!(rehire.1["data"]["status"], json!("onboarding"));

        for path in [
            "lifecycle/cases/case-1/cancel",
            "lifecycle/placements/case-1/cancel",
        ] {
            let cancelled = http(
                addr,
                post(path, CANCEL_BODY, Some("key-0001"), None, "people.manage"),
            )
            .await;
            assert_eq!(cancelled.0, 200, "{path}");
            assert_eq!(cancelled.1["data"]["id"], json!("case-1"));
            assert_eq!(cancelled.1["data"]["status"], json!("cancelled"));
        }

        let no_key = http(
            addr,
            post("lifecycle/rehire", REHIRE_BODY, None, None, "people.manage"),
        )
        .await;
        assert_eq!(no_key.0, 422);
        assert_eq!(no_key.1["error"]["code"], json!("IDEMPOTENCY_KEY_REQUIRED"));

        let bad_origin = http(
            addr,
            post(
                "lifecycle/rehire",
                REHIRE_BODY,
                Some("key-0001"),
                Some("https://evil.test"),
                "people.manage",
            ),
        )
        .await;
        assert_eq!(bad_origin.0, 403);
        assert_eq!(bad_origin.1["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        let bad_body = http(
            addr,
            post(
                "lifecycle/cases/case-1/cancel",
                r#"{"expectedVersion":0}"#,
                Some("key-0001"),
                None,
                "people.manage",
            ),
        )
        .await;
        assert_eq!(bad_body.0, 422);
        assert_eq!(bad_body.1["error"]["code"], json!("VALIDATION_FAILED"));

        server.abort();
    }
}
