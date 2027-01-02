//! Native HTTP ingress for the retained TS `betaHandler("beta")` draft
//! branches: `POST drafts`, `POST drafts/{id}` and
//! `POST drafts/{id}/publish` under
//! `/api/v1/holdings/{holding_slug}/beta`.
//!
//! This is the `/beta/drafts*` alias the wave-1 census prescribed: the
//! Apps mount already pre-empts these paths through
//! `nativeSaveDraft`/`nativePublishDraft` to the native `/feed/drafts*`
//! routes, so the alias applies the same shape transform (create drops a
//! body `id`; publish renames `expectedVersion` to `version`) and then
//! runs the same `decode_social_command` + `SocialHttpBackend::command`
//! owner path as the feed routes. Transport order mirrors TS
//! `betaBody`: origin-if-present, 24000-byte cap (`413
//! INPUT_TOO_LARGE`), `INVALID_JSON`, the beta Idempotency-Key rule,
//! then the `postDraftSchema`-shaped validation (`422
//! VALIDATION_FAILED`, first issue in schema order). Replies keep the
//! TS wrapper envelope (`{data}` plus `canonicalDestinationLinks`).
//! The router is not wired in composition; the lead mounts it with the
//! existing social backend targets behind the gateway beta routing.
use crate::adapters::collaboration_work_http::canonical_destination_links;
use crate::adapters::http_ingress::{bounded, error_response, unique_header, valid_origin};
use crate::adapters::social_http::{SocialHttpBackend, SocialHttpCommandRequest};
use crate::adapters::social_http_wire::{MAX_EXPECTED_VERSION, decode_social_command};
use crate::domain::beta_reads::{
    MAX_BODY, command_key_required, expected_array, expected_string, valid_command_key,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

#[derive(Clone)]
pub struct BetaDraftsTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn SocialHttpBackend>,
}

pub struct BetaDraftsState {
    targets: BTreeMap<(String, String), BetaDraftsTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "BETA_DRAFTS_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn too_large() -> BusinessError {
    BusinessError::invalid("INPUT_TOO_LARGE", "Please shorten your request.")
}

/// TS betaBody answers 413 INPUT_TOO_LARGE; no FailureKind maps to 413.
fn beta_error(error: BusinessError) -> Response {
    if error.code == "INPUT_TOO_LARGE" {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
        )
            .into_response();
    }
    error_response(error)
}

fn target<'a>(
    state: &'a BetaDraftsState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a BetaDraftsTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

pub fn beta_drafts_router(targets: Vec<BetaDraftsTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.host, &target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/beta/drafts",
            post(create_draft),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/drafts/{draft_id}",
            post(update_draft),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/beta/drafts/{draft_id}/publish",
            post(publish_draft),
        )
        .with_state(Arc::new(BetaDraftsState {
            targets: configured,
        })))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DraftKind {
    Save,
    Publish,
}

async fn create_draft(
    State(state): State<Arc<BetaDraftsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    beta_draft_command(state, slug, None, DraftKind::Save, request).await
}

async fn update_draft(
    State(state): State<Arc<BetaDraftsState>>,
    Path((slug, draft_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    beta_draft_command(state, slug, Some(draft_id), DraftKind::Save, request).await
}

async fn publish_draft(
    State(state): State<Arc<BetaDraftsState>>,
    Path((slug, draft_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    beta_draft_command(state, slug, Some(draft_id), DraftKind::Publish, request).await
}

/// Shared beta draft ingress. Transport order mirrors TS `betaBody`
/// (origin-if-present, size cap, JSON) before the Idempotency-Key rule
/// and the draft schema validation, exactly as the retained TS
/// `application/api.ts` drafts branches run them.
async fn beta_draft_command(
    state: Arc<BetaDraftsState>,
    slug: String,
    draft_id: Option<String>,
    kind: DraftKind,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = async {
        let target = target(&state, &headers, &slug)?.clone();
        if let Some(origin) = unique_header(&headers, header::ORIGIN)?
            && origin != target.origin
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        if let Some(length) = unique_header(&headers, header::CONTENT_LENGTH)?
            && length.parse::<usize>().is_ok_and(|value| value > MAX_BODY)
        {
            return Err(too_large());
        }
        let bytes = to_bytes(request.into_body(), MAX_BODY)
            .await
            .map_err(|_| too_large())?;
        let source = std::str::from_utf8(&bytes).unwrap_or_default().to_owned();
        let raw: Value = serde_json::from_slice(&bytes)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Provide a JSON request."))?;
        let key_text = unique_header(&headers, KEY_HEADER)?
            .unwrap_or("")
            .to_owned();
        if !valid_command_key(&key_text) {
            return Err(command_key_required());
        }
        let (operation, normalized, ordered) = match kind {
            DraftKind::Save => {
                validate_draft_save(&raw)?;
                let mut normalized = raw.clone();
                if let Some(fields) = normalized.as_object_mut() {
                    // The Apps mount strips a body `id` on create; the
                    // path id (or the backend-derived draft id) owns
                    // identity on both beta save shapes.
                    fields.remove("id");
                    if let Some(version) = fields.get("expectedVersion") {
                        let version = int_value(version)?;
                        fields.insert("expectedVersion".to_owned(), serde_json::json!(version));
                    }
                }
                ("social.draft.save", normalized, Some(source))
            }
            DraftKind::Publish => {
                let version = validate_publish_version(&raw)?;
                (
                    "social.draft.publish",
                    serde_json::json!({"version": version}),
                    None,
                )
            }
        };
        let decoded = decode_social_command(operation, draft_id.as_deref(), None, &normalized)?;
        let key = CommandKey::new(key_text).map_err(|_| command_key_required())?;
        Ok((target, decoded, key, ordered))
    }
    .await;
    let (target, decoded, key, ordered) = match prepared {
        Ok(parts) => parts,
        Err(error) => return beta_error(error),
    };
    let receipt = target
        .backend
        .command(SocialHttpCommandRequest {
            host: &target.host,
            holding_slug: &slug,
            headers: &headers,
            change: decoded.change,
            input: decoded.input,
            ordered_input: ordered,
            key,
        })
        .await;
    match receipt {
        Ok(receipt) => bounded(canonical_destination_links(
            &serde_json::to_value(&receipt).unwrap_or_else(|_| serde_json::json!(receipt)),
        )),
        Err(error) => beta_error(error),
    }
}

fn validation_failed(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn expected_object(value: &Value) -> &'static str {
    match value {
        Value::Null => "Expected object, received null",
        Value::Bool(_) => "Expected object, received boolean",
        Value::Number(_) => "Expected object, received number",
        Value::String(_) => "Expected object, received string",
        Value::Array(_) => "Expected object, received array",
        Value::Object(_) => "Expected object, received object",
    }
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// Zod `.int()` scalar check shared by the draft version fields.
fn int_value(value: &Value) -> Result<i64, BusinessError> {
    let number = value.as_f64().ok_or_else(|| {
        validation_failed(match value {
            Value::Bool(_) => "Expected number, received boolean",
            Value::String(_) => "Expected number, received string",
            Value::Array(_) => "Expected number, received array",
            Value::Object(_) => "Expected number, received object",
            _ => "Expected number, received null",
        })
    })?;
    if !number.is_finite() || number.fract() != 0.0 {
        return Err(validation_failed("Expected integer, received float"));
    }
    if number > MAX_EXPECTED_VERSION as f64 {
        return Err(validation_failed(
            "Too big: expected int to be <=9007199254740991",
        ));
    }
    if number < -(MAX_EXPECTED_VERSION as f64) {
        return Err(validation_failed(
            "Too small: expected int to be >=-9007199254740991",
        ));
    }
    Ok(number as i64)
}

fn positive_int(value: &Value) -> Result<i64, BusinessError> {
    let number = int_value(value)?;
    if number < 1 {
        return Err(validation_failed("Number must be greater than 0"));
    }
    Ok(number)
}

fn bounded_string(
    value: &Value,
    min: usize,
    max: usize,
    max_message: &'static str,
) -> Result<(), BusinessError> {
    let Value::String(text) = value else {
        return Err(validation_failed(expected_string(value)));
    };
    let length = utf16_len(text);
    if length < min {
        return Err(validation_failed(
            "String must contain at least 1 character(s)",
        ));
    }
    if length > max {
        return Err(validation_failed(max_message));
    }
    Ok(())
}

fn required_string(
    fields: &serde_json::Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
    max_message: &'static str,
) -> Result<(), BusinessError> {
    match fields.get(key) {
        None => Err(validation_failed("Required")),
        Some(value) => bounded_string(value, min, max, max_message),
    }
}

/// TS publish branch: `z.number().int().positive().parse(input.expectedVersion)`.
fn validate_publish_version(raw: &Value) -> Result<i64, BusinessError> {
    match raw.get("expectedVersion") {
        None => Err(validation_failed("Required")),
        Some(value) => positive_int(value),
    }
}

/// TS `postDraftSchema` (`domain/social-home.ts`) for the beta save
/// branches, checked in schema shape order. Failures keep the `422
/// VALIDATION_FAILED` first-issue shape the TS error mapper emits;
/// `richContent` is `z.unknown()` and stays unchecked, as in TS.
fn validate_draft_save(raw: &Value) -> Result<(), BusinessError> {
    let Some(fields) = raw.as_object() else {
        return Err(validation_failed(expected_object(raw)));
    };
    required_string(
        fields,
        "body",
        0,
        30_000,
        "String must contain at most 30000 character(s)",
    )?;
    if let Some(content) = fields.get("content") {
        validate_content(content)?;
    }
    if let Some(mentions) = fields.get("mentions") {
        validate_mentions(mentions)?;
    }
    if let Some(audience) = fields.get("audience") {
        validate_audience(audience)?;
    }
    if let Some(sources) = fields.get("sources") {
        validate_sources(sources)?;
    }
    match fields.get("branchId") {
        None | Some(Value::Null) => {}
        Some(value) => bounded_string(
            value,
            0,
            160,
            "String must contain at most 160 character(s)",
        )?,
    }
    match fields.get("purpose") {
        None => {}
        Some(Value::String(value))
            if matches!(
                value.as_str(),
                "update" | "plan" | "blocker" | "handover" | "announcement"
            ) => {}
        Some(Value::String(_)) => {
            return Err(validation_failed(
                "Invalid enum value. Expected 'update' | 'plan' | 'blocker' | 'handover' | 'announcement'.",
            ));
        }
        Some(other) => return Err(validation_failed(expected_string(other))),
    }
    if let Some(version) = fields.get("expectedVersion") {
        positive_int(version)?;
    }
    Ok(())
}

fn validate_content(content: &Value) -> Result<(), BusinessError> {
    let Value::Array(blocks) = content else {
        return Err(validation_failed(expected_array(content)));
    };
    if blocks.len() > 100 {
        return Err(validation_failed(
            "Array must contain at most 100 element(s)",
        ));
    }
    for block in blocks {
        validate_content_block(block)?;
    }
    Ok(())
}

fn validate_content_block(block: &Value) -> Result<(), BusinessError> {
    let Some(fields) = block.as_object() else {
        return Err(validation_failed(expected_object(block)));
    };
    let kind = match fields.get("type") {
        None => return Err(validation_failed("Required")),
        Some(Value::String(value)) if value == "text" => "text",
        Some(Value::String(value)) if value == "image" => "image",
        Some(Value::String(_)) => {
            return Err(validation_failed(
                "Invalid discriminator value. Expected 'text' | 'image'",
            ));
        }
        Some(other) => return Err(validation_failed(expected_string(other))),
    };
    if kind == "text" {
        return required_string(
            fields,
            "text",
            0,
            30_000,
            "String must contain at most 30000 character(s)",
        );
    }
    required_string(
        fields,
        "slotId",
        1,
        160,
        "String must contain at most 160 character(s)",
    )?;
    match fields.get("attachmentId") {
        None => return Err(validation_failed("Required")),
        Some(Value::Null) => {}
        Some(value) => bounded_string(
            value,
            1,
            160,
            "String must contain at most 160 character(s)",
        )?,
    }
    required_string(
        fields,
        "name",
        1,
        255,
        "String must contain at most 255 character(s)",
    )?;
    if let Some(alt) = fields.get("alt") {
        bounded_string(alt, 0, 500, "String must contain at most 500 character(s)")?;
    }
    if let Some(width) = fields.get("width") {
        let width = int_value(width)?;
        if width < 25 {
            return Err(validation_failed(
                "Number must be greater than or equal to 25",
            ));
        }
        if width > 100 {
            return Err(validation_failed(
                "Number must be less than or equal to 100",
            ));
        }
    }
    Ok(())
}

fn validate_mentions(mentions: &Value) -> Result<(), BusinessError> {
    let Value::Array(items) = mentions else {
        return Err(validation_failed(expected_array(mentions)));
    };
    if items.len() > 20 {
        return Err(validation_failed(
            "Array must contain at most 20 element(s)",
        ));
    }
    for item in items {
        let Some(fields) = item.as_object() else {
            return Err(validation_failed(expected_object(item)));
        };
        match fields.get("kind") {
            None => return Err(validation_failed("Required")),
            Some(Value::String(value))
                if matches!(value.as_str(), "person" | "record" | "agent") => {}
            Some(Value::String(_)) => {
                return Err(validation_failed(
                    "Invalid enum value. Expected 'person' | 'record' | 'agent'.",
                ));
            }
            Some(other) => return Err(validation_failed(expected_string(other))),
        }
        required_string(
            fields,
            "targetId",
            1,
            260,
            "String must contain at most 260 character(s)",
        )?;
        required_string(
            fields,
            "label",
            1,
            160,
            "String must contain at most 160 character(s)",
        )?;
        match fields.get("start") {
            None => return Err(validation_failed("Required")),
            Some(value) => {
                if int_value(value)? < 0 {
                    return Err(validation_failed(
                        "Number must be greater than or equal to 0",
                    ));
                }
            }
        }
        match fields.get("end") {
            None => return Err(validation_failed("Required")),
            Some(value) => {
                positive_int(value)?;
            }
        }
    }
    Ok(())
}

fn validate_audience(audience: &Value) -> Result<(), BusinessError> {
    match audience {
        Value::Null => Ok(()),
        Value::Object(fields) => {
            let kind = match fields.get("kind") {
                None => return Err(validation_failed("Required")),
                Some(Value::String(value)) => value.as_str(),
                Some(other) => return Err(validation_failed(expected_string(other))),
            };
            match kind {
                "company" => Ok(()),
                "branch" | "department" | "team" | "project" => required_string(
                    fields,
                    "id",
                    1,
                    160,
                    "String must contain at most 160 character(s)",
                ),
                "participants" => validate_participants(fields),
                _ => Err(validation_failed(
                    "Invalid enum value. Expected 'company' | 'branch' | 'department' | 'participants' | 'team' | 'project'.",
                )),
            }
        }
        other => Err(validation_failed(expected_object(other))),
    }
}

fn validate_participants(fields: &serde_json::Map<String, Value>) -> Result<(), BusinessError> {
    let Some(users) = fields.get("userIds") else {
        return Err(validation_failed("Required"));
    };
    let Value::Array(items) = users else {
        return Err(validation_failed(expected_array(users)));
    };
    if items.is_empty() {
        return Err(validation_failed(
            "Array must contain at least 1 element(s)",
        ));
    }
    if items.len() > 20 {
        return Err(validation_failed(
            "Array must contain at most 20 element(s)",
        ));
    }
    for item in items {
        bounded_string(item, 1, 160, "String must contain at most 160 character(s)")?;
    }
    Ok(())
}

fn validate_sources(sources: &Value) -> Result<(), BusinessError> {
    let Value::Array(items) = sources else {
        return Err(validation_failed(expected_array(sources)));
    };
    if items.len() > 5 {
        return Err(validation_failed("Array must contain at most 5 element(s)"));
    }
    for item in items {
        let Some(fields) = item.as_object() else {
            return Err(validation_failed(expected_object(item)));
        };
        match fields.get("kind") {
            None => return Err(validation_failed("Required")),
            Some(Value::String(value))
                if matches!(
                    value.as_str(),
                    "staff_task" | "staff_project" | "pms_record"
                ) => {}
            Some(Value::String(_)) => {
                return Err(validation_failed(
                    "Invalid enum value. Expected 'staff_task' | 'staff_project' | 'pms_record'.",
                ));
            }
            Some(other) => return Err(validation_failed(expected_string(other))),
        }
        required_string(
            fields,
            "id",
            1,
            160,
            "String must contain at most 160 character(s)",
        )?;
        if let Some(version) = fields.get("version") {
            positive_int(version)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::social_http::{
        SocialHttpFuture, SocialHttpReadReply, SocialHttpReadRequest,
    };
    use crate::domain::social::{Change, Receipt};
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;
    use std::sync::Mutex;

    struct Captured {
        change: Change,
        input: Value,
        ordered_input: Option<String>,
        key: String,
    }

    struct FakeBackend {
        seen: Arc<Mutex<Vec<Captured>>>,
    }

    impl SocialHttpBackend for FakeBackend {
        fn read<'a>(
            &'a self,
            _request: SocialHttpReadRequest<'a>,
        ) -> SocialHttpFuture<'a, SocialHttpReadReply> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "UNUSED",
                    "Unused.",
                ))
            })
        }

        fn command<'a>(
            &'a self,
            request: SocialHttpCommandRequest<'a>,
        ) -> SocialHttpFuture<'a, Receipt> {
            let seen = self.seen.clone();
            Box::pin(async move {
                let receipt = match &request.change {
                    Change::SavePostDraft {
                        id,
                        expected_version,
                        ..
                    } => Receipt {
                        id: id
                            .clone()
                            .unwrap_or_else(|| format!("post-draft-{}", request.key.as_str())),
                        version: *expected_version,
                        status: "draft",
                    },
                    Change::PublishDraft { id, .. } => Receipt {
                        id: format!("post-{id}"),
                        version: 1,
                        status: "published",
                    },
                    other => panic!("unexpected change {other:?}"),
                };
                seen.lock().unwrap().push(Captured {
                    change: request.change,
                    input: request.input,
                    ordered_input: request.ordered_input,
                    key: request.key.as_str().to_owned(),
                });
                Ok(receipt)
            })
        }
    }

    async fn start(seen: Arc<Mutex<Vec<Captured>>>) -> std::net::SocketAddr {
        let router = beta_drafts_router(vec![BetaDraftsTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(FakeBackend { seen }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, Value, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(Value::Null),
            text,
        )
    }

    fn post(path: &str, body: &str, key: Option<&str>) -> String {
        let mut raw = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        raw
    }

    #[tokio::test]
    async fn save_create_and_update_reach_the_social_owner() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let create = r#"{"body":"Hello","purpose":"update","expectedVersion":1}"#;
        let (status, body, text) = http(
            addr,
            &post(
                "/api/v1/holdings/acme/beta/drafts",
                create,
                Some("draft-key-0002"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{text}");
        assert_eq!(body["data"]["id"], "post-draft-draft-key-0002");
        assert_eq!(body["data"]["version"], 1);
        assert_eq!(body["data"]["status"], "draft");
        assert!(text.contains("private, no-store"));

        let update = r#"{"id":"ignored","body":"Again","expectedVersion":2}"#;
        let (status, body, text) = http(
            addr,
            &post(
                "/api/v1/holdings/acme/beta/drafts/draft-9",
                update,
                Some("draft-key-0003"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{text}");
        assert_eq!(body["data"]["id"], "draft-9");
        assert_eq!(body["data"]["version"], 2);

        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        match &seen[0].change {
            Change::SavePostDraft {
                id,
                body,
                purpose,
                expected_version,
                ..
            } => {
                assert_eq!(*id, None);
                assert_eq!(body, "Hello");
                assert_eq!(purpose, "update");
                assert_eq!(*expected_version, 1);
            }
            other => panic!("unexpected change {other:?}"),
        }
        assert_eq!(seen[0].ordered_input.as_deref(), Some(create));
        assert_eq!(seen[0].key, "draft-key-0002");
        match &seen[1].change {
            Change::SavePostDraft {
                id,
                expected_version,
                ..
            } => {
                assert_eq!(id.as_deref(), Some("draft-9"));
                assert_eq!(*expected_version, 2);
            }
            other => panic!("unexpected change {other:?}"),
        }
        assert_eq!(seen[1].ordered_input.as_deref(), Some(update));
    }

    #[tokio::test]
    async fn publish_renames_expected_version_for_the_owner() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let (status, body, text) = http(
            addr,
            &post(
                "/api/v1/holdings/acme/beta/drafts/draft-9/publish",
                r#"{"expectedVersion":3}"#,
                Some("draft-key-0004"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{text}");
        assert_eq!(body["data"]["id"], "post-draft-9");
        assert_eq!(body["data"]["status"], "published");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(
            seen[0].change,
            Change::PublishDraft {
                id: "draft-9".to_owned(),
                version: 3,
            }
        );
        assert_eq!(seen[0].input, json!({"version": 3}));
        assert_eq!(seen[0].ordered_input, None);
    }

    #[tokio::test]
    async fn publish_version_validation_runs_before_the_owner() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let path = "/api/v1/holdings/acme/beta/drafts/draft-9/publish";
        for (body, message) in [
            ("{}", "Required"),
            (r#"{"expectedVersion":0}"#, "Number must be greater than 0"),
            (
                r#"{"expectedVersion":"3"}"#,
                "Expected number, received string",
            ),
            (
                r#"{"expectedVersion":1.5}"#,
                "Expected integer, received float",
            ),
        ] {
            let (status, reply, _) = http(addr, &post(path, body, Some("draft-key-0005"))).await;
            assert_eq!(status, 422, "{body}");
            assert_eq!(reply["error"]["code"], "VALIDATION_FAILED");
            assert_eq!(reply["error"]["message"], message, "{body}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn transport_checks_run_in_beta_body_order() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        let path = "/api/v1/holdings/acme/beta/drafts";
        // Invalid JSON wins over the missing key.
        let (status, body, _) = http(addr, &post(path, "not-json", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        assert_eq!(body["error"]["message"], "Provide a JSON request.");
        // Then the beta key rule (8..=120), not the feed key rule.
        let (status, body, _) = http(addr, &post(path, "{}", None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(body["error"]["message"], "Provide an Idempotency-Key.");
        let long_key = "k".repeat(121);
        let (status, body, _) = http(addr, &post(path, "{}", Some(&long_key))).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        // Oversize wins over the missing key (TS `> 24000`).
        let oversize = format!("{{\"a\":\"{}\"}}", "x".repeat(23_995));
        assert_eq!(oversize.len(), 24_003);
        let (status, body, _) = http(addr, &post(path, &oversize, None)).await;
        assert_eq!(status, 413);
        assert_eq!(body["error"]["code"], "INPUT_TOO_LARGE");
        assert_eq!(body["error"]["message"], "Please shorten your request.");
        // Origin-if-present runs first; an exact origin is accepted.
        let raw = "POST /api/v1/holdings/acme/beta/drafts HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nContent-Type: application/json\r\nContent-Length: 8\r\nConnection: close\r\n\r\nnot-json";
        let (status, body, _) = http(addr, raw).await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let raw = "POST /api/v1/holdings/acme/beta/drafts HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: 13\r\nIdempotency-Key: draft-key-0006\r\nConnection: close\r\n\r\n{\"body\":\"Hi\"}";
        let (status, _, text) = http(addr, raw).await;
        assert_eq!(status, 200, "{text}");
        // Unknown holding and duplicate/misconfigured targets fail closed.
        let (status, body, _) = http(
            addr,
            &post(
                "/api/v1/holdings/other/beta/drafts",
                "{}",
                Some("draft-key-0007"),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let backend: Arc<dyn SocialHttpBackend> = Arc::new(FakeBackend {
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        let target = || BetaDraftsTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(beta_drafts_router(vec![target(), target()]).is_err());
        let mut bad = target();
        bad.origin = "http://acme.example.test".into();
        assert!(beta_drafts_router(vec![bad]).is_err());
    }

    #[test]
    fn save_schema_validation_mirrors_post_draft_schema() {
        let cases: Vec<(Value, &str)> = vec![
            (json!([1, 2]), "Expected object, received array"),
            (json!({}), "Required"),
            (json!({"body": 3}), "Expected string, received number"),
            (
                json!({"body": "x".repeat(30_001)}),
                "String must contain at most 30000 character(s)",
            ),
            (
                json!({"body": "ok", "content": [{"type": "video"}]}),
                "Invalid discriminator value. Expected 'text' | 'image'",
            ),
            (
                json!({"body": "ok", "content": [{"type": "image", "slotId": "s"}]}),
                "Required",
            ),
            (
                json!({
                    "body": "ok",
                    "content": [{
                        "type": "image", "slotId": "s", "attachmentId": null,
                        "name": "n", "width": 10
                    }]
                }),
                "Number must be greater than or equal to 25",
            ),
            (
                json!({
                    "body": "ok",
                    "mentions": [{"kind": "bot", "targetId": "t", "label": "L", "start": 0, "end": 1}]
                }),
                "Invalid enum value. Expected 'person' | 'record' | 'agent'.",
            ),
            (
                json!({
                    "body": "ok",
                    "mentions": [{"kind": "person", "targetId": "t", "label": "L", "start": -1, "end": 1}]
                }),
                "Number must be greater than or equal to 0",
            ),
            (
                json!({"body": "ok", "audience": {"kind": "participants", "userIds": []}}),
                "Array must contain at least 1 element(s)",
            ),
            (
                json!({"body": "ok", "audience": {"kind": "galaxy"}}),
                "Invalid enum value. Expected 'company' | 'branch' | 'department' | 'participants' | 'team' | 'project'.",
            ),
            (
                json!({"body": "ok", "sources": [{"kind": "unknown", "id": "s1"}]}),
                "Invalid enum value. Expected 'staff_task' | 'staff_project' | 'pms_record'.",
            ),
            (
                json!({"body": "ok", "purpose": "later"}),
                "Invalid enum value. Expected 'update' | 'plan' | 'blocker' | 'handover' | 'announcement'.",
            ),
            (
                json!({"body": "ok", "expectedVersion": null}),
                "Expected number, received null",
            ),
            (
                json!({"body": "ok", "expectedVersion": 0}),
                "Number must be greater than 0",
            ),
        ];
        for (raw, message) in cases {
            let error = validate_draft_save(&raw).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED", "{raw}");
            assert_eq!(error.message, message, "{raw}");
        }
        // Schema order: body issues win over later field issues.
        let error = validate_draft_save(&json!({"purpose": "later"})).unwrap_err();
        assert_eq!(error.message, "Required");
        // A fully populated valid draft passes, unknown keys aside.
        validate_draft_save(&json!({
            "body": "Text",
            "content": [{"type": "text", "text": "Text"}],
            "mentions": [{"kind": "person", "targetId": "u1", "label": "User", "start": 0, "end": 4}],
            "audience": {"kind": "participants", "userIds": ["u1", "u2"]},
            "sources": [{"kind": "staff_task", "id": "t1", "version": 1}],
            "branchId": null,
            "purpose": "handover",
            "expectedVersion": 2,
            "unknown": true
        }))
        .unwrap();
    }
}
