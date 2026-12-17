use crate::application::supplementary_menu::{
    MenuPublishGate, MenuPublishInput, SupplementaryMenuPorts, parse_menu_definition,
    publish_initial_menu_definition, publish_menu_definition,
};
use crate::domain::menu_impact::MenuHumanDecision;
use crate::domain::supplementary_menu::MenuDefinition;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 128 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type SupplementaryMenuHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct MenuPublishContext {
    pub actor_id: Option<String>,
    pub company_id: String,
    pub has_publish_permission: bool,
    pub approved_extension_fields: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuPublishHttpInput {
    pub draft: Value,
    pub decision: MenuHumanDecision,
    pub version_in_use: i64,
}

pub struct SupplementaryMenuPublishHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub input: MenuPublishHttpInput,
}

pub struct SupplementaryMenuPendingReviewHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub menu_id: &'a str,
}

pub trait SupplementaryMenuHttpBackend: Send + Sync {
    fn publish_initial<'a>(
        &'a self,
        request: SupplementaryMenuPublishHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate>;

    fn publish<'a>(
        &'a self,
        request: SupplementaryMenuPublishHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate>;

    fn pending_review<'a>(
        &'a self,
        request: SupplementaryMenuPendingReviewHttpRequest<'a>,
    ) -> SupplementaryMenuHttpFuture<'a, Option<(MenuDefinition, MenuPublishGate)>>;
}

pub struct SupplementaryMenuHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn SupplementaryMenuHttpBackend>,
}

struct SupplementaryMenuHttpState {
    targets: BTreeMap<(String, String), SupplementaryMenuHttpTarget>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "SUPPLEMENTARY_MENU_REQUEST_INVALID",
        "Use one bounded supplementary menu request.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "MENU_PUBLISH_UNAUTHENTICATED",
        "Sign in before publishing a supplementary menu.",
    )
}

fn company_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_PUBLISH_COMPANY_MISMATCH",
        "The supplementary menu belongs to another Company scope.",
    )
}

fn pending_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENU_PUBLISH_PENDING_NOT_FOUND",
        "No pending supplementary menu review exists for this menu.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "SUPPLEMENTARY_MENU_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| invalid())?;
    if values.next().is_some() {
        return Err(invalid());
    }
    Ok(first)
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.len())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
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

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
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

fn target<'a>(
    state: &'a SupplementaryMenuHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a SupplementaryMenuHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, ORIGIN_HEADER)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(forbidden()),
    }
    .map(|()| target)
}

fn parse_publish_input(body: &Value, initial: bool) -> Result<MenuPublishHttpInput, BusinessError> {
    let object = body.as_object().ok_or_else(invalid)?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if !keys.is_subset(&BTreeSet::from(["draft", "decision", "versionInUse"])) {
        return Err(invalid());
    }
    let draft = object
        .get("draft")
        .filter(|value| value.is_object())
        .ok_or_else(invalid)?
        .clone();
    let decision_text = object
        .get("decision")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let decision: MenuHumanDecision =
        serde_json::from_value(Value::String(decision_text.to_owned())).map_err(|_| invalid())?;
    let version_in_use = match object.get("versionInUse") {
        Some(value) => value.as_i64().ok_or_else(invalid)?,
        None if initial => 0,
        None => return Err(invalid()),
    };
    if version_in_use < 0 {
        return Err(invalid());
    }
    Ok(MenuPublishHttpInput {
        draft,
        decision,
        version_in_use,
    })
}

fn require_actor<P: SupplementaryMenuPorts>(context: &MenuPublishContext) -> Result<(), P::Error> {
    let actor = context
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if actor.is_none() || context.company_id.trim().is_empty() {
        return Err(unauthenticated().into());
    }
    Ok(())
}

fn publish_input(context: &MenuPublishContext, input: &MenuPublishHttpInput) -> MenuPublishInput {
    MenuPublishInput {
        draft: input.draft.clone(),
        approved_extension_fields: context.approved_extension_fields.clone(),
        decision: input.decision,
        actor_id: context.actor_id.clone(),
        has_publish_permission: context.has_publish_permission,
        version_in_use: input.version_in_use,
    }
}

pub async fn publish_initial_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    input: &MenuPublishHttpInput,
) -> Result<MenuPublishGate, P::Error> {
    require_actor::<P>(context)?;
    let draft = parse_menu_definition(&input.draft, &context.approved_extension_fields)?;
    if draft.company_id != context.company_id {
        return Err(company_mismatch().into());
    }
    publish_initial_menu_definition(ports, &publish_input(context, input)).await
}

pub async fn publish_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    input: &MenuPublishHttpInput,
) -> Result<MenuPublishGate, P::Error> {
    require_actor::<P>(context)?;
    let draft = parse_menu_definition(&input.draft, &context.approved_extension_fields)?;
    if draft.company_id != context.company_id {
        return Err(company_mismatch().into());
    }
    publish_menu_definition(ports, &publish_input(context, input)).await
}

pub async fn pending_review_http<P: SupplementaryMenuPorts>(
    ports: &mut P,
    context: &MenuPublishContext,
    menu_id: &str,
) -> Result<Option<(MenuDefinition, MenuPublishGate)>, P::Error> {
    require_actor::<P>(context)?;
    ports.pending_review(menu_id, &context.company_id).await
}

pub fn supplementary_menu_http_router(
    targets: Vec<SupplementaryMenuHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/publish-initial",
            post(publish_initial),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/publish",
            post(publish),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/{menu_id}/pending-review",
            get(pending_review),
        )
        .with_state(Arc::new(SupplementaryMenuHttpState {
            targets: configured,
        })))
}

async fn decode_publish(
    request: Request,
    initial: bool,
) -> Result<MenuPublishHttpInput, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    parse_publish_input(&body, initial)
}

async fn publish_initial(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let input = decode_publish(request, true).await?;
        let gate = target
            .backend
            .publish_initial(SupplementaryMenuPublishHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: key.as_str(),
                input,
            })
            .await?;
        Ok(serde_json::json!({"data": serde_json::to_value(gate).map_err(|_| invalid())?}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn publish(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let input = decode_publish(request, false).await?;
        let gate = target
            .backend
            .publish(SupplementaryMenuPublishHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: key.as_str(),
                input,
            })
            .await?;
        Ok(serde_json::json!({"data": serde_json::to_value(gate).map_err(|_| invalid())?}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn pending_review(
    State(state): State<Arc<SupplementaryMenuHttpState>>,
    Path((slug, menu_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if menu_id.is_empty() || menu_id.len() > 180 || menu_id.chars().any(char::is_control) {
            return Err(invalid());
        }
        let found = target
            .backend
            .pending_review(SupplementaryMenuPendingReviewHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                menu_id: &menu_id,
            })
            .await?
            .ok_or_else(pending_not_found)?;
        Ok(serde_json::json!({"data": {
            "definition": serde_json::to_value(found.0).map_err(|_| invalid())?,
            "gate": serde_json::to_value(found.1).map_err(|_| invalid())?
        }}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::supplementary_menu::MenuDraftRecord;
    use crate::domain::supplementary_menu::MenuDefinitionState;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct Fake {
        published: Option<MenuDefinition>,
        published_gate: Option<MenuPublishGate>,
        pending: Option<(MenuDefinition, MenuPublishGate)>,
        draft: Option<MenuDraftRecord>,
    }

    impl SupplementaryMenuPorts for Fake {
        type Error = BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            Ok(self
                .published
                .clone()
                .filter(|value| value.id == menu_id && value.company_id == company_id))
        }

        async fn pending_review(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
            Ok(self
                .pending
                .clone()
                .filter(|(value, _)| value.id == menu_id && value.company_id == company_id))
        }

        async fn save_pending_review(
            &mut self,
            draft: &MenuDefinition,
            gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.pending = Some((draft.clone(), gate.clone()));
            Ok(())
        }

        async fn save_published(
            &mut self,
            value: &MenuDefinition,
            gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.published = Some(value.clone());
            self.published_gate = Some(gate.clone());
            Ok(())
        }

        async fn save_draft(
            &mut self,
            draft: &MenuDraftRecord,
        ) -> Result<(), BusinessError> {
            self.draft = Some(draft.clone());
            Ok(())
        }

        async fn load_draft(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, BusinessError> {
            Ok(self
                .draft
                .clone()
                .filter(|value| {
                    value.definition.id == menu_id && value.definition.company_id == company_id
                }))
        }
    }

    struct Backend {
        store: Arc<tokio::sync::Mutex<Fake>>,
        context: Arc<tokio::sync::Mutex<MenuPublishContext>>,
        keys: Arc<Mutex<Vec<String>>>,
    }

    impl SupplementaryMenuHttpBackend for Backend {
        fn publish_initial<'a>(
            &'a self,
            request: SupplementaryMenuPublishHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
            Box::pin(async move {
                self.keys.lock().unwrap().push(request.key.to_owned());
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                publish_initial_http(&mut *store, &context, &request.input).await
            })
        }

        fn publish<'a>(
            &'a self,
            request: SupplementaryMenuPublishHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, MenuPublishGate> {
            Box::pin(async move {
                self.keys.lock().unwrap().push(request.key.to_owned());
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                publish_http(&mut *store, &context, &request.input).await
            })
        }

        fn pending_review<'a>(
            &'a self,
            request: SupplementaryMenuPendingReviewHttpRequest<'a>,
        ) -> SupplementaryMenuHttpFuture<'a, Option<(MenuDefinition, MenuPublishGate)>> {
            Box::pin(async move {
                let context = self.context.lock().await.clone();
                let mut store = self.store.lock().await;
                pending_review_http(&mut *store, &context, request.menu_id).await
            })
        }
    }

    fn context() -> MenuPublishContext {
        MenuPublishContext {
            actor_id: Some("editor-1".to_owned()),
            company_id: "company".to_owned(),
            has_publish_permission: true,
            approved_extension_fields: ["shift.note".to_owned(), "shift.extra".to_owned()]
                .into_iter()
                .collect(),
        }
    }

    fn draft(version: i64, title: &str, required: bool, collection: &str) -> Value {
        serde_json::json!({
            "id": "menu-shift-record",
            "companyId": "company",
            "title": title,
            "version": version,
            "storage": {"collection": collection},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": required,
                 "extensionField": "shift.note"}
            ]
        })
    }

    fn publish_body(draft: Value, decision: &str, version_in_use: i64) -> String {
        serde_json::json!({"draft": draft, "decision": decision, "versionInUse": version_in_use})
            .to_string()
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    fn post(path: &str, key: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn get_pending(menu_id: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/agent/supplementary-menus/{menu_id}/pending-review HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n"
        )
    }

    async fn reread_published(store: &Arc<tokio::sync::Mutex<Fake>>) -> Option<MenuDefinition> {
        store
            .lock()
            .await
            .published("menu-shift-record", "company")
            .await
            .unwrap()
    }

    #[test]
    fn configuration_requires_distinct_exact_holdings() {
        let backend: Arc<dyn SupplementaryMenuHttpBackend> = Arc::new(Backend {
            store: Arc::new(tokio::sync::Mutex::new(Fake {
                published: None,
                published_gate: None,
                pending: None,
                draft: None,
            })),
            context: Arc::new(tokio::sync::Mutex::new(context())),
            keys: Arc::new(Mutex::new(Vec::new())),
        });
        let target = || SupplementaryMenuHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(supplementary_menu_http_router(vec![target()]).is_ok());
        assert!(supplementary_menu_http_router(vec![target(), target()]).is_err());
        assert!(
            supplementary_menu_http_router(vec![SupplementaryMenuHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[test]
    fn parse_rejects_client_actor_company_and_permission_claims() {
        let base = serde_json::json!({
            "draft": draft(1, "Shift record", true, "ext_shift_records"),
            "decision": "publish-approved",
            "versionInUse": 0
        });
        assert!(parse_publish_input(&base, false).is_ok());
        for field in ["actorId", "companyId", "hasPublishPermission"] {
            let mut claimed = base.clone();
            claimed[field] = serde_json::json!("forged");
            assert!(parse_publish_input(&claimed, false).is_err(), "{field}");
        }
        let bad_decision = serde_json::json!({
            "draft": draft(1, "Shift record", true, "ext_shift_records"),
            "decision": "approve-please",
            "versionInUse": 0
        });
        assert!(parse_publish_input(&bad_decision, false).is_err());
        let missing_version = serde_json::json!({
            "draft": draft(2, "Shift notes", true, "ext_shift_records"),
            "decision": "publish-approved"
        });
        assert!(parse_publish_input(&missing_version, false).is_err());
        assert!(parse_publish_input(&missing_version, true).is_ok());
    }

    #[tokio::test]
    async fn http_publish_flow_gates_and_persists_through_ports() {
        let store = Arc::new(tokio::sync::Mutex::new(Fake {
            published: None,
            published_gate: None,
            pending: None,
            draft: None,
        }));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn SupplementaryMenuHttpBackend> = Arc::new(Backend {
            store: store.clone(),
            context: ctx.clone(),
            keys: keys.clone(),
        });
        let router = supplementary_menu_http_router(vec![SupplementaryMenuHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let initial_path = "/api/v1/holdings/acme/agent/supplementary-menus/publish-initial";
        let publish_path = "/api/v1/holdings/acme/agent/supplementary-menus/publish";

        let pending = publish_body(
            draft(1, "Shift record", true, "ext_shift_records"),
            "pending",
            0,
        );
        let (status, body) = http(addr, post(initial_path, "menu-key-1", &pending)).await;
        assert_eq!(status, 403);
        assert_eq!(
            body["error"]["code"],
            "MENU_PUBLISH_INITIAL_AWAITING_DECISION"
        );
        assert!(reread_published(&store).await.is_none());

        ctx.lock().await.has_publish_permission = false;
        let approved = publish_body(
            draft(1, "Shift record", true, "ext_shift_records"),
            "publish-approved",
            0,
        );
        let (status, body) = http(addr, post(initial_path, "menu-key-2", &approved)).await;
        assert_eq!(status, 403);
        assert_eq!(
            body["error"]["code"],
            "MENU_PUBLISH_INITIAL_MISSING_PERMISSION"
        );
        assert!(reread_published(&store).await.is_none());
        ctx.lock().await.has_publish_permission = true;

        let (status, body) = http(addr, post(initial_path, "menu-key-3", &approved)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "allowed");
        assert_eq!(body["data"]["reason"], "approved-to-publish");
        assert_eq!(body["data"]["assessment"]["publishedVersion"], 0);
        let saved = reread_published(&store).await.unwrap();
        assert_eq!(saved.version, 1);
        assert_eq!(saved.state, MenuDefinitionState::Published);

        let (status, body) = http(addr, get_pending("menu-shift-record")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_PENDING_NOT_FOUND");

        let low = publish_body(
            draft(2, "Shift notes", true, "ext_shift_records"),
            "publish-approved",
            1,
        );
        let (status, body) = http(addr, post(publish_path, "menu-key-4", &low)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "allowed");
        assert_eq!(body["data"]["assessment"]["impact"]["level"], "low");
        let saved = reread_published(&store).await.unwrap();
        assert_eq!(saved.version, 2);
        assert_eq!(saved.title, "Shift notes");

        let unknown = publish_body(
            draft(3, "Shift notes", false, "ext_shift_records"),
            "publish-approved",
            2,
        );
        let (status, body) = http(addr, post(publish_path, "menu-key-5", &unknown)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["outcome"], "requires-review");
        assert_eq!(body["data"]["reason"], "unknown-impact");
        let saved = reread_published(&store).await.unwrap();
        assert_eq!(saved.version, 2);
        assert!(saved.fields[0].required);

        let (status, body) = http(addr, get_pending("menu-shift-record")).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["definition"]["version"], 3);
        assert_eq!(body["data"]["gate"]["outcome"], "requires-review");
        assert_eq!(body["data"]["gate"]["actorId"], "editor-1");

        let high = publish_body(
            draft(3, "Shift notes", true, "core_shift_records"),
            "publish-approved",
            2,
        );
        let (status, body) = http(addr, post(publish_path, "menu-key-6", &high)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "MENU_DEFINITION_CORE_BINDING");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);

        ctx.lock().await.actor_id = None;
        let (status, body) = http(addr, post(publish_path, "menu-key-7", &low)).await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_UNAUTHENTICATED");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);
        ctx.lock().await.actor_id = Some("editor-1".to_owned());

        let mut forged = serde_json::from_str::<Value>(&low).unwrap();
        forged["draft"]["companyId"] = serde_json::json!("company-two");
        let (status, body) =
            http(addr, post(publish_path, "menu-key-8", &forged.to_string())).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "MENU_PUBLISH_COMPANY_MISMATCH");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);

        let mut claimed = serde_json::from_str::<Value>(&low).unwrap();
        claimed["actorId"] = serde_json::json!("forged-actor");
        let (status, body) =
            http(addr, post(publish_path, "menu-key-9", &claimed.to_string())).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "SUPPLEMENTARY_MENU_REQUEST_INVALID");
        assert_eq!(reread_published(&store).await.unwrap().version, 2);

        assert_eq!(keys.lock().unwrap().len(), 8);
        server.abort();
    }
}
