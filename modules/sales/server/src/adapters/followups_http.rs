//! Owner-local HTTP ingress for native Sales customer follow-up commands.
//!
//! Transport facts only: registered Host/Holding target, exact Origin,
//! Idempotency-Key, bounded exact JSON input and business-error mapping. Current
//! Account/Holding authority, purchase capability and the serializable owner
//! unit remain composition responsibilities supplied through the backend trait.
use crate::adapters::native_r3_followup_workspace::{AuthorizedFollowupWorkspace, WorkspaceQuery};
use crate::domain::followups::{
    ChangeFollowup, CreateFollowup, FollowupAction, request_invalid, source_changed,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 16 * 1024;
const COMMAND_KEY_MAX: usize = 200;

pub type FollowupHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub type FollowupWorkspaceHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<AuthorizedFollowupWorkspace, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum FollowupHttpCommand {
    Create { input: CreateFollowup },
    Change { id: String, input: ChangeFollowup },
}

pub struct FollowupHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub idempotency_key: String,
    pub command: FollowupHttpCommand,
}

#[derive(Clone, Debug)]
pub struct FollowupHttpResponse {
    /// Exact `{id,version,status}` receipt.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

impl FollowupHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({ "data": self.data, "context": self.context })
    }
}

pub trait FollowupHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: FollowupHttpRequest<'a>,
    ) -> FollowupHttpFuture<'a, FollowupHttpResponse>;

    /// Native follow-up workspace read. Composition delegates to the
    /// `native_r3_followup_workspace` backend (same host/slug/headers/query
    /// signature); the default fails closed until that override is wired.
    fn workspace<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
        _query: &'a WorkspaceQuery,
    ) -> FollowupWorkspaceHttpFuture<'a> {
        Box::pin(async { Err(workspace_unavailable()) })
    }
}

pub struct FollowupHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FollowupHttpBackend>,
}

struct FollowupHttpState {
    targets: BTreeMap<(String, String), FollowupHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FollowupHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn workspace_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_FOLLOWUP_WORKSPACE_UNAVAILABLE",
        "The native customer follow-up workspace read is unavailable.",
    )
}

#[cfg(test)]
fn valid_order_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value
            .chars()
            .any(|char| char.is_control() || matches!(char, '/' | '\\' | '?' | '#'))
}

/// Workspace view shape the TS route forwarder accepts: exact key subset,
/// required view keys, array/boolean/object types (its `purchase` is optional).
#[cfg(test)]
fn valid_workspace(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.keys().all(|key| {
            [
                "order",
                "items",
                "recipients",
                "canCreate",
                "canManage",
                "userId",
                "purchase",
            ]
            .contains(&key.as_str())
        }) && [
            "order",
            "items",
            "recipients",
            "canCreate",
            "canManage",
            "userId",
        ]
        .iter()
        .all(|key| object.contains_key(*key))
            && object
                .get("order")
                .is_some_and(|value| value.is_null() || value.is_object())
            && object.get("items").is_some_and(Value::is_array)
            && object.get("recipients").is_some_and(Value::is_array)
            && object.get("canCreate").is_some_and(Value::is_boolean)
            && object.get("canManage").is_some_and(Value::is_boolean)
            && object
                .get("userId")
                .and_then(Value::as_str)
                .is_some_and(|value| !value.is_empty() && value.chars().count() <= 200)
            && object.get("purchase").map_or(true, Value::is_object)
    })
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}

fn text<'a>(
    object: &'a serde_json::Map<String, Value>,
    key: &str,
) -> Result<&'a str, BusinessError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(request_invalid)
}

fn integer(
    object: &serde_json::Map<String, Value>,
    key: &str,
    min: i64,
    max: i64,
) -> Result<i64, BusinessError> {
    object
        .get(key)
        .and_then(Value::as_i64)
        .filter(|value| (*value >= min) && (*value <= max))
        .ok_or_else(request_invalid)
}

fn parse_create(body: &[u8]) -> Result<CreateFollowup, BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
    let object = value
        .as_object()
        .filter(|object| {
            object.len() == 5
                && [
                    "orderId",
                    "expectedVersion",
                    "ownerId",
                    "dueDate",
                    "nextAction",
                ]
                .iter()
                .all(|key| object.contains_key(*key))
        })
        .ok_or_else(request_invalid)?;
    CreateFollowup {
        order_id: text(object, "orderId")?.to_owned(),
        expected_version: integer(object, "expectedVersion", 1, i64::MAX)?,
        owner_id: text(object, "ownerId")?.to_owned(),
        due_date: text(object, "dueDate")?.to_owned(),
        next_action: text(object, "nextAction")?.to_owned(),
    }
    .validate()
}

fn parse_change(body: &[u8]) -> Result<ChangeFollowup, BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
    let object = value.as_object().ok_or_else(request_invalid)?;
    let action = FollowupAction::parse(text(object, "action")?).ok_or_else(request_invalid)?;
    let expected_keys = if action == FollowupAction::Reassign {
        5
    } else {
        3
    };
    if object.len() != expected_keys
        || !object.contains_key("expectedVersion")
        || !object.contains_key("reason")
    {
        return Err(request_invalid());
    }
    ChangeFollowup {
        action,
        expected_version: integer(object, "expectedVersion", 1, i64::MAX)?,
        owner_id: object
            .get("ownerId")
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(request_invalid)
            })
            .transpose()?,
        due_date: object
            .get("dueDate")
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(request_invalid)
            })
            .transpose()?,
        reason: text(object, "reason")?.to_owned(),
    }
    .validate()
}

fn valid_receipt(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == 3
            && ["id", "version", "status"]
                .iter()
                .all(|key| object.contains_key(*key))
            && object
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|value| !value.is_empty() && value.chars().count() <= 200)
            && object
                .get("version")
                .and_then(Value::as_i64)
                .is_some_and(|value| value >= 1)
            && object
                .get("status")
                .and_then(Value::as_str)
                .is_some_and(|value| matches!(value, "open" | "completed" | "cancelled"))
    })
}

fn status_code(kind: FailureKind) -> StatusCode {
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
        status_code(error.kind),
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
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

impl FollowupHttpState {
    pub fn new(targets: Vec<FollowupHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "CUSTOMER_FOLLOWUP_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    fn content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
        let content_type = unique_header(headers, "content-type")?
            .ok_or_else(request_invalid)?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(request_invalid());
        }
        Ok(())
    }

    fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
        let raw = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        let key = CommandKey::new(raw)?;
        if key.as_str().chars().count() > COMMAND_KEY_MAX {
            return Err(request_invalid());
        }
        Ok(key.as_str().to_owned())
    }

    pub async fn create(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self.create_inner(headers, holding_slug, query, body).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn create_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let input = parse_create(body)?;
        let response = target
            .target
            .backend
            .execute(FollowupHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                idempotency_key: key,
                command: FollowupHttpCommand::Create { input },
            })
            .await?;
        if !valid_receipt(&response.data) || !response.context.is_object() {
            return Err(source_changed());
        }
        Ok(response.value())
    }

    pub async fn change(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .change_inner(headers, holding_slug, id, query, body)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn change_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        let id = RecordId::new(id)
            .map(|value| value.as_str().to_owned())
            .map_err(|_| request_invalid())?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let input = parse_change(body)?;
        let response = target
            .target
            .backend
            .execute(FollowupHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                idempotency_key: key,
                command: FollowupHttpCommand::Change { id, input },
            })
            .await?;
        if !valid_receipt(&response.data) || !response.context.is_object() {
            return Err(source_changed());
        }
        Ok(response.value())
    }

    #[cfg(test)]
    pub async fn workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self.workspace_inner(headers, holding_slug, query).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    #[cfg(test)]
    async fn workspace_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let query = WorkspaceQuery::from_query(query);
        if let Some(order_id) = query.order_id.as_deref() {
            if !valid_order_id(order_id) {
                return Err(request_invalid());
            }
        }
        let target = self.target(headers, holding_slug)?;
        let AuthorizedFollowupWorkspace { data, purchase } = target
            .target
            .backend
            .workspace(target.host, &target.target.holding_slug, headers, &query)
            .await?;
        if !valid_workspace(&data) {
            return Err(source_changed());
        }
        let mut data = data;
        if let Some(purchase) = purchase {
            let new_work = purchase
                .get("newWork")
                .and_then(Value::as_bool)
                .ok_or_else(request_invalid)?;
            let object = data.as_object_mut().ok_or_else(request_invalid)?;
            let can_create = object
                .get("canCreate")
                .and_then(Value::as_bool)
                .ok_or_else(request_invalid)?;
            object.insert("canCreate".to_owned(), Value::Bool(can_create && new_work));
            object.insert("purchase".to_owned(), purchase);
        }
        // Exact envelope the TS route forwarder accepts: one `data` key.
        Ok(serde_json::json!({ "data": data }))
    }
}

pub fn customer_followups_router(
    targets: Vec<FollowupHttpTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/customer-followups",
            post(create_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/customer-followups/{followup_id}",
            post(change_handler),
        )
        .with_state(Arc::new(FollowupHttpState::new(targets)?)))
}

async fn create_handler(
    State(state): State<Arc<FollowupHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .create(&parts.headers, &slug, parts.uri.query(), &body)
        .await
}

async fn change_handler(
    State(state): State<Arc<FollowupHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .change(&parts.headers, &slug, &id, parts.uri.query(), &body)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Probe {
        data: Option<Value>,
        purchase: Option<Value>,
    }

    impl Probe {
        fn failing() -> Self {
            Self {
                data: None,
                purchase: None,
            }
        }
    }

    impl FollowupHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            _request: FollowupHttpRequest<'a>,
        ) -> FollowupHttpFuture<'a, FollowupHttpResponse> {
            Box::pin(async { Err(workspace_unavailable()) })
        }

        fn workspace<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
            _query: &'a WorkspaceQuery,
        ) -> FollowupWorkspaceHttpFuture<'a> {
            let data = self.data.clone();
            let purchase = self.purchase.clone();
            Box::pin(async move {
                Ok(AuthorizedFollowupWorkspace {
                    data: data.ok_or_else(workspace_unavailable)?,
                    purchase,
                })
            })
        }
    }

    fn state(probe: Probe) -> FollowupHttpState {
        FollowupHttpState::new(vec![FollowupHttpTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: Arc::new(probe),
        }])
        .unwrap()
    }

    fn headers(host: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_str(host).unwrap());
        headers
    }

    fn view() -> Value {
        serde_json::json!({
            "order": null,
            "items": [],
            "recipients": [],
            "canCreate": true,
            "canManage": false,
            "userId": "manager",
        })
    }

    async fn body(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn workspace_returns_the_exact_data_envelope_with_purchase_gate() {
        let state = state(Probe {
            data: Some(view()),
            purchase: Some(serde_json::json!({
                "newWork": false,
                "settleExisting": true,
                "history": true,
                "revision": "r1",
            })),
        });
        let (status, value) = body(
            state
                .workspace(
                    &headers("acme.example.test"),
                    "acme",
                    Some("orderId=order-1"),
                )
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value.as_object().unwrap().len(), 1);
        assert_eq!(value["data"]["canCreate"], false);
        assert_eq!(value["data"]["purchase"]["revision"], "r1");
        assert_eq!(value["data"]["userId"], "manager");
    }

    #[tokio::test]
    async fn workspace_without_override_fails_closed() {
        let state = state(Probe::failing());
        let (status, value) = body(
            state
                .workspace(&headers("acme.example.test"), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "CUSTOMER_FOLLOWUP_WORKSPACE_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn workspace_rejects_bad_order_id_and_unknown_target() {
        let state = state(Probe {
            data: Some(view()),
            purchase: None,
        });
        let (status, _) = body(
            state
                .workspace(&headers("acme.example.test"), "acme", Some("orderId=a%2Fb"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let (status, value) = body(
            state
                .workspace(&headers("other.example.test"), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
    }

    // The collection GET is owned by the separately mounted
    // native_r3_followup_workspace router; registering it here too would
    // duplicate the merged GET route in composition. This router stays
    // POST-only and `workspace_inner` remains the fail-closed seam.
    #[test]
    fn workspace_router_builds_without_duplicate_get_route() {
        assert!(
            customer_followups_router(vec![FollowupHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(Probe::failing()),
            }])
            .is_ok()
        );
    }
}
