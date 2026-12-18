use crate::application::supplementary_menu::{
    MenuGenerationInput, MenuGenerationPorts, MenuGenerationRecord, SupplementaryMenuPorts,
    generate_menu_draft, parse_menu_definition,
};
use crate::domain::schema_projection::FieldAccess;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 128 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const DEFAULT_SYNTHETIC_ROWS: usize = 2;

pub type MenuGenerationHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct MenuGenerationContext {
    pub actor_id: Option<String>,
    pub company_id: String,
    pub holding_id: String,
    pub request_id: String,
    pub branch_id: Option<String>,
    pub has_publish_permission: bool,
    pub field_access: BTreeMap<String, FieldAccess>,
    pub money_read: bool,
    pub approved_extension_fields: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuGenerationHttpInput {
    pub source: Value,
    pub instruction: String,
    pub synthetic_row_count: usize,
}

pub struct MenuGenerationHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub input: MenuGenerationHttpInput,
}

pub trait MenuGenerationHttpBackend: Send + Sync {
    fn generate<'a>(
        &'a self,
        request: MenuGenerationHttpRequest<'a>,
    ) -> MenuGenerationHttpFuture<'a, MenuGenerationRecord>;
}

pub struct MenuGenerationHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn MenuGenerationHttpBackend>,
}

struct MenuGenerationHttpState {
    targets: BTreeMap<(String, String), MenuGenerationHttpTarget>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MENU_GENERATION_REQUEST_INVALID",
        "Use one bounded supplementary menu generation request.",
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
        "MENU_GENERATION_UNAUTHENTICATED",
        "Sign in before generating a supplementary menu draft.",
    )
}

fn company_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_GENERATION_REQUEST_COMPANY_MISMATCH",
        "The supplementary menu belongs to another Company scope.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MENU_GENERATION_CONFIGURATION_INVALID",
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
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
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
    state: &'a MenuGenerationHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a MenuGenerationHttpTarget, BusinessError> {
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

fn parse_generation_input(body: &Value) -> Result<MenuGenerationHttpInput, BusinessError> {
    let object = body.as_object().ok_or_else(invalid)?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    if !keys.is_subset(&BTreeSet::from([
        "source",
        "instruction",
        "syntheticRowCount",
    ])) {
        return Err(invalid());
    }
    let source = object
        .get("source")
        .filter(|value| value.is_object())
        .ok_or_else(invalid)?
        .clone();
    let instruction = object
        .get("instruction")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?
        .to_owned();
    let synthetic_row_count = match object.get("syntheticRowCount") {
        Some(value) => {
            usize::try_from(value.as_u64().ok_or_else(invalid)?).map_err(|_| invalid())?
        }
        None => DEFAULT_SYNTHETIC_ROWS,
    };
    Ok(MenuGenerationHttpInput {
        source,
        instruction,
        synthetic_row_count,
    })
}

fn require_actor<S: SupplementaryMenuPorts>(
    context: &MenuGenerationContext,
) -> Result<(), S::Error> {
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

pub async fn generate_http<M: MenuGenerationPorts, S: SupplementaryMenuPorts>(
    generation: &mut M,
    store: &mut S,
    context: &MenuGenerationContext,
    input: &MenuGenerationHttpInput,
) -> Result<MenuGenerationRecord, S::Error> {
    require_actor::<S>(context)?;
    if !context.has_publish_permission {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED",
            "Generating a supplementary menu draft requires menu publish permission.",
        )
        .into());
    }
    let source = parse_menu_definition(&input.source, &context.approved_extension_fields)?;
    if source.company_id != context.company_id {
        return Err(company_mismatch().into());
    }
    let generation_input = MenuGenerationInput {
        holding_id: context.holding_id.clone(),
        company_id: context.company_id.clone(),
        branch_id: context.branch_id.clone(),
        request_id: context.request_id.clone(),
        source,
        field_access: context.field_access.clone(),
        money_read: context.money_read,
        approved_extension_fields: context.approved_extension_fields.clone(),
        instruction: input.instruction.clone(),
        synthetic_row_count: input.synthetic_row_count,
    };
    generate_menu_draft(generation, store, &generation_input).await
}

pub fn menu_generation_http_router(
    targets: Vec<MenuGenerationHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/agent/supplementary-menus/generate",
            post(generate),
        )
        .with_state(Arc::new(MenuGenerationHttpState {
            targets: configured,
        })))
}

async fn decode_generate(request: Request) -> Result<MenuGenerationHttpInput, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    parse_generation_input(&body)
}

fn record_value(record: &MenuGenerationRecord) -> Result<Value, BusinessError> {
    Ok(serde_json::json!({
        "draft": serde_json::to_value(&record.draft).map_err(|_| invalid())?,
        "funding": record.funding.as_str(),
        "provider": record.provider,
        "model": record.model,
        "inputTokens": record.input_tokens,
        "outputTokens": record.output_tokens,
    }))
}

async fn generate(
    State(state): State<Arc<MenuGenerationHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let input = decode_generate(request).await?;
        let record = target
            .backend
            .generate(MenuGenerationHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: key.as_str(),
                input,
            })
            .await?;
        Ok(serde_json::json!({"data": record_value(&record)?}))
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
    use crate::application::supplementary_menu::{
        MenuDraftRecord, MenuGenerationFunding, MenuProviderSnapshot, MenuResolvedEndpoint,
    };
    use crate::application::transport::GeneratedJson;
    use crate::domain::providers::AiProtocol;
    use crate::domain::supplementary_menu::{MenuDefinition, MenuDefinitionState};
    use crate::domain::transport::{AiEndpoint, AiMessage};
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct FakeStore {
        draft: Option<MenuDraftRecord>,
    }

    impl SupplementaryMenuPorts for FakeStore {
        type Error = BusinessError;

        async fn published(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            Ok(None)
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<
            Option<(
                MenuDefinition,
                crate::application::supplementary_menu::MenuPublishGate,
            )>,
            BusinessError,
        > {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &crate::application::supplementary_menu::MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            _definition: &MenuDefinition,
            _gate: &crate::application::supplementary_menu::MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_draft(&mut self, draft: &MenuDraftRecord) -> Result<(), BusinessError> {
            self.draft = Some(draft.clone());
            Ok(())
        }

        async fn load_draft(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, BusinessError> {
            Ok(self.draft.clone().filter(|value| {
                value.definition.id == menu_id && value.definition.company_id == company_id
            }))
        }
    }

    struct FakeGeneration {
        resolved: MenuResolvedEndpoint,
        resolve_calls: usize,
        generate_calls: usize,
        result: Value,
        failure: Option<BusinessError>,
    }

    impl MenuGenerationPorts for FakeGeneration {
        async fn resolve(&mut self) -> Result<MenuResolvedEndpoint, BusinessError> {
            self.resolve_calls += 1;
            Ok(self.resolved.clone())
        }

        async fn snapshot_holds(
            &mut self,
            _snapshot: &MenuProviderSnapshot,
        ) -> Result<bool, BusinessError> {
            Ok(true)
        }

        async fn generate(
            &mut self,
            _endpoint: &AiEndpoint,
            _messages: &[AiMessage],
        ) -> Result<GeneratedJson, BusinessError> {
            self.generate_calls += 1;
            if let Some(error) = &self.failure {
                return Err(error.clone());
            }
            Ok(GeneratedJson {
                result: self.result.clone(),
                input_tokens: 11,
                output_tokens: 7,
            })
        }
    }

    struct Backend {
        generation: Arc<tokio::sync::Mutex<FakeGeneration>>,
        store: Arc<tokio::sync::Mutex<FakeStore>>,
        context: Arc<tokio::sync::Mutex<MenuGenerationContext>>,
        keys: Arc<Mutex<Vec<String>>>,
    }

    impl MenuGenerationHttpBackend for Backend {
        fn generate<'a>(
            &'a self,
            request: MenuGenerationHttpRequest<'a>,
        ) -> MenuGenerationHttpFuture<'a, MenuGenerationRecord> {
            Box::pin(async move {
                self.keys.lock().unwrap().push(request.key.to_owned());
                let context = self.context.lock().await.clone();
                let mut generation = self.generation.lock().await;
                let mut store = self.store.lock().await;
                generate_http(&mut *generation, &mut *store, &context, &request.input).await
            })
        }
    }

    fn context() -> MenuGenerationContext {
        MenuGenerationContext {
            actor_id: Some("editor-1".to_owned()),
            company_id: "company".to_owned(),
            holding_id: "holding-1".to_owned(),
            request_id: "menu-gen-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            has_publish_permission: true,
            field_access: BTreeMap::from([
                (
                    "note".to_owned(),
                    FieldAccess {
                        locked: false,
                        readable: true,
                    },
                ),
                (
                    "hours".to_owned(),
                    FieldAccess {
                        locked: false,
                        readable: true,
                    },
                ),
            ]),
            money_read: false,
            approved_extension_fields: [
                "shift.note".to_owned(),
                "shift.locked".to_owned(),
                "shift.amount".to_owned(),
                "shift.hours".to_owned(),
            ]
            .into_iter()
            .collect(),
        }
    }

    fn resolved() -> MenuResolvedEndpoint {
        let mut endpoint = AiEndpoint::new("https://api.example.com/v1", "byok-model");
        endpoint.protocol = AiProtocol::ChatCompletions;
        endpoint.api_key = Some("test-key".to_owned());
        MenuResolvedEndpoint {
            snapshot: MenuProviderSnapshot {
                snapshot_id: "conn:conn-1:r3:s2".to_owned(),
                company_id: "company".to_owned(),
                funding: MenuGenerationFunding::Byok,
                provider: "api.example.com".to_owned(),
                model: "byok-model".to_owned(),
                connection_id: Some("conn-1".to_owned()),
                revision: 3,
                settings_version: 2,
                deployment_digest: None,
            },
            endpoint,
        }
    }

    fn provider_draft() -> Value {
        serde_json::json!({
            "id": "menu-shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 2,
            "state": "draft",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true,
                 "extensionField": "shift.note"}
            ]
        })
    }

    fn source() -> Value {
        serde_json::json!({
            "id": "menu-shift-record",
            "companyId": "company",
            "title": "Shift record",
            "version": 1,
            "state": "published",
            "storage": {"collection": "ext_shift_records"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": false,
                 "extensionField": "shift.note"},
                {"name": "hours", "label": "Hours", "kind": "number", "required": false,
                 "extensionField": "shift.hours"}
            ]
        })
    }

    fn generate_body(source: Value) -> String {
        serde_json::json!({
            "source": source,
            "instruction": "Draft a shift record menu",
            "syntheticRowCount": 2
        })
        .to_string()
    }

    fn fake_generation() -> FakeGeneration {
        FakeGeneration {
            resolved: resolved(),
            resolve_calls: 0,
            generate_calls: 0,
            result: provider_draft(),
            failure: None,
        }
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

    async fn reread_draft(store: &Arc<tokio::sync::Mutex<FakeStore>>) -> Option<MenuDraftRecord> {
        store
            .lock()
            .await
            .load_draft("menu-shift-record", "company")
            .await
            .unwrap()
    }

    async fn calls(generation: &Arc<tokio::sync::Mutex<FakeGeneration>>) -> (usize, usize) {
        let generation = generation.lock().await;
        (generation.resolve_calls, generation.generate_calls)
    }

    fn backend(
        generation: Arc<tokio::sync::Mutex<FakeGeneration>>,
        store: Arc<tokio::sync::Mutex<FakeStore>>,
        context: Arc<tokio::sync::Mutex<MenuGenerationContext>>,
        keys: Arc<Mutex<Vec<String>>>,
    ) -> Arc<dyn MenuGenerationHttpBackend> {
        Arc::new(Backend {
            generation,
            store,
            context,
            keys,
        })
    }

    fn target(backend: Arc<dyn MenuGenerationHttpBackend>) -> MenuGenerationHttpTarget {
        MenuGenerationHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    #[test]
    fn configuration_requires_distinct_exact_holdings() {
        let backend = backend(
            Arc::new(tokio::sync::Mutex::new(fake_generation())),
            Arc::new(tokio::sync::Mutex::new(FakeStore { draft: None })),
            Arc::new(tokio::sync::Mutex::new(context())),
            Arc::new(Mutex::new(Vec::new())),
        );
        assert!(menu_generation_http_router(vec![target(backend.clone())]).is_ok());
        assert!(
            menu_generation_http_router(vec![target(backend.clone()), target(backend.clone())])
                .is_err()
        );
        assert!(
            menu_generation_http_router(vec![MenuGenerationHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target(backend)
            }])
            .is_err()
        );
    }

    #[test]
    fn parse_rejects_client_actor_company_holding_and_request_claims() {
        let base = serde_json::json!({
            "source": source(),
            "instruction": "Draft a shift record menu",
            "syntheticRowCount": 2
        });
        assert!(parse_generation_input(&base).is_ok());
        for field in [
            "actorId",
            "companyId",
            "holdingId",
            "requestId",
            "branchId",
            "hasPublishPermission",
            "fieldAccess",
            "moneyRead",
            "approvedExtensionFields",
            "holding_id",
            "request_id",
        ] {
            let mut claimed = base.clone();
            claimed[field] = serde_json::json!("forged");
            assert!(parse_generation_input(&claimed).is_err(), "{field}");
        }
        let defaulted = serde_json::json!({
            "source": source(),
            "instruction": "Draft a shift record menu"
        });
        assert_eq!(
            parse_generation_input(&defaulted)
                .unwrap()
                .synthetic_row_count,
            DEFAULT_SYNTHETIC_ROWS
        );
        let negative = serde_json::json!({
            "source": source(),
            "instruction": "Draft a shift record menu",
            "syntheticRowCount": -1
        });
        assert!(parse_generation_input(&negative).is_err());
    }

    #[tokio::test]
    async fn http_generate_flow_persists_draft_and_fences_before_generation() {
        let generation = Arc::new(tokio::sync::Mutex::new(fake_generation()));
        let store = Arc::new(tokio::sync::Mutex::new(FakeStore { draft: None }));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let router = menu_generation_http_router(vec![target(backend(
            generation.clone(),
            store.clone(),
            ctx.clone(),
            keys.clone(),
        ))])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let path = "/api/v1/holdings/acme/agent/supplementary-menus/generate";
        let body = generate_body(source());

        let (status, response) = http(addr, post(path, "menu-gen-key-1", &body)).await;
        assert_eq!(status, 200);
        assert_eq!(response["data"]["funding"], "byok");
        assert_eq!(response["data"]["provider"], "api.example.com");
        assert_eq!(response["data"]["model"], "byok-model");
        assert_eq!(response["data"]["inputTokens"], 11);
        assert_eq!(response["data"]["outputTokens"], 7);
        assert_eq!(response["data"]["draft"]["definition"]["version"], 2);
        assert_eq!(response["data"]["draft"]["definition"]["state"], "draft");
        assert_eq!(
            response["data"]["draft"]["provenance"]["snapshotId"],
            "conn:conn-1:r3:s2"
        );
        assert_eq!(calls(&generation).await, (1, 1));
        let saved = reread_draft(&store).await.unwrap();
        assert_eq!(saved.definition.version, 2);
        assert_eq!(saved.definition.state, MenuDefinitionState::Draft);
        assert_eq!(
            serde_json::to_value(&saved).unwrap(),
            response["data"]["draft"]
        );

        ctx.lock().await.has_publish_permission = false;
        let (status, response) = http(addr, post(path, "menu-gen-key-2", &body)).await;
        assert_eq!(status, 403);
        assert_eq!(
            response["error"]["code"],
            "MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED"
        );
        assert_eq!(calls(&generation).await, (1, 1));
        ctx.lock().await.has_publish_permission = true;

        let mut other_company = source();
        other_company["companyId"] = serde_json::json!("company-two");
        let (status, response) = http(
            addr,
            post(path, "menu-gen-key-3", &generate_body(other_company)),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            response["error"]["code"],
            "MENU_GENERATION_REQUEST_COMPANY_MISMATCH"
        );
        assert_eq!(calls(&generation).await, (1, 1));

        ctx.lock().await.actor_id = None;
        let (status, response) = http(addr, post(path, "menu-gen-key-4", &body)).await;
        assert_eq!(status, 401);
        assert_eq!(response["error"]["code"], "MENU_GENERATION_UNAUTHENTICATED");
        assert_eq!(calls(&generation).await, (1, 1));
        ctx.lock().await.actor_id = Some("editor-1".to_owned());

        for field in ["actorId", "holdingId", "requestId", "companyId"] {
            let mut claimed = serde_json::from_str::<Value>(&body).unwrap();
            claimed[field] = serde_json::json!("forged");
            let (status, response) = http(
                addr,
                post(path, "menu-gen-key-forged", &claimed.to_string()),
            )
            .await;
            assert_eq!(status, 422, "{field}");
            assert_eq!(
                response["error"]["code"], "MENU_GENERATION_REQUEST_INVALID",
                "{field}"
            );
        }
        assert_eq!(calls(&generation).await, (1, 1));
        assert!(reread_draft(&store).await.is_some());

        generation.lock().await.failure = Some(BusinessError::new(
            FailureKind::Unavailable,
            "AI_PROVIDER_UNAVAILABLE",
            "The provider is unavailable.",
        ));
        let (status, response) = http(addr, post(path, "menu-gen-key-5", &body)).await;
        assert_eq!(status, 503);
        assert_eq!(response["error"]["code"], "AI_PROVIDER_UNAVAILABLE");
        assert_eq!(calls(&generation).await, (2, 2));

        generation.lock().await.failure = Some(BusinessError::new(
            FailureKind::Unavailable,
            "MENU_GENERATION_SIMULATION_UNAVAILABLE",
            "Simulation menu generation is unavailable in the native service.",
        ));
        let (status, response) = http(addr, post(path, "menu-gen-key-6", &body)).await;
        assert_eq!(status, 503);
        assert_eq!(
            response["error"]["code"],
            "MENU_GENERATION_SIMULATION_UNAVAILABLE"
        );
        assert_eq!(
            response["error"]["message"],
            "Simulation menu generation is unavailable in the native service."
        );
        assert_eq!(reread_draft(&store).await.unwrap().definition.version, 2);
        assert_eq!(keys.lock().unwrap().len(), 6);
        server.abort();
    }

    #[tokio::test]
    async fn http_generate_provider_failure_saves_nothing() {
        let generation = Arc::new(tokio::sync::Mutex::new(fake_generation()));
        let store = Arc::new(tokio::sync::Mutex::new(FakeStore { draft: None }));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        generation.lock().await.failure = Some(BusinessError::new(
            FailureKind::Unavailable,
            "AI_PROVIDER_UNAVAILABLE",
            "The provider is unavailable.",
        ));
        let router = menu_generation_http_router(vec![target(backend(
            generation.clone(),
            store.clone(),
            ctx.clone(),
            keys.clone(),
        ))])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let path = "/api/v1/holdings/acme/agent/supplementary-menus/generate";
        let (status, response) =
            http(addr, post(path, "menu-gen-key-1", &generate_body(source()))).await;
        assert_eq!(status, 503);
        assert_eq!(response["error"]["code"], "AI_PROVIDER_UNAVAILABLE");
        assert_eq!(calls(&generation).await, (1, 1));
        assert!(reread_draft(&store).await.is_none());
        server.abort();
    }

    #[tokio::test]
    async fn http_generate_fences_run_before_any_generation_port_call() {
        let generation = Arc::new(tokio::sync::Mutex::new(fake_generation()));
        let store = Arc::new(tokio::sync::Mutex::new(FakeStore { draft: None }));
        let ctx = Arc::new(tokio::sync::Mutex::new(context()));
        let keys = Arc::new(Mutex::new(Vec::new()));
        let router = menu_generation_http_router(vec![target(backend(
            generation.clone(),
            store.clone(),
            ctx.clone(),
            keys.clone(),
        ))])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let path = "/api/v1/holdings/acme/agent/supplementary-menus/generate";

        let mut other_company = source();
        other_company["companyId"] = serde_json::json!("company-two");
        let (status, response) = http(
            addr,
            post(path, "menu-gen-key-1", &generate_body(other_company)),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            response["error"]["code"],
            "MENU_GENERATION_REQUEST_COMPANY_MISMATCH"
        );
        assert_eq!(calls(&generation).await, (0, 0));

        ctx.lock().await.has_publish_permission = false;
        let (status, response) =
            http(addr, post(path, "menu-gen-key-2", &generate_body(source()))).await;
        assert_eq!(status, 403);
        assert_eq!(
            response["error"]["code"],
            "MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED"
        );
        assert_eq!(calls(&generation).await, (0, 0));
        ctx.lock().await.has_publish_permission = true;

        ctx.lock().await.actor_id = None;
        let (status, response) =
            http(addr, post(path, "menu-gen-key-3", &generate_body(source()))).await;
        assert_eq!(status, 401);
        assert_eq!(response["error"]["code"], "MENU_GENERATION_UNAUTHENTICATED");
        assert_eq!(calls(&generation).await, (0, 0));
        assert!(reread_draft(&store).await.is_none());
        server.abort();
    }
}
