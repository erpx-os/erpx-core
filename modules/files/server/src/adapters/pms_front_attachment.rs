//! PMS-front attachment executor (S6): the `frontPmsAttachmentRequest`
//! port of `modules/pms/server/src/application/front-attachments.ts`,
//! owner-local over the typed facts reads in
//! [`super::pms_front_attachment_reads`] and the
//! [`PmsFrontAttachmentBackend`] seam.
//!
//! Branch order, guards, codes and reply shaping mirror the retained TS
//! adapter exactly:
//!
//! - `pms.read` permission first (403 `PERMISSION_REQUIRED`), then the
//!   adapter origin re-check for non-GET (403 `ORIGIN_FORBIDDEN`); the
//!   work-projection ingress already asserted origin, this is parity.
//! - Withdraw (P4) runs the native command before any repository load:
//!   no link/set guard. Bind (P3) runs `setAllowed` first, like reserve.
//! - POST schema failures are 422 `VALIDATION_FAILED`; GET schema
//!   failures keep the retained route's 500 `INTERNAL_ERROR` (the GET
//!   handler converts only non-ApiError throws through `errorResponse`).
//!   JSON syntax errors are 500 `INTERNAL_ERROR` on every method.
//! - Replies are the adapter's `Response.json({data})` envelope
//!   (destination-link decoration injected by composition through
//!   [`PmsFrontContext::decorate_links`]) or, for content, the adapter's
//!   exact content headers. The reply struct is field-identical to the
//!   work-projection `FrontRawReply` so S0 maps it 1:1.

use super::pms_front_attachment_reads::{
    PmsLinkSet, PmsSetTarget, PmsUploadFact, is_pms_target_type,
};
use crate::adapters::attachment_http::{AttachmentContentHttpReply, AttachmentReadHttpFuture};
use crate::domain::attachment_command::valid_command_key;
use crate::domain::attachment_read::AttachmentListFilter;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

const SAFE_INT: i64 = 9_007_199_254_740_991;
const MAX_UPLOAD_BYTES: i64 = 10 * 1024 * 1024;
const COMPONENT_KINDS: [&str; 2] = ["record", "action"];

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn internal_error() -> BusinessError {
    err(
        FailureKind::InvalidInput,
        "INTERNAL_ERROR",
        "The request could not be completed.",
    )
}

/// POST-leg schema failure (422 `VALIDATION_FAILED`, first issue).
fn validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid file request.")
}

/// GET-leg schema failure: the retained GET handler surfaces Zod errors
/// as the 500 `INTERNAL_ERROR` fallback.
fn get_validation_failed() -> BusinessError {
    internal_error()
}

fn schema_error(post: bool) -> BusinessError {
    if post {
        validation_failed()
    } else {
        get_validation_failed()
    }
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "A valid Idempotency-Key is required.",
    )
}

fn origin_forbidden() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn writer_unavailable() -> BusinessError {
    err(
        FailureKind::Unavailable,
        "NATIVE_ATTACHMENT_WRITER_UNAVAILABLE",
        "The native file writer is unavailable.",
    )
}

fn context_changed(action: &str) -> BusinessError {
    // Retained messages differ per action; codes are static, so pick the
    // binding wording here and let `withdrawing` map below.
    let message = if action == "binding" {
        "Your work role changed. Reload before binding files."
    } else {
        "Your work role changed. Reload before withdrawing files."
    };
    err(FailureKind::Conflict, "WORK_CONTEXT_CHANGED", message)
}

fn command_request_invalid() -> BusinessError {
    BusinessError::invalid(
        "NATIVE_ATTACHMENT_COMMAND_REQUEST_INVALID",
        "Review the file request.",
    )
}

/// Verified Front actor facts (the `WorkContext` subset the TS adapter
/// and `nativePageContext` read). `authority`/`iam` stay JSON because
/// the ingress port carries them as opaque values; `modules`,
/// `assignment_scope` and the scope slugs have no FrontActorFacts
/// source today and stay empty/`None` until S0 enriches them.
#[derive(Clone, Debug)]
pub struct PmsFrontActor {
    pub user_id: String,
    pub holding_id: String,
    pub holding_slug: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: Option<String>,
    pub role: String,
    pub assignment_scope: Option<String>,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub authority: Value,
    pub iam: Value,
    pub modules: Vec<String>,
}

/// `NativeAttachmentPageContext` (native-attachments.ts): rendering
/// input from page authorization, never a grant. Built only after the
/// native-writer configuration check, exactly as the TS
/// `nativeCommand` ordering observes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsFrontPageContext {
    pub user_id: String,
    pub holding_id: String,
    pub holding_slug: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: Option<String>,
    pub role: String,
    pub assignment_scope: Option<String>,
    pub scope_kind: &'static str,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub authority_revision: i64,
    pub authority_assignment_version: i64,
    pub modules: Vec<String>,
    pub iam_permissions: Vec<String>,
}

fn page_context(
    actor: &PmsFrontActor,
    ctx: &PmsFrontContext<'_>,
    action: &str,
) -> Result<PmsFrontPageContext, BusinessError> {
    if ctx.holding_slug != actor.holding_slug {
        // TS client: slug mismatch is the read-context-changed 409,
        // mapped to WORK_CONTEXT_CHANGED by the failure mapper.
        return Err(err(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before retrying.",
        ));
    }
    let authority_revision = actor
        .authority
        .get("revision")
        .and_then(Value::as_i64)
        .ok_or_else(|| context_changed(action))?;
    let authority_assignment_version = actor
        .authority
        .get("assignmentVersion")
        .and_then(Value::as_i64)
        .ok_or_else(|| context_changed(action))?;
    let iam_permissions = actor
        .iam
        .get("permissions")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<String>>()
        })
        .ok_or_else(|| context_changed(action))?;
    let scope_kind = if actor.department_id.is_some() {
        "department"
    } else if actor.branch_id.is_some() {
        "branch"
    } else {
        "holding"
    };
    Ok(PmsFrontPageContext {
        user_id: actor.user_id.clone(),
        holding_id: actor.holding_id.clone(),
        holding_slug: actor.holding_slug.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        assignment_scope: actor.assignment_scope.clone(),
        scope_kind,
        branch_slug: actor.branch_slug.clone(),
        department_slug: actor.department_slug.clone(),
        authority_revision,
        authority_assignment_version,
        modules: actor.modules.clone(),
        iam_permissions,
    })
}

/// Composition-supplied invocation facts. `base_path` is the front
/// mount prefix (`/api/v1/front/{holding}/{company}/pms`) the reserve
/// leg rewrites `uploadUrl` against; the ingress port carries neither
/// slug, so S0 owns this string. `native_writer` mirrors the retained
/// `ERPX_NATIVE_ATTACHMENT_COMMAND_CONFIG` presence check.
pub struct PmsFrontContext<'a> {
    pub actor: &'a PmsFrontActor,
    pub expected_origin: &'a str,
    pub holding_slug: &'a str,
    pub base_path: &'a str,
    pub native_writer: bool,
    pub decorate_links: Option<fn(&mut Value)>,
}

/// One pre-parsed front attachment invocation (the work-projection
/// `FrontAttachmentRequest` shape, plus `content_length`, which the
/// ingress header facts do not carry yet — S0 plumbs it; absent is the
/// TS `Number(null) === 0` mismatch, never "unknown").
pub struct PmsFrontRequest<'a> {
    pub method: &'a str,
    pub segments: &'a [String],
    pub query: &'a [(String, String)],
    pub body: &'a [u8],
    pub origin: Option<&'a str>,
    pub idempotency_key: Option<&'a str>,
    pub content_type: Option<&'a str>,
    pub content_length: Option<i64>,
}

impl PmsFrontRequest<'_> {
    fn query_first(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Adapter reply: status, wire headers and exact body bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsFrontReply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Typed routing facts (TS `FrontPmsAttachmentRepository` fact reads).
/// Implementations execute the pinned owner reads; guards live in the
/// executor so tests can substitute facts without a pool.
pub trait PmsFrontFacts: Send + Sync {
    fn set_target<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
    ) -> AttachmentReadHttpFuture<'a, Option<PmsSetTarget>>;
    fn link_set<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
    ) -> AttachmentReadHttpFuture<'a, Option<PmsLinkSet>>;
    fn upload_fact<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
    ) -> AttachmentReadHttpFuture<'a, Option<PmsUploadFact>>;
}

/// Holding-pool facts over the r18 typed reads (unchanged).
pub struct PgPmsFrontFacts {
    pool: DatabasePool,
}

impl PgPmsFrontFacts {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PmsFrontFacts for PgPmsFrontFacts {
    fn set_target<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
    ) -> AttachmentReadHttpFuture<'a, Option<PmsSetTarget>> {
        Box::pin(
            super::pms_front_attachment_reads::pms_attachment_set_target(
                &self.pool, id, company_id,
            ),
        )
    }

    fn link_set<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
    ) -> AttachmentReadHttpFuture<'a, Option<PmsLinkSet>> {
        Box::pin(
            super::pms_front_attachment_reads::pms_attachment_link_set(
                &self.pool, id, company_id,
            ),
        )
    }

    fn upload_fact<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
    ) -> AttachmentReadHttpFuture<'a, Option<PmsUploadFact>> {
        Box::pin(
            super::pms_front_attachment_reads::pms_attachment_upload_fact(
                &self.pool, id, company_id, user_id,
            ),
        )
    }
}

/// One validated create-set command (`create` schema, POST P1).
pub struct PmsFrontCreateSet<'a> {
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub component_kind: &'a str,
    pub component_ref: Option<&'a str>,
    pub purpose_key: &'a str,
    pub expected_target_version: i64,
}

/// One validated reserve-file command (POST P2).
pub struct PmsFrontReserveFile<'a> {
    pub filename: &'a str,
    pub media_type: &'a str,
    pub bytes: i64,
    pub caption: Option<&'a str>,
    pub supersedes_link_id: Option<&'a str>,
}

/// Owner-service seam behind the front adapter (TS repository methods
/// minus the fact reads). Every method returns the retained service's
/// `data` value verbatim; bind/withdraw return the native client's
/// validated data only (the `{data, context}` envelope's context echo
/// check stays inside the Rust owner backend). Errors surface
/// verbatim (code/message/kind) as the TS service errors did.
pub trait PmsFrontAttachmentBackend: Send + Sync {
    fn list_sets<'a>(
        &'a self,
        actor: &'a PmsFrontActor,
        filter: AttachmentListFilter,
    ) -> AttachmentReadHttpFuture<'a, Value>;
    fn create_set<'a>(
        &'a self,
        actor: &'a PmsFrontActor,
        input: PmsFrontCreateSet<'a>,
        command_key: &'a str,
    ) -> AttachmentReadHttpFuture<'a, Value>;
    fn reserve_file<'a>(
        &'a self,
        actor: &'a PmsFrontActor,
        set_id: &'a str,
        input: PmsFrontReserveFile<'a>,
        command_key: &'a str,
    ) -> AttachmentReadHttpFuture<'a, Value>;
    fn link_status<'a>(
        &'a self,
        actor: &'a PmsFrontActor,
        link_id: &'a str,
    ) -> AttachmentReadHttpFuture<'a, Value>;
    fn content<'a>(
        &'a self,
        actor: &'a PmsFrontActor,
        link_id: &'a str,
        variant: &'a str,
    ) -> AttachmentReadHttpFuture<'a, AttachmentContentHttpReply>;
    fn complete_upload<'a>(
        &'a self,
        actor: &'a PmsFrontActor,
        upload_id: &'a str,
        bytes: &'a [u8],
    ) -> AttachmentReadHttpFuture<'a, Value>;
    fn bind_pms_record<'a>(
        &'a self,
        actor: &'a PmsFrontActor,
        page: &'a PmsFrontPageContext,
        set_id: &'a str,
        expected_target_version: i64,
        command_key: &'a str,
    ) -> AttachmentReadHttpFuture<'a, Value>;
    fn withdraw<'a>(
        &'a self,
        actor: &'a PmsFrontActor,
        page: &'a PmsFrontPageContext,
        link_id: &'a str,
        reason: &'a str,
        command_key: &'a str,
    ) -> AttachmentReadHttpFuture<'a, Value>;
}

fn scalars(value: &str) -> usize {
    value.chars().count()
}

/// TS `encodeURIComponent` (unreserved `A-Za-z0-9-_.!~*'()` kept).
fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')')
        {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn require_pms_read(actor: &PmsFrontActor) -> Result<(), BusinessError> {
    // TS `requirePermission(actor, 'pms.read')`: exact membership in
    // `iam.permissions` (the role-catalogue fallback applies only when
    // permissions are absent, which a verified Front actor never is).
    let granted = actor
        .iam
        .get("permissions")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items
                .iter()
                .any(|item| item.as_str() == Some("pms.read"))
        });
    if granted {
        Ok(())
    } else {
        Err(err(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ))
    }
}

fn command_key(request: &PmsFrontRequest<'_>) -> Result<String, BusinessError> {
    match request.idempotency_key {
        Some(key) if valid_command_key(key) => Ok(key.to_owned()),
        _ => Err(command_key_required()),
    }
}

fn json_body(body: &[u8]) -> Result<Value, BusinessError> {
    serde_json::from_slice(body).map_err(|_| internal_error())
}

fn object(body: &Value, post: bool) -> Result<&serde_json::Map<String, Value>, BusinessError> {
    body.as_object().ok_or_else(|| schema_error(post))
}

fn req_str<'a>(
    map: &'a serde_json::Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
    post: bool,
) -> Result<&'a str, BusinessError> {
    let value = map
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| schema_error(post))?;
    if !(min..=max).contains(&scalars(value)) {
        return Err(schema_error(post));
    }
    Ok(value)
}

fn opt_str<'a>(
    map: &'a serde_json::Map<String, Value>,
    key: &str,
    max: usize,
    post: bool,
) -> Result<Option<&'a str>, BusinessError> {
    // Zod `.optional()` admits absent, never explicit null.
    match map.get(key) {
        None => Ok(None),
        Some(Value::String(value)) if scalars(value) <= max => Ok(Some(value)),
        _ => Err(schema_error(post)),
    }
}

fn req_positive_int(
    map: &serde_json::Map<String, Value>,
    key: &str,
    post: bool,
) -> Result<i64, BusinessError> {
    let value = map
        .get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| schema_error(post))?;
    if !(1..=SAFE_INT).contains(&value) {
        return Err(schema_error(post));
    }
    Ok(value)
}

fn req_pms_target(
    map: &serde_json::Map<String, Value>,
    post: bool,
) -> Result<&str, BusinessError> {
    let value = req_str(map, "targetType", 1, 180, post)?;
    if is_pms_target_type(value) {
        Ok(value)
    } else {
        Err(schema_error(post))
    }
}

async fn set_allowed<F: PmsFrontFacts + ?Sized>(
    facts: &F,
    actor: &PmsFrontActor,
    set_id: &str,
) -> Result<PmsSetTarget, BusinessError> {
    let row = facts.set_target(set_id, &actor.company_id).await?;
    match row {
        Some(target) if is_pms_target_type(&target.target_type) => Ok(target),
        _ => Err(err(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Hotel file set not found.",
        )),
    }
}

async fn link_guard<F: PmsFrontFacts + ?Sized>(
    facts: &F,
    actor: &PmsFrontActor,
    link_id: &str,
) -> Result<PmsLinkSet, BusinessError> {
    facts
        .link_set(link_id, &actor.company_id)
        .await?
        .ok_or_else(|| {
            err(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Hotel file link not found.",
            )
        })
}

fn json_reply(ctx: &PmsFrontContext<'_>, mut data: Value, status: u16) -> PmsFrontReply {
    if let Some(decorate) = ctx.decorate_links {
        decorate(&mut data);
    }
    PmsFrontReply {
        status,
        headers: vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            ("cache-control".to_owned(), "private, no-store".to_owned()),
        ],
        body: serde_json::json!({ "data": data }).to_string().into_bytes(),
    }
}

/// TS native-client identifier gate (`text(value, 200)` + no controls),
/// applied to withdraw link ids after the page-context build.
fn native_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
}

fn action_not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Hotel file action not found.",
    )
}

/// Query coercion for G3 `expectedTargetVersion`
/// (`z.coerce.number().int().positive().optional()`).
fn coerce_positive_int(raw: &str) -> Option<i64> {
    let number: f64 = raw.trim().parse().ok()?;
    if !number.is_finite() || number.fract() != 0.0 || !(1.0..=SAFE_INT as f64).contains(&number) {
        return None;
    }
    Some(number as i64)
}

fn list_filter(request: &PmsFrontRequest<'_>) -> Result<AttachmentListFilter, BusinessError> {
    // `Object.fromEntries(query)`: last duplicate wins, unknowns stripped.
    let get = |name: &str| {
        request
            .query
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    let target_type = get("targetType").ok_or_else(get_validation_failed)?;
    if !is_pms_target_type(target_type) || !(1..=180).contains(&scalars(target_type)) {
        return Err(get_validation_failed());
    }
    let target_id = get("targetId").ok_or_else(get_validation_failed)?;
    if !(1..=180).contains(&scalars(target_id)) {
        return Err(get_validation_failed());
    }
    let purpose_key = get("purposeKey");
    let component_kind = match get("componentKind") {
        None => None,
        Some(kind) if COMPONENT_KINDS.contains(&kind) => Some(kind),
        Some(_) => return Err(get_validation_failed()),
    };
    let expected = match get("expectedTargetVersion") {
        None => None,
        Some(raw) => Some(coerce_positive_int(raw).ok_or_else(get_validation_failed)?),
    };
    AttachmentListFilter::new(
        target_type,
        target_id,
        purpose_key.map(str::to_owned),
        component_kind.map(str::to_owned),
        expected,
    )
}

fn create_set_input(body: &Value) -> Result<PmsFrontCreateSet<'_>, BusinessError> {
    let map = object(body, true)?;
    let target_type = req_pms_target(map, true)?;
    let target_id = req_str(map, "targetId", 1, 180, true)?;
    let component_kind = req_str(map, "componentKind", 1, 180, true)?;
    if !COMPONENT_KINDS.contains(&component_kind) {
        return Err(validation_failed());
    }
    let component_ref = opt_str(map, "componentRef", 180, true)?;
    let purpose_key = req_str(map, "purposeKey", 1, 80, true)?;
    let expected_target_version = req_positive_int(map, "expectedTargetVersion", true)?;
    Ok(PmsFrontCreateSet {
        target_type,
        target_id,
        component_kind,
        component_ref,
        purpose_key,
        expected_target_version,
    })
}

fn reserve_input(body: &Value) -> Result<PmsFrontReserveFile<'_>, BusinessError> {
    let map = object(body, true)?;
    let filename = req_str(map, "filename", 1, 255, true)?;
    let media_type = req_str(map, "mediaType", 1, 100, true)?;
    let bytes = req_positive_int(map, "bytes", true)?;
    if bytes > MAX_UPLOAD_BYTES {
        return Err(validation_failed());
    }
    let caption = opt_str(map, "caption", 1000, true)?;
    let supersedes_link_id = match opt_str(map, "supersedesLinkId", 180, true)? {
        Some(value) if scalars(value) >= 1 => Some(value),
        Some(_) => return Err(validation_failed()),
        None => None,
    };
    Ok(PmsFrontReserveFile {
        filename,
        media_type,
        bytes,
        caption,
        supersedes_link_id,
    })
}

/// P2 `uploadUrl` rewrite: the reserved reply's URL is replaced with
/// `{base}/uploads/{encodeURIComponent(uploadIntentId)}/content`
/// (query cleared by construction). A missing intent id mirrors the
/// TS `encodeURIComponent(undefined)` == `"undefined"` outcome.
fn rewrite_upload_url(ctx: &PmsFrontContext<'_>, mut result: Value) -> Value {
    let intent = result
        .get("uploadIntentId")
        .and_then(Value::as_str)
        .unwrap_or("undefined");
    let base = ctx.base_path.trim_end_matches('/');
    let url = format!(
        "{base}/uploads/{}/content",
        encode_uri_component(intent)
    );
    if let Some(map) = result.as_object_mut() {
        map.insert("uploadUrl".to_owned(), Value::String(url));
    }
    result
}

/// Lite native-reply validation (TS `bindResult`): exact
/// `{setId, version, manifest}` data for this set at the next version.
/// Tenant/manifest field detail stays with the owner backend.
fn validate_bind_data(data: &Value, set_id: &str, expected: i64) -> Result<(), BusinessError> {
    let valid = data.get("setId").and_then(Value::as_str) == Some(set_id)
        && data.get("version").and_then(Value::as_i64) == Some(expected + 1)
        && data.get("manifest").is_some_and(Value::is_array);
    if valid {
        Ok(())
    } else {
        Err(writer_unavailable())
    }
}

/// Lite native-reply validation (TS withdraw): the canonical withdrawn
/// status row (`linkState`/`bindable`/`withdrawnAt`).
fn validate_withdraw_data(data: &Value) -> Result<(), BusinessError> {
    let valid = data.get("linkState").and_then(Value::as_str) == Some("withdrawn")
        && data.get("bindable") == Some(&Value::Bool(false))
        && data
            .get("withdrawnAt")
            .is_some_and(|value| !value.is_null());
    if valid {
        Ok(())
    } else {
        Err(writer_unavailable())
    }
}

/// TS adapter content reply (`content:` in the PMS wiring): exact
/// headers, `preview-` wire filename for inline reads, CSP only when
/// inline. Byte/checksum verification stays with the owner content
/// use case behind the backend seam, as in TS.
fn content_reply(reply: AttachmentContentHttpReply) -> PmsFrontReply {
    let wire_name = if reply.inline {
        format!("preview-{}", reply.filename)
    } else {
        reply.filename.clone()
    };
    let disposition = format!(
        "{}; filename*=UTF-8''{}",
        if reply.inline { "inline" } else { "attachment" },
        encode_uri_component(&wire_name)
    );
    let mut headers = vec![
        ("content-type".to_owned(), reply.media_type),
        ("content-disposition".to_owned(), disposition),
        ("cache-control".to_owned(), "private, no-store".to_owned()),
        (
            "x-content-type-options".to_owned(),
            "nosniff".to_owned(),
        ),
        ("accept-ranges".to_owned(), "none".to_owned()),
    ];
    if reply.inline {
        headers.push((
            "content-security-policy".to_owned(),
            "sandbox; default-src 'none'".to_owned(),
        ));
    }
    PmsFrontReply {
        status: 200,
        headers,
        body: reply.body,
    }
}

/// `readBoundedUploadBody` over the ingress-buffered body: header
/// declaration first, then exact streamed length. Never truncates.
fn bounded_upload(
    request: &PmsFrontRequest<'_>,
    declared_bytes: i64,
) -> Result<(), BusinessError> {
    let size_error = |message: &'static str| {
        BusinessError::invalid("UPLOAD_SIZE", message)
    };
    if !(1..=MAX_UPLOAD_BYTES).contains(&declared_bytes)
        || request.content_length.unwrap_or(0) != declared_bytes
    {
        return Err(size_error(
            "Content-Length must exactly match the bounded file reservation.",
        ));
    }
    let actual = request.body.len() as i64;
    if actual > declared_bytes {
        return Err(size_error("The uploaded bytes exceed the file reservation."));
    }
    if actual != declared_bytes {
        return Err(size_error("The uploaded bytes do not match Content-Length."));
    }
    Ok(())
}

/// Front PMS attachment dispatch (`frontPmsAttachmentRequest`):
/// permission, adapter origin, then the TS branch chain in order —
/// native withdraw ahead of any repository load, set/link/upload
/// guards through [`PmsFrontFacts`], and the `Hotel file action not
/// found.` fallthrough for every unmatched shape.
pub async fn execute_pms_front_attachment<B, F>(
    backend: &B,
    facts: &F,
    ctx: &PmsFrontContext<'_>,
    request: &PmsFrontRequest<'_>,
) -> Result<PmsFrontReply, BusinessError>
where
    B: PmsFrontAttachmentBackend + ?Sized,
    F: PmsFrontFacts + ?Sized,
{
    let actor = ctx.actor;
    require_pms_read(actor)?;
    if request.method != "GET" && request.origin != Some(ctx.expected_origin) {
        return Err(origin_forbidden());
    }
    let kind = request.segments.first().map(String::as_str).unwrap_or("");
    let id = request.segments.get(1).map(String::as_str).unwrap_or("");
    let action = request.segments.get(2).map(String::as_str).unwrap_or("");
    let len = request.segments.len();

    // P4 withdraw: native command runs before repository load; the
    // link/set guards below never see this leg.
    if kind == "attachment-links"
        && !id.is_empty()
        && len == 3
        && action == "withdraw"
        && request.method == "POST"
    {
        let body = json_body(request.body)?;
        let map = object(&body, true)?;
        let reason = req_str(map, "reason", 3, 1000, true)?;
        let key = command_key(request)?;
        if !ctx.native_writer {
            return Err(writer_unavailable());
        }
        let page = page_context(actor, ctx, "withdrawing")?;
        if !native_identifier(id) || id.contains('/') || id.contains('\\') {
            return Err(command_request_invalid());
        }
        let reason = reason.trim();
        if !(3..=1000).contains(&scalars(reason)) {
            return Err(command_request_invalid());
        }
        let data = backend.withdraw(actor, &page, id, reason, &key).await?;
        validate_withdraw_data(&data)?;
        return Ok(json_reply(ctx, data, 200));
    }

    // G3 list / P1 create on the bare collection.
    if kind == "attachment-sets" && len == 1 {
        if request.method == "GET" {
            let filter = list_filter(request)?;
            let data = backend.list_sets(actor, filter).await?;
            return Ok(json_reply(ctx, data, 200));
        }
        if request.method == "POST" {
            let body = json_body(request.body)?;
            let input = create_set_input(&body)?;
            let key = command_key(request)?;
            let data = backend.create_set(actor, input, &key).await?;
            return Ok(json_reply(ctx, data, 201));
        }
    }

    // P2 reserve / P3 bind on a guarded set.
    if kind == "attachment-sets" && !id.is_empty() && len == 3 && request.method == "POST" {
        set_allowed(facts, actor, id).await?;
        if action == "files" {
            let body = json_body(request.body)?;
            let input = reserve_input(&body)?;
            let key = command_key(request)?;
            let data = backend.reserve_file(actor, id, input, &key).await?;
            let data = rewrite_upload_url(ctx, data);
            return Ok(json_reply(ctx, data, 201));
        }
        if action == "bind" {
            let body = json_body(request.body)?;
            let map = object(&body, true)?;
            let expected = req_positive_int(map, "expectedTargetVersion", true)?;
            let key = command_key(request)?;
            if !ctx.native_writer {
                return Err(writer_unavailable());
            }
            let page = page_context(actor, ctx, "binding")?;
            let data = backend
                .bind_pms_record(actor, &page, id, expected, &key)
                .await?;
            validate_bind_data(&data, id, expected)?;
            return Ok(json_reply(ctx, data, 200));
        }
    }

    // G4 status / G5 content behind link + set guards.
    if kind == "attachment-links" && !id.is_empty() && len == 3 {
        let link = link_guard(facts, actor, id).await?;
        set_allowed(facts, actor, &link.set_id).await?;
        if action == "status" && request.method == "GET" {
            let data = backend.link_status(actor, id).await?;
            return Ok(json_reply(ctx, data, 200));
        }
        if action == "content" && request.method == "GET" {
            let variant = match request.query_first("variant") {
                None | Some("original") => "original",
                Some("preview") => "preview",
                Some(_) => return Err(get_validation_failed()),
            };
            let reply = backend.content(actor, id, variant).await?;
            return Ok(content_reply(reply));
        }
    }

    // U1 PUT upload completion behind the upload + set guards.
    if kind == "uploads"
        && !id.is_empty()
        && action == "content"
        && len == 3
        && request.method == "PUT"
    {
        let fact = facts
            .upload_fact(id, &actor.company_id, &actor.user_id)
            .await?;
        let fact = match fact {
            Some(fact) if fact.attachment_set_id.is_some() => fact,
            _ => {
                return Err(err(
                    FailureKind::NotFound,
                    "UPLOAD_NOT_FOUND",
                    "Hotel upload not found.",
                ));
            }
        };
        set_allowed(facts, actor, fact.attachment_set_id.as_deref().expect("checked"))
            .await?;
        // TS compares the lowercased header against the reserved
        // value verbatim; a missing reserved type mismatches all.
        let media_ok = match (request.content_type, fact.media_type.as_deref()) {
            (Some(header), Some(reserved)) => {
                header.split(';').next().unwrap_or("").trim().to_lowercase() == reserved
            }
            _ => false,
        };
        if !media_ok {
            return Err(BusinessError::invalid(
                "UPLOAD_TYPE",
                "Content-Type must match the reserved file type.",
            ));
        }
        bounded_upload(request, fact.declared_bytes)?;
        let data = backend.complete_upload(actor, id, request.body).await?;
        return Ok(json_reply(ctx, data, 200));
    }

    Err(action_not_found())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeFacts {
        sets: HashMap<String, String>,
        links: HashMap<String, String>,
        uploads: HashMap<String, PmsUploadFact>,
    }

    impl FakeFacts {
        fn seeded() -> Self {
            let mut facts = FakeFacts::default();
            facts.sets.insert("set-1".into(), "pms_stay".into());
            facts.sets.insert("set-x".into(), "project_task".into());
            facts.links.insert("link-1".into(), "set-1".into());
            facts.links.insert("link-x".into(), "set-x".into());
            facts.uploads.insert(
                "up-1".into(),
                PmsUploadFact {
                    attachment_set_id: Some("set-1".into()),
                    declared_bytes: 5,
                    media_type: Some("image/png".into()),
                },
            );
            facts
        }
    }

    impl PmsFrontFacts for FakeFacts {
        fn set_target<'a>(
            &'a self,
            id: &'a str,
            _company_id: &'a str,
        ) -> AttachmentReadHttpFuture<'a, Option<PmsSetTarget>> {
            let row = self
                .sets
                .get(id)
                .map(|target| PmsSetTarget {
                    target_type: target.clone(),
                });
            Box::pin(async move { Ok(row) })
        }

        fn link_set<'a>(
            &'a self,
            id: &'a str,
            _company_id: &'a str,
        ) -> AttachmentReadHttpFuture<'a, Option<PmsLinkSet>> {
            let row = self
                .links
                .get(id)
                .map(|set_id| PmsLinkSet {
                    set_id: set_id.clone(),
                });
            Box::pin(async move { Ok(row) })
        }

        fn upload_fact<'a>(
            &'a self,
            id: &'a str,
            _company_id: &'a str,
            _user_id: &'a str,
        ) -> AttachmentReadHttpFuture<'a, Option<PmsUploadFact>> {
            let row = self.uploads.get(id).cloned();
            Box::pin(async move { Ok(row) })
        }
    }

    #[derive(Default)]
    struct FakeBackend {
        calls: Mutex<Vec<String>>,
        stored: Mutex<Vec<u8>>,
    }

    impl FakeBackend {
        fn note(&self, call: String) {
            self.calls.lock().expect("lock").push(call);
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("lock").clone()
        }
    }

    fn content_reply(body: Vec<u8>, inline: bool) -> AttachmentContentHttpReply {
        AttachmentContentHttpReply {
            media_type: "image/png".into(),
            filename: "stay photo.png".into(),
            inline,
            body,
            checksum_sha256: "0".repeat(64),
        }
    }

    impl PmsFrontAttachmentBackend for FakeBackend {
        fn list_sets<'a>(
            &'a self,
            _actor: &'a PmsFrontActor,
            filter: AttachmentListFilter,
        ) -> AttachmentReadHttpFuture<'a, Value> {
            self.note(format!(
                "list|{}|{}|{:?}|{:?}|{:?}",
                filter.target_type(),
                filter.target_id(),
                filter.purpose_key(),
                filter.component_kind(),
                filter.expected_target_version()
            ));
            Box::pin(async move { Ok(json!([{"id": "set-1"}])) })
        }

        fn create_set<'a>(
            &'a self,
            _actor: &'a PmsFrontActor,
            input: PmsFrontCreateSet<'a>,
            key: &'a str,
        ) -> AttachmentReadHttpFuture<'a, Value> {
            self.note(format!(
                "create|{}|{}|{}|{}|{}|{key}",
                input.target_type,
                input.target_id,
                input.component_kind,
                input.purpose_key,
                input.expected_target_version
            ));
            Box::pin(async move { Ok(json!({"id": "set-new"})) })
        }

        fn reserve_file<'a>(
            &'a self,
            _actor: &'a PmsFrontActor,
            _set_id: &'a str,
            input: PmsFrontReserveFile<'a>,
            key: &'a str,
        ) -> AttachmentReadHttpFuture<'a, Value> {
            self.note(format!("reserve|{}|{}|{key}", input.filename, input.bytes));
            Box::pin(async move {
                Ok(json!({
                    "uploadIntentId": "up 1/x.png",
                    "uploadUrl": "/api/v1/holdings/acme/uploads/up-1/content",
                    "declaredBytes": input.bytes,
                }))
            })
        }

        fn link_status<'a>(
            &'a self,
            _actor: &'a PmsFrontActor,
            link_id: &'a str,
        ) -> AttachmentReadHttpFuture<'a, Value> {
            self.note(format!("status|{link_id}"));
            Box::pin(async move { Ok(json!({"linkState": "bound"})) })
        }

        fn content<'a>(
            &'a self,
            _actor: &'a PmsFrontActor,
            link_id: &'a str,
            variant: &'a str,
        ) -> AttachmentReadHttpFuture<'a, AttachmentContentHttpReply> {
            self.note(format!("content|{link_id}|{variant}"));
            let stored = self.stored.lock().expect("lock").clone();
            Box::pin(async move {
                Ok(content_reply(
                    if stored.is_empty() {
                        b"hello".to_vec()
                    } else {
                        stored
                    },
                    variant == "preview",
                ))
            })
        }

        fn complete_upload<'a>(
            &'a self,
            _actor: &'a PmsFrontActor,
            upload_id: &'a str,
            bytes: &'a [u8],
        ) -> AttachmentReadHttpFuture<'a, Value> {
            self.note(format!("complete|{upload_id}|{}", bytes.len()));
            *self.stored.lock().expect("lock") = bytes.to_vec();
            Box::pin(async move {
                Ok(json!({
                    "uploadIntentId": upload_id,
                    "attachmentLinkId": "link-1",
                    "sourceId": "src-1",
                    "state": "draft",
                    "status": "scan_pending",
                }))
            })
        }

        fn bind_pms_record<'a>(
            &'a self,
            _actor: &'a PmsFrontActor,
            page: &'a PmsFrontPageContext,
            set_id: &'a str,
            expected: i64,
            key: &'a str,
        ) -> AttachmentReadHttpFuture<'a, Value> {
            self.note(format!(
                "bind|{set_id}|{expected}|{}|{}|{}|{key}",
                page.scope_kind, page.authority_revision, page.holding_slug
            ));
            Box::pin(async move {
                Ok(json!({
                    "setId": set_id,
                    "version": expected + 1,
                    "manifest": [],
                }))
            })
        }

        fn withdraw<'a>(
            &'a self,
            _actor: &'a PmsFrontActor,
            _page: &'a PmsFrontPageContext,
            link_id: &'a str,
            reason: &'a str,
            key: &'a str,
        ) -> AttachmentReadHttpFuture<'a, Value> {
            self.note(format!("withdraw|{link_id}|{reason}|{key}"));
            Box::pin(async move {
                Ok(json!({
                    "linkState": "withdrawn",
                    "bindable": false,
                    "withdrawnAt": 42,
                }))
            })
        }
    }

    fn actor() -> PmsFrontActor {
        PmsFrontActor {
            user_id: "user-1".into(),
            holding_id: "h-1".into(),
            holding_slug: "acme".into(),
            company_id: "co-1".into(),
            branch_id: None,
            department_id: None,
            assignment_id: Some("asg-1".into()),
            role: "frontdesk".into(),
            assignment_scope: None,
            branch_slug: None,
            department_slug: None,
            authority: json!({"revision": 3, "assignmentVersion": 7}),
            iam: json!({"permissions": ["pms.read"]}),
            modules: vec![],
        }
    }

    fn ctx<'a>(actor: &'a PmsFrontActor) -> PmsFrontContext<'a> {
        PmsFrontContext {
            actor,
            expected_origin: "https://acme.example.test",
            holding_slug: "acme",
            base_path: "/api/v1/front/acme/beta/pms",
            native_writer: true,
            decorate_links: None,
        }
    }

    fn request<'a>(
        method: &'a str,
        segments: &'a [String],
        query: &'a [(String, String)],
        body: &'a [u8],
    ) -> PmsFrontRequest<'a> {
        PmsFrontRequest {
            method,
            segments,
            query,
            body,
            origin: Some("https://acme.example.test"),
            idempotency_key: Some("key-12345678"),
            content_type: Some("application/json"),
            content_length: None,
        }
    }

    fn segs(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| part.to_string()).collect()
    }

    fn query(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    fn data_of(reply: &PmsFrontReply) -> Value {
        serde_json::from_slice::<Value>(&reply.body).expect("json reply")["data"].clone()
    }

    #[tokio::test]
    async fn permission_precedes_origin() {
        let mut denied = actor();
        denied.iam = json!({"permissions": ["pos.read"]});
        let backend = FakeBackend::default();
        let facts = FakeFacts::seeded();
        let segments = segs(&["attachment-sets"]);
        let mut req = request("POST", &segments, &[], b"{}");
        req.origin = Some("https://other.example.test");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&denied), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn origin_gate_skips_get_only() {
        let actor = actor();
        let backend = FakeBackend::default();
        let facts = FakeFacts::seeded();
        let segments = segs(&["attachment-sets"]);
        let mut post = request("POST", &segments, &[], b"{}");
        post.origin = Some("https://other.example.test");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &post)
            .await
            .unwrap_err();
        assert_eq!(error.code, "ORIGIN_FORBIDDEN");
        // GET list parses before any origin concern.
        let list_query = query(&[("targetType", "pms_stay"), ("targetId", "stay-9")]);
        let mut get = request("GET", &segments, &list_query, b"");
        get.origin = Some("https://other.example.test");
        let reply = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &get)
            .await
            .unwrap();
        assert_eq!(reply.status, 200);
        assert_eq!(data_of(&reply), json!([{"id": "set-1"}]));
        assert!(backend.calls().iter().any(|call| call.starts_with("list|")));
    }

    #[tokio::test]
    async fn list_schema_and_filter() {
        let actor = actor();
        let backend = FakeBackend::default();
        let facts = FakeFacts::seeded();
        let segments = segs(&["attachment-sets"]);
        let bad_query = query(&[("targetType", "project_task"), ("targetId", "t-1")]);
        let bad = request("GET", &segments, &bad_query, b"");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &bad)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INTERNAL_ERROR");
        let ok_query = query(&[
            ("targetType", "pms_reservation"),
            ("targetId", "res-1"),
            ("targetId", "res-2"),
            ("purposeKey", "checkin"),
            ("componentKind", "record"),
            ("expectedTargetVersion", "4"),
            ("unknown", "stripped"),
        ]);
        let ok = request("GET", &segments, &ok_query, b"");
        execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &ok)
            .await
            .unwrap();
        assert_eq!(
            backend.calls(),
            ["list|pms_reservation|res-2|Some(\"checkin\")|Some(\"record\")|Some(4)"]
        );
    }

    #[tokio::test]
    async fn create_schema_precedes_key() {
        let actor = actor();
        let backend = FakeBackend::default();
        let facts = FakeFacts::seeded();
        let body = json!({
            "targetType": "pms_task", "targetId": "task-1",
            "componentKind": "action", "purposeKey": "evidence",
            "expectedTargetVersion": 2,
        })
        .to_string();
        let segments = segs(&["attachment-sets"]);
        let mut bad_key = request("POST", &segments, &[], body.as_bytes());
        bad_key.idempotency_key = Some("short");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &bad_key)
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMMAND_KEY_REQUIRED");
        let bad_body = b"{\"targetType\":\"project_task\"}";
        let mut both_bad = request("POST", &segments, &[], bad_body);
        both_bad.idempotency_key = Some("short");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &both_bad)
            .await
            .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let ok = request("POST", &segments, &[], body.as_bytes());
        let reply = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &ok)
            .await
            .unwrap();
        assert_eq!(reply.status, 201);
        assert_eq!(data_of(&reply), json!({"id": "set-new"}));
        assert_eq!(
            reply.headers,
            [
                ("content-type".to_owned(), "application/json".to_owned()),
                ("cache-control".to_owned(), "private, no-store".to_owned()),
            ]
        );
    }

    #[tokio::test]
    async fn reserve_guard_rewrite_and_schema() {
        let actor = actor();
        let backend = FakeBackend::default();
        let facts = FakeFacts::seeded();
        let body = json!({"filename": "a.png", "mediaType": "image/png", "bytes": 5}).to_string();
        // Foreign set: guard wins over a malformed body.
        let foreign = segs(&["attachment-sets", "set-x", "files"]);
        let req = request("POST", &foreign, &[], b"not json");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(error.message, "Hotel file set not found.");
        // Oversize declaration is a schema failure.
        let big = json!({"filename": "a.png", "mediaType": "image/png", "bytes": 10_485_761})
            .to_string();
        let owned = segs(&["attachment-sets", "set-1", "files"]);
        let req = request("POST", &owned, &[], big.as_bytes());
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        // Happy path rewrites uploadUrl against the front base.
        let req = request("POST", &owned, &[], body.as_bytes());
        let reply = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap();
        assert_eq!(reply.status, 201);
        assert_eq!(
            data_of(&reply)["uploadUrl"],
            "/api/v1/front/acme/beta/pms/uploads/up%201%2Fx.png/content"
        );
    }

    #[tokio::test]
    async fn bind_native_ordering() {
        let actor = actor();
        let backend = FakeBackend::default();
        let facts = FakeFacts::seeded();
        let owned = segs(&["attachment-sets", "set-1", "bind"]);
        let body = json!({"expectedTargetVersion": 3}).to_string();
        let req = request("POST", &owned, &[], body.as_bytes());
        let reply = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap();
        assert_eq!(data_of(&reply)["version"], 4);
        assert_eq!(
            backend.calls(),
            ["bind|set-1|3|holding|3|acme|key-12345678"]
        );
        // Unconfigured writer wins over a missing authority (TS order).
        let mut no_authority = actor.clone();
        no_authority.authority = Value::Null;
        let mut unwritten = ctx(&no_authority);
        unwritten.native_writer = false;
        let error = execute_pms_front_attachment(&backend, &facts, &unwritten, &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_ATTACHMENT_WRITER_UNAVAILABLE");
        // Configured writer + missing authority is the 409 page-context gate.
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&no_authority), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(error.message, "Your work role changed. Reload before binding files.");
        // Guard precedes body parsing.
        let foreign = segs(&["attachment-sets", "set-x", "bind"]);
        let req = request("POST", &foreign, &[], b"not json");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
    }

    #[tokio::test]
    async fn withdraw_skips_guards_and_trims() {
        let actor = actor();
        let backend = FakeBackend::default();
        let facts = FakeFacts::default();
        let segments = segs(&["attachment-links", "link-9", "withdraw"]);
        let body = json!({"reason": "  duplicate upload  "}).to_string();
        let req = request("POST", &segments, &[], body.as_bytes());
        let reply = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap();
        assert_eq!(data_of(&reply)["linkState"], "withdrawn");
        assert_eq!(
            backend.calls(),
            ["withdraw|link-9|duplicate upload|key-12345678"]
        );
        // Whitespace-only trimmed reason fails the native re-validation.
        let body = json!({"reason": "     "}).to_string();
        let req = request("POST", &segments, &[], body.as_bytes());
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_ATTACHMENT_COMMAND_REQUEST_INVALID");
        // Missing authority after configured writer: withdrawing wording.
        let mut no_authority = actor.clone();
        no_authority.authority = Value::Null;
        let body = json!({"reason": "wrong guest"}).to_string();
        let req = request("POST", &segments, &[], body.as_bytes());
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&no_authority), &req)
            .await
            .unwrap_err();
        assert_eq!(
            error.message,
            "Your work role changed. Reload before withdrawing files."
        );
    }

    #[tokio::test]
    async fn link_guards_status_and_content_headers() {
        let actor = actor();
        let backend = FakeBackend::default();
        let facts = FakeFacts::seeded();
        let missing = segs(&["attachment-links", "nope", "status"]);
        let req = request("GET", &missing, &[], b"");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(error.message, "Hotel file link not found.");
        let foreign = segs(&["attachment-links", "link-x", "status"]);
        let req = request("GET", &foreign, &[], b"");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.message, "Hotel file set not found.");
        let status = segs(&["attachment-links", "link-1", "status"]);
        let req = request("GET", &status, &[], b"");
        let reply = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap();
        assert_eq!(data_of(&reply)["linkState"], "bound");
        // Original: attachment disposition, no CSP.
        let content = segs(&["attachment-links", "link-1", "content"]);
        let req = request("GET", &content, &[], b"");
        let reply = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap();
        assert_eq!(reply.body, b"hello");
        assert!(reply
            .headers
            .contains(&("content-disposition".into(), "attachment; filename*=UTF-8''stay%20photo.png".into())));
        assert!(!reply
            .headers
            .iter()
            .any(|(name, _)| name == "content-security-policy"));
        // Preview: inline, preview- filename, CSP.
        let preview_q = query(&[("variant", "preview")]);
        let req = request("GET", &content, &preview_q, b"");
        let reply = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap();
        assert!(reply
            .headers
            .contains(&("content-disposition".into(), "inline; filename*=UTF-8''preview-stay%20photo.png".into())));
        assert!(reply
            .headers
            .contains(&("content-security-policy".into(), "sandbox; default-src 'none'".into())));
        // Bad variant keeps the GET 500 schema surface.
        let bad_q = query(&[("variant", "thumb")]);
        let req = request("GET", &content, &bad_q, b"");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INTERNAL_ERROR");
    }

    fn put_request<'a>(
        segments: &'a [String],
        body: &'a [u8],
        content_type: Option<&'a str>,
        content_length: Option<i64>,
    ) -> PmsFrontRequest<'a> {
        PmsFrontRequest {
            method: "PUT",
            segments,
            query: &[],
            body,
            origin: Some("https://acme.example.test"),
            idempotency_key: None,
            content_type,
            content_length,
        }
    }

    #[tokio::test]
    async fn put_upload_guards_and_bounds() {
        let actor = actor();
        let backend = FakeBackend::default();
        let facts = FakeFacts::seeded();
        let segments = segs(&["uploads", "up-1", "content"]);
        // Unknown upload.
        let unknown = segs(&["uploads", "nope", "content"]);
        let req = put_request(&unknown, b"hello", Some("image/png"), Some(5));
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "UPLOAD_NOT_FOUND");
        // Media-type mismatch (header parameters/case normalize first).
        let req = put_request(&segments, b"hello", Some("image/jpeg"), Some(5));
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "UPLOAD_TYPE");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        // Content-Length declaration mismatch wins over body length.
        let req = put_request(&segments, b"hello", Some("Image/PNG; charset=x"), Some(4));
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "UPLOAD_SIZE");
        assert_eq!(
            error.message,
            "Content-Length must exactly match the bounded file reservation."
        );
        // Absent Content-Length is the TS Number(null) mismatch.
        let req = put_request(&segments, b"hello", Some("image/png"), None);
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "UPLOAD_SIZE");
        // Overlong body with a truthful declaration.
        let req = put_request(&segments, b"hello!", Some("image/png"), Some(5));
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.message, "The uploaded bytes exceed the file reservation.");
        // Short body.
        let req = put_request(&segments, b"hell", Some("image/png"), Some(5));
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(
            error.message,
            "The uploaded bytes do not match Content-Length."
        );
        assert!(backend.calls().iter().all(|call| !call.starts_with("complete|")));
    }

    #[tokio::test]
    async fn byte_parity_reserve_put_complete_get() {
        let actor = actor();
        let backend = FakeBackend::default();
        let facts = FakeFacts::seeded();
        // Reserve (P2) against the guarded set.
        let reserve_body =
            json!({"filename": "a.png", "mediaType": "image/png", "bytes": 5}).to_string();
        let reserve_segs = segs(&["attachment-sets", "set-1", "files"]);
        let req = request("POST", &reserve_segs, &[], reserve_body.as_bytes());
        let reply = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap();
        assert_eq!(reply.status, 201);
        assert_eq!(data_of(&reply)["declaredBytes"], 5);
        // PUT the exact declared bytes (U1) through the rewritten shape.
        let put_segs = segs(&["uploads", "up-1", "content"]);
        let req = put_request(&put_segs, b"hello", Some("image/png"), Some(5));
        let reply = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap();
        assert_eq!(reply.status, 200);
        assert_eq!(data_of(&reply)["status"], "scan_pending");
        // GET content (G5) returns the completed bytes byte-for-byte.
        let content_segs = segs(&["attachment-links", "link-1", "content"]);
        let req = request("GET", &content_segs, &[], b"");
        let reply = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap();
        assert_eq!(reply.body, b"hello");
        assert_eq!(
            backend.calls(),
            [
                "reserve|a.png|5|key-12345678",
                "complete|up-1|5",
                "content|link-1|original",
            ]
        );
    }

    #[tokio::test]
    async fn fallthrough_and_link_decoration() {
        let actor = actor();
        let backend = FakeBackend::default();
        let facts = FakeFacts::seeded();
        let segments = segs(&["uploads", "up-1", "content"]);
        let req = request("GET", &segments, &[], b"");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(error.message, "Hotel file action not found.");
        let segments = segs(&["attachment-links", "link-1", "status"]);
        let req = request("POST", &segments, &[], b"{}");
        let error = execute_pms_front_attachment(&backend, &facts, &ctx(&actor), &req)
            .await
            .unwrap_err();
        assert_eq!(error.message, "Hotel file action not found.");
        // Injected destination-link decoration runs over JSON data.
        fn mark_href(value: &mut Value) {
            if let Some(map) = value.as_object_mut() {
                for item in map.values_mut() {
                    match item {
                        Value::String(text) if text.starts_with("/pms") => {
                            *text = format!("/holdings/__route_scope{text}");
                        }
                        nested => mark_href(nested),
                    }
                }
            } else if let Some(items) = value.as_array_mut() {
                for item in items {
                    mark_href(item);
                }
            }
        }
        let mut decorated = ctx(&actor);
        decorated.decorate_links = Some(mark_href);
        let segments = segs(&["attachment-links", "link-1", "status"]);
        let req = request("GET", &segments, &[], b"");
        let reply = execute_pms_front_attachment(&backend, &facts, &decorated, &req)
            .await
            .unwrap();
        assert_eq!(data_of(&reply)["linkState"], "bound");
    }
}
