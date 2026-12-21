use crate::application::supplementary_menu::{
    MenuGenerationInput, MenuGenerationPorts, MenuGenerationRecord, SupplementaryMenuPorts,
    generate_menu_draft, parse_menu_definition,
};
use crate::domain::schema_projection::FieldAccess;
use crate::domain::supplementary_menu::{MenuDefinition, MenuField, MenuFieldKind};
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
const MAX_INSTRUCTION: usize = 4000;
const MAX_SYNTHETIC_ROWS: usize = 100;
const MAX_SYNTHETIC_MIN_LENGTH: i64 = 4000;
const MAX_SYNTHETIC_PAYLOAD: i64 = 1_000_000;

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

fn valid_instruction(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= MAX_INSTRUCTION
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

fn valid_rows(count: usize) -> bool {
    count <= MAX_SYNTHETIC_ROWS
}

fn source_bounded(source: &Value) -> bool {
    serde_json::to_vec(source).is_ok_and(|bytes| bytes.len() <= BODY_LIMIT)
}

fn synthetic_bounds_valid(
    source: &MenuDefinition,
    access: &BTreeMap<String, FieldAccess>,
) -> bool {
    source
        .fields
        .iter()
        .filter(|field| {
            access
                .get(&field.name)
                .is_some_and(|grant| !grant.locked && grant.readable)
        })
        .all(|field| {
            field.kind != MenuFieldKind::Text
                || field
                    .validation
                    .as_ref()
                    .and_then(|rule| rule.min_length)
                    .is_none_or(|min_length| min_length <= MAX_SYNTHETIC_MIN_LENGTH)
        })
}

fn pct_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn core_token(value: &str) -> bool {
    let mut text = value.to_owned();
    for _ in 0..3 {
        let decoded = pct_decode(&text);
        if decoded == text {
            break;
        }
        text = decoded;
    }
    let normalized: String = text
        .chars()
        .map(|character| {
            let character = if ('\u{ff01}'..='\u{ff5e}').contains(&character) {
                char::from_u32(character as u32 - 0xfee0).unwrap_or(character)
            } else if character == '\u{3000}' {
                ' '
            } else {
                character
            };
            if character == '\\' || character == '/' {
                '.'
            } else {
                character
            }
        })
        .collect();
    normalized
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .any(|token| token == "core")
}

fn core_free(source: &MenuDefinition) -> bool {
    !core_token(&source.id)
        && !core_token(&source.storage.collection)
        && source
            .fields
            .iter()
            .all(|field| !core_token(&field.extension_field))
}

fn defaults_free(source: &MenuDefinition) -> bool {
    source.fields.iter().all(|field| field.default.is_none())
}

fn is_projected(
    field: &MenuField,
    access: &BTreeMap<String, FieldAccess>,
    money_read: bool,
) -> bool {
    access
        .get(&field.name)
        .is_some_and(|grant| !grant.locked && grant.readable)
        && !(field.kind == MenuFieldKind::Money && !money_read)
}

fn synthetic_payload_bounded(
    source: &MenuDefinition,
    access: &BTreeMap<String, FieldAccess>,
    rows: usize,
) -> bool {
    let mut total: i64 = 0;
    for field in &source.fields {
        if field.kind != MenuFieldKind::Text
            || !access
                .get(&field.name)
                .is_some_and(|grant| !grant.locked && grant.readable)
        {
            continue;
        }
        let min_length = field
            .validation
            .as_ref()
            .and_then(|rule| rule.min_length)
            .unwrap_or(0)
            .max(0);
        total = total.saturating_add(min_length.saturating_add(32).saturating_mul(rows as i64));
        if total > MAX_SYNTHETIC_PAYLOAD {
            return false;
        }
    }
    true
}

fn instruction_leak_free(
    source: &MenuDefinition,
    access: &BTreeMap<String, FieldAccess>,
    money_read: bool,
    instruction: &str,
) -> bool {
    for field in &source.fields {
        for tag in field
            .audience
            .iter()
            .chain(field.read_audience.iter())
            .chain(field.export_audience.iter())
        {
            if tag.chars().count() >= 4 && instruction.contains(tag.as_str()) {
                return false;
            }
        }
        if is_projected(field, access, money_read) {
            continue;
        }
        if field.label.chars().count() >= 4 && instruction.contains(field.label.as_str()) {
            return false;
        }
        if instruction.contains(field.extension_field.as_str()) {
            return false;
        }
        if access
            .get(&field.name)
            .is_some_and(|grant| grant.locked)
            && instruction.contains(field.name.as_str())
        {
            return false;
        }
    }
    true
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
    if !source_bounded(&source) {
        return Err(invalid());
    }
    let instruction = object
        .get("instruction")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?
        .to_owned();
    if !valid_instruction(&instruction) {
        return Err(invalid());
    }
    let synthetic_row_count = match object.get("syntheticRowCount") {
        Some(value) => {
            usize::try_from(value.as_u64().ok_or_else(invalid)?).map_err(|_| invalid())?
        }
        None => DEFAULT_SYNTHETIC_ROWS,
    };
    if !valid_rows(synthetic_row_count) {
        return Err(invalid());
    }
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
    if !valid_instruction(&input.instruction)
        || !valid_rows(input.synthetic_row_count)
        || !source_bounded(&input.source)
    {
        return Err(invalid().into());
    }
    let source = parse_menu_definition(&input.source, &context.approved_extension_fields)?;
    if !synthetic_bounds_valid(&source, &context.field_access) {
        return Err(invalid().into());
    }
    if !defaults_free(&source)
        || !core_free(&source)
        || !synthetic_payload_bounded(&source, &context.field_access, input.synthetic_row_count)
        || !instruction_leak_free(
            &source,
            &context.field_access,
            context.money_read,
            &input.instruction,
        )
    {
        return Err(invalid().into());
    }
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
        for instruction in [
            serde_json::json!(""),
            serde_json::json!("   "),
            serde_json::json!("a".repeat(MAX_INSTRUCTION + 1)),
            serde_json::json!("Draft\u{7f}menu"),
            serde_json::json!("Draft\u{1}menu"),
        ] {
            let mut claimed = base.clone();
            claimed["instruction"] = instruction;
            assert!(parse_generation_input(&claimed).is_err());
        }
        let mut maxed = base.clone();
        maxed["instruction"] = serde_json::json!("a".repeat(MAX_INSTRUCTION));
        assert!(parse_generation_input(&maxed).is_ok());
        let mut multiline = base.clone();
        multiline["instruction"] = serde_json::json!("Draft a shift\nrecord\tmenu\r\nnow");
        assert!(parse_generation_input(&multiline).is_ok());
        for rows in [
            serde_json::json!(MAX_SYNTHETIC_ROWS + 1),
            serde_json::json!(1.5),
            serde_json::json!("2"),
        ] {
            let mut claimed = base.clone();
            claimed["syntheticRowCount"] = rows;
            assert!(parse_generation_input(&claimed).is_err());
        }
        for rows in [0, 1, MAX_SYNTHETIC_ROWS] {
            let mut claimed = base.clone();
            claimed["syntheticRowCount"] = serde_json::json!(rows);
            assert_eq!(
                parse_generation_input(&claimed).unwrap().synthetic_row_count,
                rows
            );
        }
    }

    #[tokio::test]
    async fn generate_http_rejects_unbounded_input_before_generation_ports() {
        let context = context();
        for (instruction, synthetic_row_count) in [
            ("".to_owned(), 2),
            ("   ".to_owned(), 2),
            ("a".repeat(MAX_INSTRUCTION + 1), 2),
            ("Draft\u{7f}menu".to_owned(), 2),
            ("Draft a shift record menu".to_owned(), MAX_SYNTHETIC_ROWS + 1),
        ] {
            let mut generation = fake_generation();
            let mut store = FakeStore { draft: None };
            let input = MenuGenerationHttpInput {
                source: source(),
                instruction,
                synthetic_row_count,
            };
            let error = generate_http(&mut generation, &mut store, &context, &input)
                .await
                .unwrap_err();
            assert_eq!(error.code, "MENU_GENERATION_REQUEST_INVALID");
            assert_eq!(generation.resolve_calls, 0);
            assert_eq!(generation.generate_calls, 0);
            assert!(store.draft.is_none());
        }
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
        ctx.lock().await.actor_id = Some("editor-1".to_owned());

        let unbounded = serde_json::json!({
            "source": source(),
            "instruction": "Draft a shift record menu",
            "syntheticRowCount": 2
        });
        for (field, value) in [
            ("instruction", serde_json::json!("")),
            ("instruction", serde_json::json!("Draft\u{7f}menu")),
            ("instruction", serde_json::json!("Draft\u{1}menu")),
            (
                "instruction",
                serde_json::json!("a".repeat(MAX_INSTRUCTION + 1)),
            ),
            (
                "syntheticRowCount",
                serde_json::json!(MAX_SYNTHETIC_ROWS + 1),
            ),
        ] {
            let mut claimed = unbounded.clone();
            claimed[field] = value;
            let (status, response) = http(
                addr,
                post(path, "menu-gen-key-unbounded", &claimed.to_string()),
            )
            .await;
            assert_eq!(status, 422, "{field}");
            assert_eq!(
                response["error"]["code"], "MENU_GENERATION_REQUEST_INVALID",
                "{field}"
            );
        }
        assert_eq!(calls(&generation).await, (0, 0));
        assert_eq!(keys.lock().unwrap().len(), 3);
        assert!(reread_draft(&store).await.is_none());
        server.abort();
    }

    #[tokio::test]
    async fn http_generate_accepts_zero_rows_and_multiline_instruction() {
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
        let accepted = serde_json::json!({
            "source": source(),
            "instruction": "Draft a shift\nrecord\tmenu\r\nsecond line",
            "syntheticRowCount": 0
        });
        let (status, response) = http(
            addr,
            post(path, "menu-gen-key-zero-rows", &accepted.to_string()),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(response["data"]["draft"]["definition"]["version"], 2);
        assert_eq!(calls(&generation).await, (1, 1));
        for instruction in ["Draft\u{1}menu", "Draft\u{7f}menu"] {
            let mut rejected = accepted.clone();
            rejected["instruction"] = serde_json::json!(instruction);
            let (status, response) = http(
                addr,
                post(path, "menu-gen-key-control", &rejected.to_string()),
            )
            .await;
            assert_eq!(status, 422);
            assert_eq!(
                response["error"]["code"], "MENU_GENERATION_REQUEST_INVALID"
            );
            assert_eq!(calls(&generation).await, (1, 1));
        }
        assert_eq!(keys.lock().unwrap().len(), 1);
        server.abort();
    }

    #[test]
    fn parse_rejects_oversize_source_before_generation() {
        let mut giant = source();
        giant["fields"][0]["default"] = serde_json::json!("a".repeat(BODY_LIMIT + 1));
        let body = serde_json::json!({
            "source": giant,
            "instruction": "Draft a shift record menu",
            "syntheticRowCount": 2
        });
        assert!(parse_generation_input(&body).is_err());
    }

    #[tokio::test]
    async fn generate_http_rejects_unauthorized_schema_before_generation_ports() {
        let ctx = context();
        let mut unapproved = source();
        unapproved["fields"][0]["extensionField"] = serde_json::json!("shift.unapproved");
        let mut core_field = source();
        core_field["fields"][0]["extensionField"] = serde_json::json!("core.shift.note");
        let mut core_collection = source();
        core_collection["storage"]["collection"] = serde_json::json!("core_shift_records");
        let mut unknown_top = source();
        unknown_top["unexpected"] = serde_json::json!(true);
        let mut unknown_field = source();
        unknown_field["fields"][0]["unexpected"] = serde_json::json!(true);
        let mut unknown_storage = source();
        unknown_storage["storage"]["unexpected"] = serde_json::json!(true);
        let mut duplicate_name = source();
        duplicate_name["fields"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "note",
            "label": "Copy",
            "kind": "text",
            "required": false,
            "extensionField": "shift.locked"
        }));
        let mut duplicate_binding = source();
        duplicate_binding["fields"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "notes",
            "label": "Notes",
            "kind": "text",
            "required": false,
            "extensionField": "shift.note"
        }));
        let mut bad_version = source();
        bad_version["version"] = serde_json::json!(0);
        for (value, code) in [
            (unapproved, "MENU_DEFINITION_UNAPPROVED_FIELD"),
            (core_field, "MENU_DEFINITION_CORE_BINDING"),
            (core_collection, "MENU_DEFINITION_CORE_BINDING"),
            (unknown_top, "MENU_DEFINITION_INVALID"),
            (unknown_field, "MENU_DEFINITION_INVALID"),
            (unknown_storage, "MENU_DEFINITION_INVALID"),
            (duplicate_name, "MENU_DEFINITION_INVALID"),
            (duplicate_binding, "MENU_DEFINITION_INVALID"),
            (bad_version, "MENU_DEFINITION_INVALID"),
        ] {
            let mut generation = fake_generation();
            let mut store = FakeStore { draft: None };
            let input = MenuGenerationHttpInput {
                source: value,
                instruction: "Draft a shift record menu".to_owned(),
                synthetic_row_count: 2,
            };
            let error = generate_http(&mut generation, &mut store, &ctx, &input)
                .await
                .unwrap_err();
            assert_eq!(error.code, code);
            assert_eq!(generation.resolve_calls, 0);
            assert_eq!(generation.generate_calls, 0);
            assert!(store.draft.is_none());
        }
        let mut big_context = context();
        for index in 0..101 {
            big_context
                .approved_extension_fields
                .insert(format!("shift.f{index}"));
        }
        let fields: Vec<Value> = (0..101)
            .map(|index| {
                serde_json::json!({
                    "name": format!("field_{index}"),
                    "label": format!("Field {index}"),
                    "kind": "text",
                    "required": false,
                    "extensionField": format!("shift.f{index}")
                })
            })
            .collect();
        let mut oversized_fields = source();
        oversized_fields["fields"] = Value::Array(fields);
        let mut generation = fake_generation();
        let mut store = FakeStore { draft: None };
        let input = MenuGenerationHttpInput {
            source: oversized_fields,
            instruction: "Draft a shift record menu".to_owned(),
            synthetic_row_count: 2,
        };
        let error = generate_http(&mut generation, &mut store, &big_context, &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_INVALID");
        assert_eq!(generation.resolve_calls, 0);
        assert_eq!(generation.generate_calls, 0);
        assert!(store.draft.is_none());
    }

    #[tokio::test]
    async fn generate_http_rejects_oversize_synthetic_payload_before_generation_ports() {
        let context = context();
        let mut giant_default = source();
        giant_default["fields"][0]["default"] = serde_json::json!("a".repeat(BODY_LIMIT + 1));
        let mut bomb = source();
        bomb["fields"][0]["validation"] = serde_json::json!({
            "minLength": MAX_SYNTHETIC_MIN_LENGTH + 1
        });
        let mut huge_bomb = source();
        huge_bomb["fields"][0]["validation"] = serde_json::json!({"minLength": 1_000_000_000});
        for value in [giant_default, bomb, huge_bomb] {
            let mut generation = fake_generation();
            let mut store = FakeStore { draft: None };
            let input = MenuGenerationHttpInput {
                source: value,
                instruction: "Draft a shift record menu".to_owned(),
                synthetic_row_count: MAX_SYNTHETIC_ROWS,
            };
            let error = generate_http(&mut generation, &mut store, &context, &input)
                .await
                .unwrap_err();
            assert_eq!(error.code, "MENU_GENERATION_REQUEST_INVALID");
            assert_eq!(generation.resolve_calls, 0);
            assert_eq!(generation.generate_calls, 0);
            assert!(store.draft.is_none());
        }
        let mut boundary = source();
        boundary["fields"][0]["validation"] = serde_json::json!({
            "minLength": MAX_SYNTHETIC_MIN_LENGTH
        });
        let mut generation = fake_generation();
        let mut store = FakeStore { draft: None };
        let input = MenuGenerationHttpInput {
            source: boundary,
            instruction: "Draft a shift record menu".to_owned(),
            synthetic_row_count: 2,
        };
        let record = generate_http(&mut generation, &mut store, &context, &input)
            .await
            .unwrap();
        assert_eq!(record.draft.definition.version, 2);
        assert_eq!(generation.resolve_calls, 1);
        assert_eq!(generation.generate_calls, 1);
        assert!(store.draft.is_some());
    }

    #[tokio::test]
    async fn generate_http_ignores_synthetic_bounds_of_unprojected_fields() {
        for grant in [
            Some(FieldAccess {
                locked: true,
                readable: true,
            }),
            Some(FieldAccess {
                locked: false,
                readable: false,
            }),
            None,
        ] {
            let mut context = context();
            if let Some(grant) = grant {
                context
                    .field_access
                    .insert("locked_note".to_owned(), grant);
            }
            let mut value = source();
            value["fields"].as_array_mut().unwrap().push(serde_json::json!({
                "name": "locked_note",
                "label": "Locked note",
                "kind": "text",
                "required": false,
                "extensionField": "shift.locked",
                "validation": {"minLength": MAX_SYNTHETIC_MIN_LENGTH + 1}
            }));
            let mut generation = fake_generation();
            let mut store = FakeStore { draft: None };
            let input = MenuGenerationHttpInput {
                source: value,
                instruction: "Draft a shift record menu".to_owned(),
                synthetic_row_count: 2,
            };
            let record = generate_http(&mut generation, &mut store, &context, &input)
                .await
                .unwrap();
            assert_eq!(record.draft.definition.version, 2);
            assert_eq!(generation.resolve_calls, 1);
            assert_eq!(generation.generate_calls, 1);
            assert!(store.draft.is_some());
        }
        let mut bomb = source();
        bomb["fields"][0]["validation"] = serde_json::json!({
            "minLength": MAX_SYNTHETIC_MIN_LENGTH + 1
        });
        let mut generation = fake_generation();
        let mut store = FakeStore { draft: None };
        let input = MenuGenerationHttpInput {
            source: bomb,
            instruction: "Draft a shift record menu".to_owned(),
            synthetic_row_count: 2,
        };
        let error = generate_http(&mut generation, &mut store, &context(), &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_REQUEST_INVALID");
        assert_eq!(generation.resolve_calls, 0);
        assert_eq!(generation.generate_calls, 0);
        assert!(store.draft.is_none());
    }

    #[tokio::test]
    async fn http_generate_rejects_injected_schema_and_oversize_before_generation_ports() {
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
        let mut oversize_body = generate_body(source());
        while oversize_body.len() <= BODY_LIMIT {
            oversize_body.push(' ');
        }
        let (status, response) =
            http(addr, post(path, "menu-gen-key-oversize", &oversize_body)).await;
        assert_eq!(status, 422);
        assert_eq!(response["error"]["code"], "MENU_GENERATION_REQUEST_INVALID");
        assert_eq!(calls(&generation).await, (0, 0));
        assert!(keys.lock().unwrap().is_empty());
        let mut unapproved = source();
        unapproved["fields"][0]["extensionField"] = serde_json::json!("shift.unapproved");
        let mut core_collection = source();
        core_collection["storage"]["collection"] = serde_json::json!("core_shift_records");
        let mut unknown_field = source();
        unknown_field["fields"][0]["unexpected"] = serde_json::json!(true);
        let mut bomb = source();
        bomb["fields"][0]["validation"] = serde_json::json!({
            "minLength": MAX_SYNTHETIC_MIN_LENGTH + 1
        });
        for (value, code) in [
            (unapproved, "MENU_DEFINITION_UNAPPROVED_FIELD"),
            (core_collection, "MENU_DEFINITION_CORE_BINDING"),
            (unknown_field, "MENU_DEFINITION_INVALID"),
            (bomb, "MENU_GENERATION_REQUEST_INVALID"),
        ] {
            let (status, response) = http(
                addr,
                post(path, "menu-gen-key-injected", &generate_body(value)),
            )
            .await;
            assert_eq!(status, 422, "{code}");
            assert_eq!(response["error"]["code"], code);
            assert_eq!(calls(&generation).await, (0, 0));
        }
        assert!(reread_draft(&store).await.is_none());
        server.abort();
    }

    #[tokio::test]
    async fn generate_http_rejects_business_records_core_tokens_and_instruction_leaks_before_generation_ports() {
        let mut with_default = source();
        with_default["fields"][0]["default"] = serde_json::json!("PRODUCTION-RECORD-918273");
        let mut with_audience = source();
        with_audience["fields"][0]["audience"] =
            Value::Array(vec![serde_json::json!("managers")]);
        let mut core_collection = source();
        core_collection["storage"]["collection"] = serde_json::json!("ext_core_records");
        let mut core_id = source();
        core_id["id"] = serde_json::json!("menu_core_record");
        let mut core_field_context = context();
        core_field_context
            .approved_extension_fields
            .insert("shift.note_core".to_owned());
        let mut core_field = source();
        core_field["fields"][0]["extensionField"] = serde_json::json!("shift.note_core");
        let mut locked_context = context();
        locked_context.field_access.insert(
            "locked_note".to_owned(),
            FieldAccess {
                locked: true,
                readable: true,
            },
        );
        let mut locked_source = source();
        locked_source["fields"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "locked_note",
            "label": "Locked Secret Label",
            "kind": "text",
            "required": false,
            "extensionField": "shift.locked"
        }));
        let cases: Vec<(Value, MenuGenerationContext, String)> = vec![
            (
                with_default,
                context(),
                "Draft a shift record menu".to_owned(),
            ),
            (
                with_audience,
                context(),
                "Draft a menu for managers".to_owned(),
            ),
            (
                core_collection,
                context(),
                "Draft a shift record menu".to_owned(),
            ),
            (
                core_id,
                context(),
                "Draft a shift record menu".to_owned(),
            ),
            (
                core_field,
                core_field_context,
                "Draft a shift record menu".to_owned(),
            ),
            (
                locked_source,
                locked_context,
                "Draft the Locked Secret Label menu".to_owned(),
            ),
        ];
        for (value, ctx, instruction) in cases {
            let mut generation = fake_generation();
            let mut store = FakeStore { draft: None };
            let input = MenuGenerationHttpInput {
                source: value,
                instruction,
                synthetic_row_count: 2,
            };
            let error = generate_http(&mut generation, &mut store, &ctx, &input)
                .await
                .unwrap_err();
            assert_eq!(error.code, "MENU_GENERATION_REQUEST_INVALID");
            assert_eq!(generation.resolve_calls, 0);
            assert_eq!(generation.generate_calls, 0);
            assert!(store.draft.is_none());
        }
        let mut bomb_context = context();
        bomb_context.field_access.clear();
        let mut bomb_fields = Vec::new();
        for index in 0..100 {
            bomb_context
                .approved_extension_fields
                .insert(format!("shift.f{index}"));
            bomb_context.field_access.insert(
                format!("field_{index}"),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            );
            bomb_fields.push(serde_json::json!({
                "name": format!("field_{index}"),
                "label": format!("Field {index}"),
                "kind": "text",
                "required": false,
                "extensionField": format!("shift.f{index}"),
                "validation": {"minLength": MAX_SYNTHETIC_MIN_LENGTH}
            }));
        }
        let mut bomb = source();
        bomb["fields"] = Value::Array(bomb_fields);
        let mut generation = fake_generation();
        let mut store = FakeStore { draft: None };
        let input = MenuGenerationHttpInput {
            source: bomb,
            instruction: "Draft a shift record menu".to_owned(),
            synthetic_row_count: MAX_SYNTHETIC_ROWS,
        };
        let error = generate_http(&mut generation, &mut store, &bomb_context, &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_REQUEST_INVALID");
        assert_eq!(generation.resolve_calls, 0);
        assert_eq!(generation.generate_calls, 0);
        assert!(store.draft.is_none());
    }

    #[tokio::test]
    async fn http_generate_rejects_provider_and_record_claims_before_generation_ports() {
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
        for field in [
            "provider",
            "model",
            "endpoint",
            "baseUrl",
            "apiKey",
            "funding",
            "connectionId",
            "records",
            "rows",
            "values",
            "submissions",
            "syntheticRows",
            "data",
        ] {
            let mut claimed = serde_json::from_str::<Value>(&generate_body(source())).unwrap();
            claimed[field] = serde_json::json!("evil");
            let (status, response) = http(
                addr,
                post(path, "menu-gen-key-provider", &claimed.to_string()),
            )
            .await;
            assert_eq!(status, 422, "{field}");
            assert_eq!(
                response["error"]["code"], "MENU_GENERATION_REQUEST_INVALID",
                "{field}"
            );
        }
        assert_eq!(calls(&generation).await, (0, 0));
        assert!(keys.lock().unwrap().is_empty());
        let mut nested = source();
        nested["provider"] = serde_json::json!("evil.example");
        let (status, response) = http(
            addr,
            post(path, "menu-gen-key-nested", &generate_body(nested)),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(response["error"]["code"], "MENU_DEFINITION_INVALID");
        assert_eq!(calls(&generation).await, (0, 0));
        let mut record = source();
        record["fields"][0]["default"] = serde_json::json!("PRODUCTION-RECORD-918273");
        let (status, response) = http(
            addr,
            post(path, "menu-gen-key-record", &generate_body(record)),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(response["error"]["code"], "MENU_GENERATION_REQUEST_INVALID");
        assert_eq!(calls(&generation).await, (0, 0));
        assert!(reread_draft(&store).await.is_none());
        server.abort();
    }
}
