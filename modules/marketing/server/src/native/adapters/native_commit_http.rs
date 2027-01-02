//! Owner-local axum ingress for the native Marketing workflow commit.
//!
//! Unlike the existing statement-level command route, this route carries the
//! workflow receipt envelope (operation, record id, replay fingerprint, result
//! and authority). The owner backend executes the admitted statement family and
//! writes the receipt/audit/outbox ledger in one serializable owner unit. No
//! caller SQL is admitted and no TypeScript fallback exists.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeFollowup {
    pub kind: String,
    pub values: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeCommitCommand {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
    #[serde(default)]
    pub statements: Vec<NativeFollowup>,
}

pub type NativeCommitFuture<'a> =
    Pin<Box<dyn Future<Output = Result<NativeCommitResponse, BusinessError>> + Send + 'a>>;

pub struct NativeCommitRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a NativeCommitCommand,
    pub key: &'a CommandKey,
}

#[derive(Clone, Debug)]
pub struct NativeCommitResponse {
    pub data: Value,
    pub context: Value,
}

impl NativeCommitResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait NativeCommitBackend: Send + Sync {
    fn execute<'a>(&'a self, request: NativeCommitRequest<'a>) -> NativeCommitFuture<'a>;
}

#[derive(Clone)]
pub struct NativeCommitTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn NativeCommitBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), NativeCommitTarget>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid("MARKETING_NATIVE_COMMIT_INVALID", "Use one bounded native Marketing commit.")
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn error_response(error: BusinessError) -> Response {
    (
        match error.kind {
            FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
            FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
            FailureKind::Forbidden => StatusCode::FORBIDDEN,
            FailureKind::NotFound => StatusCode::NOT_FOUND,
            FailureKind::Conflict => StatusCode::CONFLICT,
            FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        },
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}
fn bounded(value: Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response.headers_mut().insert(name, HeaderValue::from_static(value));
    }
    response
}
fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first.map(|value| value.to_str().map_err(|_| invalid())).transpose()
}

fn actor_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MARKETING_ACTOR_SCOPE_FORBIDDEN",
        "The requested scope is outside the current actor context.",
    )
}

fn authority_node<'a>(authority: &'a Value, field: &str) -> Option<Option<&'a str>> {
    match authority.get(field) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) => Some(Some(text.as_str())),
        Some(_) => None,
    }
}

pub fn check_actor_authority(
    command: &NativeCommitCommand,
    actor: &crate::native::adapters::actor_context::ActorContext,
) -> Result<(), BusinessError> {
    actor.require_user()?;
    actor.require_assignment()?;
    match authority_node(&command.authority, "companyId") {
        Some(Some(company)) if company == actor.company_id => {}
        _ => return Err(actor_forbidden()),
    }
    if authority_node(&command.authority, "branchId") != Some(actor.branch_id.as_deref()) {
        return Err(actor_forbidden());
    }
    if authority_node(&command.authority, "departmentId")
        != Some(actor.department_id.as_deref())
    {
        return Err(actor_forbidden());
    }
    match authority_node(&command.authority, "assignmentId") {
        Some(Some(assignment)) if Some(assignment) == actor.assignment_id.as_deref() => {}
        _ => return Err(actor_forbidden()),
    }
    match authority_node(&command.authority, "userId") {
        Some(Some(user)) if Some(user) == actor.user_id.as_deref() => {}
        _ => return Err(actor_forbidden()),
    }
    if let Some(index) = crate::native::adapters::native_command_sql::company_bind(&command.kind)
        && command.values.get(index).and_then(Value::as_str) != Some(&actor.company_id)
    {
        return Err(actor_forbidden());
    }
    for followup in &command.statements {
        if let Some(index) = crate::native::adapters::native_command_sql::company_bind(&followup.kind)
            && followup.values.get(index).and_then(Value::as_str) != Some(&actor.company_id)
        {
            return Err(actor_forbidden());
        }
    }
    Ok(())
}

/// Admit a command only when every statement is owner-authored, arity matches
/// and the workflow envelope is bounded. The same admission runs in the
/// application before any write reaches Postgres.
pub fn admit(command: &NativeCommitCommand) -> Result<(), BusinessError> {
    let statement = crate::native::adapters::native_command_sql::statement(&command.kind).ok_or_else(invalid)?;
    if !(crate::native::adapters::native_command_sql::is_write(&command.kind)
        || command.kind == crate::native::adapters::native_command_sql::COMMAND_RECEIPT_KIND)
        || statement.scope != "holding"
        || command.values.len() != statement.bind_count
        || command.values.len() > 64
    {
        return Err(invalid());
    }
    if command.operation.is_empty()
        || command.operation.chars().count() > 180
        || !command.operation.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        || command.record_id.is_empty()
        || command.record_id.chars().count() > 200
        || command.record_id.bytes().any(|b| b.is_ascii_control())
        || command.request_hash.chars().count() != 64
        || !command.request_hash.bytes().all(|b| b.is_ascii_hexdigit())
        || !command.authority.is_object()
        || command.result.to_string().chars().count() > 64 * 1024
        || command.authority.to_string().chars().count() > 16 * 1024
    {
        return Err(invalid());
    }
    if command.statements.len() > 64 {
        return Err(invalid());
    }
    for followup in &command.statements {
        let next = crate::native::adapters::native_command_sql::statement(&followup.kind).ok_or_else(invalid)?;
        if !crate::native::adapters::native_command_sql::is_write(&followup.kind)
            || next.scope != "holding"
            || followup.values.len() != next.bind_count
            || followup.values.len() > 64
        {
            return Err(invalid());
        }
    }
    Ok(())
}

async fn commit(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let host = unique(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = state.targets.get(&(host.to_owned(), slug.clone())).ok_or_else(missing)?;
        if unique(&headers, ORIGIN_HEADER)?.is_some_and(|value| value != target.origin) {
            return Err(BusinessError::new(FailureKind::Forbidden, "ORIGIN_FORBIDDEN", "Use the application origin."));
        }
        let actor = crate::native::adapters::actor_context::ActorContext::required(&headers, true)?;
        let key = unique(&headers, KEY_HEADER)?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key."))
            .and_then(CommandKey::new)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT).await.map_err(|_| invalid())?;
        let command: NativeCommitCommand = serde_json::from_slice(&body).map_err(|_| invalid())?;
        admit(&command)?;
        check_actor_authority(&command, &actor)?;
        target.backend.execute(NativeCommitRequest {
            host,
            holding_slug: &slug,
            headers: &headers,
            command: &command,
            key: &key,
        }).await
    }
    .await;
    match result {
        Ok(value) => bounded(value.value()),
        Err(error) => error_response(error),
    }
}

pub fn native_commit_router(targets: Vec<NativeCommitTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || !target.origin.starts_with("https://")
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(invalid());
        }
    }
    if configured.is_empty() {
        return Err(invalid());
    }
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/marketing/native-command-commit", post(commit))
        .with_state(Arc::new(AppState { targets: configured })))
}

pub(crate) fn context_header(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    headers.get(name).and_then(|value| value.to_str().ok()).filter(|value| !value.is_empty())
}

pub(crate) const CONTEXT_COMPANY_HEADER: HeaderName = CONTEXT_COMPANY;
pub(crate) const CONTEXT_USER_HEADER: HeaderName = CONTEXT_USER;
pub(crate) const CONTEXT_ASSIGNMENT_HEADER: HeaderName = CONTEXT_ASSIGNMENT;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn command() -> NativeCommitCommand {
        NativeCommitCommand {
            kind: "marketing_stmt_6".to_owned(),
            values: vec![json!("id"), json!("c"), json!("camp"), json!("line"), json!("evidence"), json!("reviewer"), json!(1)],
            now: 1,
            operation: "marketing.campaign.link-cost".to_owned(),
            record_id: "campaign-cost-key".to_owned(),
            request_hash: "a".repeat(64),
            result: json!({"id":"campaign-cost-key","version":1}),
            authority: json!({"companyId":"c"}),
            statements: Vec::new(),
        }
    }

    #[test]
    fn actor_authority_must_match_headers_and_company_bind() {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", "c"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-assignment", "assignment-1"),
        ] {
            headers.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        let actor =
            crate::native::adapters::actor_context::ActorContext::required(&headers, true).unwrap();
        let mut matching = command();
        matching.authority = json!({"companyId":"c","userId":"user-1","assignmentId":"assignment-1","branchId":null,"departmentId":null});
        assert!(check_actor_authority(&matching, &actor).is_ok());
        let mut without_user = command();
        without_user.authority = json!({"companyId":"c","assignmentId":"assignment-1","branchId":null,"departmentId":null});
        assert_eq!(
            check_actor_authority(&without_user, &actor).unwrap_err().code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
        matching.authority =
            json!({"companyId":"other","assignmentId":"assignment-1","branchId":null,"departmentId":null});
        assert_eq!(
            check_actor_authority(&matching, &actor).unwrap_err().code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
        let mut foreign_values = command();
        foreign_values.authority =
            json!({"companyId":"c","userId":"user-1","assignmentId":"assignment-1","branchId":null,"departmentId":null});
        foreign_values.values[1] = json!("other");
        assert!(check_actor_authority(&foreign_values, &actor).is_err());
        let mut followup = command();
        followup.authority =
            json!({"companyId":"c","userId":"user-1","assignmentId":"assignment-1","branchId":null,"departmentId":null});
        followup.statements = vec![NativeFollowup {
            kind: "marketing_stmt_2".to_owned(),
            values: vec![
                json!("candidate-1"),
                json!("other"),
                json!(null),
                json!(null),
                json!("form-1"),
                json!(1),
                json!("name"),
                json!("detail"),
                json!("consent"),
                json!(null),
                json!(null),
                json!(1),
                json!(1),
            ],
        }];
        assert_eq!(
            check_actor_authority(&followup, &actor).unwrap_err().code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
        followup.statements[0].values[1] = json!("c");
        assert!(check_actor_authority(&followup, &actor).is_ok());
    }

    #[test]
    fn admits_a_bounded_workflow_commit() {
        assert!(admit(&command()).is_ok());
    }

    #[test]
    fn rejects_missing_or_mismatched_envelope() {
        let mut wrong = command();
        wrong.request_hash = "not-a-digest".to_owned();
        assert!(admit(&wrong).is_err());
        let mut wrong_arity = command();
        wrong_arity.values.pop();
        assert!(admit(&wrong_arity).is_err());
        let mut read = command();
        read.kind = "marketing_campaigns_read".to_owned();
        assert!(admit(&read).is_err());
    }

    #[test]
    fn envelope_text_bounds_count_unicode_scalars() {
        let mut wide = command();
        wide.authority = json!({"companyId": "é".repeat(16_368)});
        assert_eq!(wide.authority.to_string().chars().count(), 16_384);
        assert!(wide.authority.to_string().len() > 16 * 1024);
        assert!(admit(&wide).is_ok());
        let mut over = command();
        over.authority = json!({"companyId": "é".repeat(16_369)});
        assert_eq!(over.authority.to_string().chars().count(), 16_385);
        assert!(admit(&over).is_err());
        let mut wide_result = command();
        wide_result.result = json!({"note": "é".repeat(65_525)});
        assert_eq!(wide_result.result.to_string().chars().count(), 64 * 1024);
        assert!(admit(&wide_result).is_ok());
    }
}
