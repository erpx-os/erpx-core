//! Owner-local axum ingress for the directory-access writes
//! `POST .../people/directory/{person}/invite|grant|revoke` and
//! `.../invitations/{id}/retry|revoke` (retained answers are 200
//! `{data}`). Origin fence, `Idempotency-Key` presence gate and
//! body schemas mirror the retained catch-all POST preamble.
//! IAM grant/revoke, fresh-MFA, token-secret and review-proposal
//! effects are composition ports (fail-closed by default).

use super::application::{
    DirectoryPorts, DirectoryReads, DirectoryStore, FailClosedFreshMfa, FailClosedGrant,
    FailClosedPropose, FailClosedRevoke, FailClosedToken, FreshMfaPort, GrantPort, ProposePort,
    RevokePort, TokenPort, grant_person, invite_person, retry_invitation, revoke_invitation,
    revoke_person,
};
use super::domain::{
    DirectoryActor, MAX_BODY, configuration_invalid, invalid, parse_grant, parse_revoke_body,
    valid_id, valid_slug,
};
use super::postgres::PgDirectoryAccess;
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
const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");
const CONTEXT_ASSIGNMENT_SCOPE: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-scope");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirectoryTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct DirectoryState {
    targets: BTreeMap<(String, String), (DirectoryTarget, Arc<DirectoryPorts>)>,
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
        "PEOPLE_PAYROLL_DIRECTORY_ACCESS_REQUEST_INVALID",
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

fn actor(headers: &HeaderMap) -> Result<DirectoryActor, BusinessError> {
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
    let holding_id = match unique_header(headers, CONTEXT_HOLDING)? {
        Some(value) if valid_id(value) => value.to_owned(),
        Some(_) => return Err(request_invalid()),
        None => String::new(),
    };
    let assignment_scope = match unique_header(headers, CONTEXT_ASSIGNMENT_SCOPE)? {
        Some(value) if valid_id(value) => value.to_owned(),
        Some(_) => return Err(request_invalid()),
        None if department_id.is_some() => "department".to_owned(),
        None if branch_id.is_some() => "branch".to_owned(),
        None => "holding".to_owned(),
    };
    Ok(DirectoryActor {
        holding_id,
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
        branch_id,
        department_id,
        assignment_scope,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (DirectoryTarget, Arc<DirectoryPorts>)>,
) -> Result<BTreeMap<(String, String), (DirectoryTarget, Arc<DirectoryPorts>)>, BusinessError> {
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
    configured: BTreeMap<(String, String), (DirectoryTarget, Arc<DirectoryPorts>)>,
) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/directory/{person_id}/invite",
            post(invite_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/directory/{person_id}/invitations/{invitation_id}/retry",
            post(retry_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/directory/{person_id}/invitations/{invitation_id}/revoke",
            post(revoke_invitation_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/directory/{person_id}/grant",
            post(grant_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/directory/{person_id}/revoke",
            post(revoke_h),
        )
        .with_state(Arc::new(DirectoryState {
            targets: configured,
        }))
}

/// Native router with Pg owner reads/store per Holding pool and
/// composition-bound IAM/fresh-MFA/token/propose ports. Bind
/// `FailClosed*` impls only where the identity owners are not yet
/// bound: those paths answer 503 instead of fabricating results.
pub fn router_with_ports_external(
    targets: Vec<(DirectoryTarget, DatabasePool)>,
    grant: Arc<dyn GrantPort>,
    revoke: Arc<dyn RevokePort>,
    fresh: Arc<dyn FreshMfaPort>,
    token: Arc<dyn TokenPort>,
    propose: Arc<dyn ProposePort>,
) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgDirectoryAccess::new(pool));
                (
                    target,
                    Arc::new(DirectoryPorts {
                        reads: store.clone() as Arc<dyn DirectoryReads>,
                        store: store as Arc<dyn DirectoryStore>,
                        fresh: fresh.clone(),
                        grant: grant.clone(),
                        revoke: revoke.clone(),
                        token: token.clone(),
                        propose: propose.clone(),
                    }),
                )
            })
            .collect(),
    )
}

/// Pool-only router with every composition port fail-closed.
pub fn router(targets: Vec<(DirectoryTarget, DatabasePool)>) -> Result<Router, BusinessError> {
    router_with_ports_external(
        targets,
        Arc::new(FailClosedGrant),
        Arc::new(FailClosedRevoke),
        Arc::new(FailClosedFreshMfa),
        Arc::new(FailClosedToken),
        Arc::new(FailClosedPropose),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(DirectoryTarget, Arc<DirectoryPorts>)>,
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
    ports: Arc<DirectoryPorts>,
    actor: DirectoryActor,
    key: String,
}

async fn gate(
    state: &Arc<DirectoryState>,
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

async fn invite_h(
    State(state): State<Arc<DirectoryState>>,
    Path((slug, person_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_grant(&body)?;
        if !valid_id(&person_id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "PERSON_NOT_FOUND",
                "Person not found in this workspace.",
            ));
        }
        invite_person(
            &gate.ports,
            &gate.actor,
            &person_id,
            &input,
            &gate.key,
            now_ms(),
        )
        .await
    }
    .await;
    respond(result)
}

async fn grant_h(
    State(state): State<Arc<DirectoryState>>,
    Path((slug, person_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_grant(&body)?;
        if !valid_id(&person_id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "PERSON_NOT_FOUND",
                "Person not found in this workspace.",
            ));
        }
        grant_person(&gate.ports, &gate.actor, &person_id, &input, &gate.key).await
    }
    .await;
    respond(result)
}

async fn revoke_h(
    State(state): State<Arc<DirectoryState>>,
    Path((slug, person_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let assignment_id = parse_revoke_body(&body)?;
        if !valid_id(&person_id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "PERSON_NOT_FOUND",
                "Person not found in this workspace.",
            ));
        }
        revoke_person(
            &gate.ports,
            &gate.actor,
            &person_id,
            &assignment_id,
            &gate.key,
        )
        .await
    }
    .await;
    respond(result)
}

async fn retry_h(
    State(state): State<Arc<DirectoryState>>,
    Path((slug, person_id, invitation_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let _body = body_of(request).await?;
        if !valid_id(&person_id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "PERSON_NOT_FOUND",
                "Person not found in this workspace.",
            ));
        }
        retry_invitation(
            &gate.ports,
            &gate.actor,
            &person_id,
            &invitation_id,
            &gate.key,
            now_ms(),
        )
        .await
    }
    .await;
    respond(result)
}

async fn revoke_invitation_h(
    State(state): State<Arc<DirectoryState>>,
    Path((slug, person_id, invitation_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let _body = body_of(request).await?;
        if !valid_id(&person_id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "PERSON_NOT_FOUND",
                "Person not found in this workspace.",
            ));
        }
        revoke_invitation(
            &gate.ports,
            &gate.actor,
            &person_id,
            &invitation_id,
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
        DirectoryFuture, DirectoryReads, DirectoryStore, FreshMfaPort, GrantPort, HmacTokenPort,
        ProposePort, RevokePort,
    };
    use super::super::domain::{GrantInput, GrantRequest, PersonFact};
    use super::*;
    use serde_json::json;

    struct FakeReads;
    impl DirectoryReads for FakeReads {
        fn person<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _person_id: &'a str,
        ) -> DirectoryFuture<'a, Option<PersonFact>> {
            Box::pin(async move {
                Ok(Some(PersonFact {
                    id: "person-1".into(),
                    user_id: Some("user-2".into()),
                    status: "active".into(),
                    engagement_status: "active".into(),
                    email: Some("person@example.test".into()),
                    legal_name: "Person One".into(),
                    branch_id: Some("branch-1".into()),
                    department_id: Some("dept-1".into()),
                }))
            })
        }
        fn email_exists<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _email: &'a str,
        ) -> DirectoryFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn invitation_status<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _person_id: &'a str,
            _invitation_id: &'a str,
        ) -> DirectoryFuture<'a, Option<String>> {
            Box::pin(async move { Ok(Some("revoked".into())) })
        }
        fn assignment_version<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _user_id: Option<&'a str>,
            _assignment_id: &'a str,
        ) -> DirectoryFuture<'a, Option<i64>> {
            Box::pin(async move { Ok(Some(3)) })
        }
    }

    struct FakeStore;
    impl DirectoryStore for FakeStore {
        fn reserve<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _key: &'a str,
            _operation: &'a str,
            _payload_json: &'a str,
            _record_id: &'a str,
            _now_ms: i64,
        ) -> DirectoryFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn store_invitation<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _person: &'a PersonFact,
            _input: &'a GrantInput,
            _invitation_id: &'a str,
            _token_hash: &'a str,
            _expiry: i64,
            _now_ms: i64,
        ) -> DirectoryFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn retry_delivery<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _person_id: &'a str,
            _invitation_id: &'a str,
            _now_ms: i64,
        ) -> DirectoryFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn revoke_invitation_row<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _person_id: &'a str,
            _invitation_id: &'a str,
        ) -> DirectoryFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn cancel_delivery<'a>(
            &'a self,
            _invitation_id: &'a str,
            _now_ms: i64,
        ) -> DirectoryFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct FakeFresh;
    impl FreshMfaPort for FakeFresh {
        fn fresh<'a>(&'a self, _actor: &'a DirectoryActor) -> DirectoryFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }
    struct FakeGrant;
    impl GrantPort for FakeGrant {
        fn grant<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _request: &'a GrantRequest,
            _key: &'a str,
        ) -> DirectoryFuture<'a, serde_json::Value> {
            Box::pin(async move { Ok(json!({"id": "assign-9", "version": 1})) })
        }
    }
    struct FakeRevoke;
    impl RevokePort for FakeRevoke {
        fn revoke<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _assignment_id: &'a str,
            _version: i64,
            _key: &'a str,
        ) -> DirectoryFuture<'a, serde_json::Value> {
            Box::pin(async move { Ok(json!({"id": "assign-9", "version": 4})) })
        }
    }
    struct FakePropose;
    impl ProposePort for FakePropose {
        fn propose<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _invitation_id: &'a str,
            _request: &'a GrantRequest,
        ) -> DirectoryFuture<'a, String> {
            Box::pin(async move { Ok("review-1".to_owned()) })
        }
    }

    fn test_router() -> Router {
        let target = DirectoryTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        };
        router_with_ports(vec![(
            target,
            Arc::new(DirectoryPorts {
                reads: Arc::new(FakeReads),
                store: Arc::new(FakeStore),
                fresh: Arc::new(FakeFresh),
                grant: Arc::new(FakeGrant),
                revoke: Arc::new(FakeRevoke),
                token: Arc::new(HmacTokenPort::new("test-secret".into())),
                propose: Arc::new(FakePropose),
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

    fn post(path: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.test\r\nOrigin: https://acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: admin-1\r\nx-erpx-context-assignment: assign-1\r\nx-erpx-context-holding: holding-1\r\nx-erpx-context-permissions: iam.manage\r\nIdempotency-Key: key-0001\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn wire_grant_revoke_and_invitation_retry_execute() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, test_router())
                    .await;
        });
        let grant = post(
            "/api/v1/holdings/acme/people/directory/person-1/grant",
            "{\"role\":\"employee\",\"scope\":\"branch\",\"expiresAt\":\"2026-06-01\"}",
        );
        let (status, body) = http(addr, grant).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["personId"], "person-1");

        let revoke = post(
            "/api/v1/holdings/acme/people/directory/person-1/revoke",
            "{\"assignmentId\":\"assign-9\"}",
        );
        let (status, body) = http(addr, revoke).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["version"], 4);

        let retry = post(
            "/api/v1/holdings/acme/people/directory/person-1/invitations/invite-x/retry",
            "{}",
        );
        let (status, body) = http(addr, retry).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], "queued");

        let invite = post(
            "/api/v1/holdings/acme/people/directory/person-1/invite",
            "{\"role\":\"employee\",\"scope\":\"branch\",\"expiresAt\":\"2026-06-01\"}",
        );
        let (status, body) = http(addr, invite).await;
        // The fake person is already linked, so the retained
        // ACCOUNT_ALREADY_LINKED gate fires through the wire.
        assert_eq!(status, 409);
        assert_eq!(body["error"]["code"], "ACCOUNT_ALREADY_LINKED");
        server.abort();
    }
}
