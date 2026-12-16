//! Owner-local axum ingress for the organization draft writes
//! `POST .../people/organization/drafts` (open / falsy-body read)
//! and `POST .../people/organization/drafts/{id}/save|discard|
//! rebase|preview|submit|continue` (retained answers are 200
//! `{data}`). Origin fence and the `Idempotency-Key` presence
//! gate mirror the retained catch-all POST preamble; body
//! schemas run in the application dispatch. Relocation, GPO and
//! legacy-cancel effects are composition ports.

use super::application::{
    DraftPorts, DraftStore, FailClosedCancelLegacy, FailClosedGpo, FailClosedRelocation,
    OrgDataPort, RecommendationPort, api,
};
use super::domain::{DraftActor, MAX_BODY, configuration_invalid, invalid, valid_id, valid_slug};
use super::postgres::PgOrgDrafts;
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
const CONTEXT_ASSIGNMENT_SCOPE: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-scope");
const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DraftTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct DraftState {
    targets: BTreeMap<(String, String), (DraftTarget, Arc<DraftPorts>)>,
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
        "PEOPLE_PAYROLL_ORG_DRAFTS_REQUEST_INVALID",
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

fn actor(headers: &HeaderMap) -> Result<DraftActor, BusinessError> {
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
    let derived = if department_id.is_some() {
        "department"
    } else if branch_id.is_some() {
        "branch"
    } else {
        "holding"
    };
    let scope_kind = match unique_header(headers, CONTEXT_SCOPE)? {
        Some(value) if valid_id(value) => value.to_owned(),
        Some(_) => return Err(request_invalid()),
        None => derived.to_owned(),
    };
    let assignment_scope = match unique_header(headers, CONTEXT_ASSIGNMENT_SCOPE)? {
        Some(value) if valid_id(value) => value.to_owned(),
        Some(_) => return Err(request_invalid()),
        None => derived.to_owned(),
    };
    let holding_id = match unique_header(headers, CONTEXT_HOLDING)? {
        Some(value) if valid_id(value) => value.to_owned(),
        Some(_) => return Err(request_invalid()),
        None => String::new(),
    };
    Ok(DraftActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        branch_id,
        department_id,
        scope_kind,
        assignment_scope,
        holding_id,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (DraftTarget, Arc<DraftPorts>)>,
) -> Result<BTreeMap<(String, String), (DraftTarget, Arc<DraftPorts>)>, BusinessError> {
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

fn finish(configured: BTreeMap<(String, String), (DraftTarget, Arc<DraftPorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/drafts",
            post(open_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/organization/drafts/{draft_id}/{action}",
            post(action_h),
        )
        .with_state(Arc::new(DraftState {
            targets: configured,
        }))
}

/// Native router with Pg owner store per registered Holding pool;
/// relocation/GPO/cancel-legacy ports are composition-bound via
/// `router_with_ports_external`.
pub fn router_with_ports_external(
    targets: Vec<(DraftTarget, DatabasePool)>,
    relocation: Arc<dyn super::application::RelocationPort>,
    gpo: Arc<dyn super::application::GpoPort>,
    cancel_legacy: Arc<dyn super::application::CancelLegacyPort>,
) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgOrgDrafts::new(pool));
                (
                    target,
                    Arc::new(DraftPorts {
                        store: store.clone() as Arc<dyn DraftStore>,
                        data: store.clone() as Arc<dyn OrgDataPort>,
                        relocation: relocation.clone(),
                        gpo: gpo.clone(),
                        cancel_legacy: cancel_legacy.clone(),
                        recommendation: store as Arc<dyn RecommendationPort>,
                    }),
                )
            })
            .collect(),
    )
}

/// Pool-only router with relocation/GPO/cancel ports fail-closed
/// (open/save/read paths still execute; preview/submit fail
/// closed at the unbound ports).
pub fn router(targets: Vec<(DraftTarget, DatabasePool)>) -> Result<Router, BusinessError> {
    router_with_ports_external(
        targets,
        Arc::new(FailClosedRelocation),
        Arc::new(FailClosedGpo),
        Arc::new(FailClosedCancelLegacy),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(DraftTarget, Arc<DraftPorts>)>,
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
    ports: Arc<DraftPorts>,
    actor: DraftActor,
    key: String,
}

async fn gate(
    state: &Arc<DraftState>,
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
        .map_err(|_| invalid("INVALID_JSON", "Request body must be valid JSON."))
}

fn respond(result: Result<serde_json::Value, BusinessError>) -> Response {
    match result {
        Ok(data) => (StatusCode::OK, Json(serde_json::json!({"data": data}))).into_response(),
        Err(error) => error_response(error),
    }
}

async fn open_h(
    State(state): State<Arc<DraftState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let body_ref = if body.is_null() { None } else { Some(&body) };
        api(&gate.ports, &gate.actor, &[], body_ref, &gate.key, now_ms()).await
    }
    .await;
    respond(result)
}

async fn action_h(
    State(state): State<Arc<DraftState>>,
    Path((slug, draft_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let body_ref = if body.is_null() { None } else { Some(&body) };
        api(
            &gate.ports,
            &gate.actor,
            &[draft_id, action],
            body_ref,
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
        DraftFuture, DraftStore, GpoPort, GpoRule, OrgDataPort, RecommendationPort, RelocationPort,
        RelocationPreview, RequestRow, RuleFacts, StoredDraft,
    };
    use super::super::domain::AccessData;
    use super::*;
    use serde_json::{Value, json};
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeStore {
        draft: Mutex<Option<StoredDraft>>,
    }

    impl DraftStore for FakeStore {
        fn draft_read<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _id: Option<&'a str>,
        ) -> DraftFuture<'a, Option<StoredDraft>> {
            Box::pin(async move { Ok(self.draft.lock().unwrap().clone()) })
        }
        fn requests<'a>(&'a self, _draft_id: &'a str) -> DraftFuture<'a, Vec<RequestRow>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn recent<'a>(&'a self, _actor: &'a DraftActor) -> DraftFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn open_draft<'a>(
            &'a self,
            actor: &'a DraftActor,
            id: &'a str,
            definition_json: &'a str,
            now_ms: i64,
        ) -> DraftFuture<'a, ()> {
            let definition: Value = serde_json::from_str(definition_json).unwrap();
            let mut slot = self.draft.lock().unwrap();
            if slot.is_none() {
                *slot = Some(StoredDraft {
                    id: id.to_owned(),
                    company_id: actor.company_id.clone(),
                    owner_id: actor.user_id.clone(),
                    state: "draft".into(),
                    version: 1,
                    definition,
                    base_snapshot: json!({}),
                    created_at: now_ms,
                    updated_at: now_ms,
                });
            }
            Box::pin(async move { Ok(()) })
        }
        fn save_draft<'a>(
            &'a self,
            _company_id: &'a str,
            _id: &'a str,
            version: i64,
            definition_json: &'a str,
            base_json: &'a str,
            _discard: bool,
            now_ms: i64,
        ) -> DraftFuture<'a, Option<StoredDraft>> {
            let definition: Value = serde_json::from_str(definition_json).unwrap();
            let base_snapshot: Value = serde_json::from_str(base_json).unwrap();
            let mut slot = self.draft.lock().unwrap();
            let Some(draft) = slot.as_mut() else {
                return Box::pin(async move { Ok(None) });
            };
            if draft.version != version {
                return Box::pin(async move { Ok(None) });
            }
            draft.definition = definition;
            draft.base_snapshot = base_snapshot;
            draft.version += 1;
            draft.updated_at = now_ms;
            let out = draft.clone();
            Box::pin(async move { Ok(Some(out)) })
        }
        fn policy_facts<'a>(&'a self, _company_id: &'a str) -> DraftFuture<'a, RuleFacts> {
            Box::pin(async move { Ok(RuleFacts::default()) })
        }
        fn lifecycle_cases<'a>(&'a self, _company_id: &'a str) -> DraftFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn pending_positions<'a>(&'a self, _company_id: &'a str) -> DraftFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn reservations<'a>(
            &'a self,
            _company_id: &'a str,
        ) -> DraftFuture<'a, Vec<(String, String)>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn has_leave_default<'a>(
            &'a self,
            _company_id: &'a str,
            _level_id: Option<&'a str>,
        ) -> DraftFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn insert_department_request<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _d: &'a str,
            _r: &'a str,
            _k: &'a str,
            _def: &'a str,
            _c: &'a str,
            _a: &'a str,
            _e: i64,
            _n: i64,
        ) -> DraftFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn insert_group_request<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _d: &'a str,
            _r: &'a str,
            _k: &'a str,
            _def: &'a str,
            _b: &'a str,
            _dep: &'a str,
            _s: &'a str,
            _a: &'a str,
            _e: i64,
            _n: i64,
        ) -> DraftFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn reserve_entity<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _kind: &'a str,
            _entity: &'a str,
            _req: &'a str,
            _now: i64,
        ) -> DraftFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn replay_submit<'a>(
            &'a self,
            _key: &'a str,
            _draft_id: &'a str,
            _payload: &'a Value,
        ) -> DraftFuture<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_submit<'a>(
            &'a self,
            _actor: &'a DraftActor,
            draft_id: &'a str,
            _version: i64,
            _key: &'a str,
            _payload: &'a Value,
            _now: i64,
        ) -> DraftFuture<'a, Value> {
            let result = json!({"id": draft_id, "version": 3, "state": "submitted"});
            Box::pin(async move { Ok(result) })
        }
        fn applied_mapping<'a>(
            &'a self,
            _company_id: &'a str,
            _change_id: &'a str,
        ) -> DraftFuture<'a, Option<String>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct FakeData;
    impl OrgDataPort for FakeData {
        fn data<'a>(&'a self, _actor: &'a DraftActor, _now_ms: i64) -> DraftFuture<'a, AccessData> {
            Box::pin(async move { Ok(AccessData::default()) })
        }
    }
    struct FakeRelocation;
    impl RelocationPort for FakeRelocation {
        fn preview<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _input: &'a Value,
        ) -> DraftFuture<'a, RelocationPreview> {
            Box::pin(async move {
                Ok(RelocationPreview {
                    impact: json!({}),
                    preview_snapshot: "snap".into(),
                    source_branch_id: None,
                    destination_branch_id: None,
                })
            })
        }
        fn save_department<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _input: &'a Value,
            _key: &'a str,
        ) -> DraftFuture<'a, String> {
            Box::pin(async move { Ok("change-1".to_owned()) })
        }
    }
    struct FakeGpo;
    impl GpoPort for FakeGpo {
        fn rules<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _company_id: &'a str,
        ) -> DraftFuture<'a, Vec<GpoRule>> {
            Box::pin(async move { Ok(vec![]) })
        }
    }
    struct FakeCancel;
    impl super::super::application::CancelLegacyPort for FakeCancel {
        fn cancel<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _case_id: &'a str,
            _version: i64,
            _key: &'a str,
        ) -> DraftFuture<'a, Value> {
            Box::pin(async move { Ok(json!({})) })
        }
    }
    struct FakeRecommendation;
    impl RecommendationPort for FakeRecommendation {
        fn count<'a>(
            &'a self,
            _actor: &'a DraftActor,
            _definition: &'a Value,
            _person: &'a Value,
            _prior: &'a Value,
            _accept_leave: bool,
            _now_ms: i64,
        ) -> DraftFuture<'a, usize> {
            Box::pin(async move { Ok(0) })
        }
    }

    fn test_router() -> Router {
        let target = DraftTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        };
        router_with_ports(vec![(
            target,
            Arc::new(DraftPorts {
                store: Arc::new(FakeStore::default()),
                data: Arc::new(FakeData),
                relocation: Arc::new(FakeRelocation),
                gpo: Arc::new(FakeGpo),
                cancel_legacy: Arc::new(FakeCancel),
                recommendation: Arc::new(FakeRecommendation),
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

    fn post(path: &str, body: &str, key: Option<&str>) -> String {
        let key_line = key
            .map(|value| format!("Idempotency-Key: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.test\r\nOrigin: https://acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assign-1\r\nx-erpx-context-permissions: people.manage,organization.manage\r\nx-erpx-context-scope: holding\r\nx-erpx-context-assignment-scope: holding\r\n{key_line}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn wire_open_save_preview_and_key_gate() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, test_router())
                    .await;
        });
        let (status, body) = http(
            addr,
            post(
                "/api/v1/holdings/acme/people/organization/drafts",
                "{}",
                Some("key-0001"),
            ),
        )
        .await;
        assert_eq!(status, 200);
        let draft_id = body["data"]["draft"]["id"].as_str().unwrap().to_owned();
        let save_body = format!(
            "{{\"expectedVersion\":1,\"definition\":{{\"items\":[],\"reason\":\"Move staff\",\"effectiveAt\":1800000000000,\"timezone\":\"Asia/Bangkok\"}}}}"
        );
        let (status, body) = http(
            addr,
            post(
                &format!("/api/v1/holdings/acme/people/organization/drafts/{draft_id}/save"),
                &save_body,
                Some("key-0002"),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["draft"]["version"], 2);
        let (status, body) = http(
            addr,
            post(
                &format!("/api/v1/holdings/acme/people/organization/drafts/{draft_id}/preview"),
                "{\"expectedVersion\":2}",
                Some("key-0003"),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(
            body["data"]["token"]
                .as_str()
                .is_some_and(|token| !token.is_empty())
        );
        let (status, body) = http(
            addr,
            post(
                "/api/v1/holdings/acme/people/organization/drafts",
                "{}",
                None,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
        server.abort();
    }
}
