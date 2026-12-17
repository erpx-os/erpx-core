//! Owner-local HTTP ingress for native Files attachment reads and commands.
//!
//! Transport facts only: exact registered Host/Holding targets, one bounded
//! list query, one bounded status path, one exact-origin remove command, strict
//! JSON, and BusinessError mapping. Normal Account session resolution, current
//! Company/branch/department scope, the owning-record authority and the
//! serializable owner unit remain composition responsibilities behind
//! [`AttachmentReadHttpBackend`].
use crate::application::attachment_bare_upload::{
    BARE_UPLOAD_MEDIA_TYPES, BARE_UPLOAD_OWNER_TYPES,
};
use crate::domain::attachment_command::valid_command_key;
use crate::domain::attachment_read::{
    AttachmentListFilter, MAX_IDENTIFIER_BYTES, MAX_PURPOSE_BYTES, MAX_TARGET_ID_BYTES,
    MAX_TARGET_TYPE_BYTES,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, routing::post, routing::put, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_projects_server::public::project_attachment_read_http::{
    ProjectAttachmentContentHttpResponse, project_attachment_file_response,
};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 0;
const COMMAND_BODY_LIMIT: usize = 8 * 1024;
const CREATE_SET_BODY_LIMIT: usize = 2 * 1024 * 1024;
const RESERVE_BODY_LIMIT: usize = 64 * 1024;
const COMPONENT_KINDS: [&str; 6] = [
    "record",
    "action",
    "line",
    "event",
    "message",
    "publication",
];
const CONTENT_BODY_LIMIT: usize = 10 * 1024 * 1024;

pub type AttachmentReadHttpFuture<'a, T, E = BusinessError> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub struct AttachmentReadHttpListRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub filter: &'a AttachmentListFilter,
    pub read_only: bool,
}
pub struct AttachmentReadHttpStatusRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub link_id: &'a str,
}
/// One bounded remove command. `reason` and `command_key` are normalized by
/// the owner service; the router only proves exact Host/Origin/JSON/key shape.
pub struct AttachmentCommandHttpWithdrawRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub link_id: &'a str,
    pub reason: &'a str,
    pub command_key: &'a str,
}

/// One bounded generic create-set command. The router proves exact
/// Host/Origin/JSON/schema/key shape; the composition backend owns the
/// current WorkContext, target write authorization, recorded-replay and
/// draft-reuse semantics of the retained `createAttachmentSet` writer.
pub struct AttachmentCreateSetHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub component_kind: &'a str,
    pub component_ref: Option<&'a str>,
    pub purpose_key: &'a str,
    pub expected_target_version: i64,
    pub command_key: &'a str,
}

/// One bounded link-reuse command. The router proves exact
/// Host/Origin/JSON/schema/key shape; the composition backend owns the
/// current WorkContext, target write and source read authorization and the
/// retained `linkExistingAttachment` writer semantics.
pub struct AttachmentLinkHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub set_id: &'a str,
    pub source_link_id: &'a str,
    pub caption: Option<&'a str>,
    pub command_key: &'a str,
}

/// One bounded generic upload completion (Stage 1: starter owners,
/// non-compatibility and compatibility stage-for-domain only). The router
/// proves exact Host/slug, Origin shape, header uniqueness and the 10 MiB
/// body bound; the composition backend owns the current WorkContext, the
/// universal-reservation load, target read/write authorization, the
/// conditional quarantine put, replay-by-checksum and the scan-now drain.
pub struct AttachmentUploadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub upload_id: &'a str,
    pub content_type: Option<&'a str>,
    pub content_length: Option<&'a str>,
    pub bytes: &'a [u8],
}

/// One bounded bare legacy upload create (`POST /uploads`). The router
/// proves exact Host/slug, Origin shape, JSON/schema and key shape; the
/// composition backend owns the current WorkContext, target write
/// authorization, the read-only intake gate, `expectedVersion`
/// resolution against the authorized target version, the legacy set
/// plan (`plan_bare_upload_create`, including the `staff_task` task-state
/// read) and the retained create-set + reserve-file writes under the
/// `{key}:set` / `{key}:file` command identities.
pub struct AttachmentBareUploadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub owner_type: &'a str,
    pub owner_id: &'a str,
    pub purpose: &'a str,
    pub filename: &'a str,
    pub media_type: &'a str,
    pub bytes: i64,
    pub expected_version: Option<i64>,
    pub command_key: &'a str,
}

/// One bounded reserve-file command (`POST /attachment-sets/{setId}/files`).
/// The router proves exact Host/Origin/JSON/schema/key shape; the
/// composition backend owns the current WorkContext, the set write
/// authorization and the retained `reserveAttachmentFile` writer.
pub struct AttachmentReserveFileHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub set_id: &'a str,
    pub filename: &'a str,
    pub media_type: &'a str,
    pub bytes: i64,
    pub caption: Option<&'a str>,
    pub supersedes_link_id: Option<&'a str>,
    pub command_key: &'a str,
}

/// One bounded generic bare bind (`POST /attachment-sets/{setId}/bind`).
/// The router proves exact Host/Origin/JSON/schema/key shape; the
/// composition backend owns the current WorkContext, the owner routing
/// decision and the retained `bindRecordAttachmentSet` writer.
pub struct AttachmentGenericBindHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub set_id: &'a str,
    pub expected_target_version: i64,
    pub command_key: &'a str,
}

/// One bounded set-scoped upload completion
/// (`PUT /attachment-sets/{setId}/uploads/{uploadId}/content`). The
/// router proves exact Host/slug, Origin shape, header uniqueness and
/// the 10 MiB body bound; the composition backend owns the current
/// WorkContext, the set-scoped reservation load and membership check,
/// and the serializable complete+scan execution.
pub struct AttachmentSetUploadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub set_id: &'a str,
    pub upload_id: &'a str,
    pub content_type: Option<&'a str>,
    pub content_length: Option<&'a str>,
    pub bytes: &'a [u8],
}

pub struct PmsRecordBindHttpError {
    pub error: BusinessError,
    pub message: Option<String>,
}

impl From<BusinessError> for PmsRecordBindHttpError {
    fn from(error: BusinessError) -> Self {
        Self {
            error,
            message: None,
        }
    }
}

pub struct PmsRecordBindHttpRequest<'a> {
    pub shared: bool,
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub set_id: &'a str,
    pub command_key: &'a str,
    pub expected_version: i64,
}

/// One bounded content read. The router owns Host/Origin, id and query shape,
/// the empty GET body and the wire headers; the composition backend owns the
/// current actor, record authority and the exact stored bytes.
pub struct AttachmentContentHttpByLinkRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub link_id: &'a str,
    pub variant: &'a str,
    pub page: Option<u32>,
}

pub struct AttachmentContentHttpByAttachmentRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub attachment_id: &'a str,
    pub variant: &'a str,
    pub page: Option<u32>,
}

/// Verified private bytes plus their exact disposition facts. The checksum is
/// computed over `body` by the owner and re-verified at the router boundary.
#[derive(Clone, Debug)]
pub struct AttachmentContentHttpReply {
    pub media_type: String,
    pub filename: String,
    pub inline: bool,
    pub body: Vec<u8>,
    pub checksum_sha256: String,
}

/// Map the owner use case's verified read onto the wire reply. The router still
/// rechecks checksum, media type and size before it writes any response header.
pub fn content_http_reply(
    read: crate::adapters::attachment_content_use_cases::AttachmentContentRead,
) -> AttachmentContentHttpReply {
    AttachmentContentHttpReply {
        media_type: read.media_type,
        filename: read.filename,
        inline: read.inline,
        body: read.body,
        checksum_sha256: read.checksum_sha256,
    }
}

/// Owner data plus the composition-validated current context. The router never
/// mints a session, actor, Company, permission, scope or record version.
#[derive(Clone, Debug)]
pub struct AttachmentReadHttpReply {
    pub data: Value,
    pub context: Value,
}
impl AttachmentReadHttpReply {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait AttachmentReadHttpBackend: Send + Sync {
    fn uses_field_withdrawal_alias(&self) -> bool {
        false
    }

    fn list<'a>(
        &'a self,
        request: AttachmentReadHttpListRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply>;
    fn status<'a>(
        &'a self,
        request: AttachmentReadHttpStatusRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply>;
    fn content_owner<'a>(
        &'a self,
        _: AttachmentReadHttpStatusRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async { Err(content_unavailable()) })
    }
    fn shared_project_content<'a>(
        &'a self,
        _: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<ProjectAttachmentContentHttpResponse>> {
        Box::pin(async { Err(content_unavailable()) })
    }
    /// Return `None` only when this link is outside the Supplier Bill owner.
    /// Use the original filename for both variants; the wire adds the preview prefix.
    fn shared_supplier_bill_content<'a>(
        &'a self,
        _: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async { Err(content_unavailable()) })
    }
    fn shared_messaging_content<'a>(
        &'a self,
        _: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async { Err(content_unavailable()) })
    }
    fn shared_talent_content<'a>(
        &'a self,
        _: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async { Err(content_unavailable()) })
    }
    fn shared_incident_content<'a>(
        &'a self,
        _: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async { Err(content_unavailable()) })
    }
    fn shared_ticket_content<'a>(
        &'a self,
        _: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async { Err(content_unavailable()) })
    }
    fn shared_brand_content<'a>(
        &'a self,
        _: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async { Err(content_unavailable()) })
    }
    /// Generic (non-Project, non-specialized) link content. Return `None`
    /// only when no native Generic authority is mounted behind this seam or
    /// the link is outside the Generic owner; the router maps `None` to
    /// 204, which the shared dispatcher treats as terminal for an
    /// owner-selected Generic link. The reply filename is the wire
    /// filename: the preview variant already carries the `preview-`
    /// prefix (as `content_http_reply` produces from the generic content
    /// use case) and the router adds no second prefix.
    fn shared_generic_content<'a>(
        &'a self,
        _: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async { Ok(None) })
    }
    fn withdraw<'a>(
        &'a self,
        request: AttachmentCommandHttpWithdrawRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply>;
    /// Generic bare-path create stays fail-closed until the composition
    /// backend mounts the write-authoritative creator behind this seam.
    fn create_set<'a>(
        &'a self,
        _: AttachmentCreateSetHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async { Err(content_unavailable()) })
    }
    /// Generic link reuse stays fail-closed until the composition backend
    /// mounts the bound-source reuser behind this seam.
    fn link_existing<'a>(
        &'a self,
        _: AttachmentLinkHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async { Err(content_unavailable()) })
    }
    /// Generic bare upload completion (Stage 1 starter owners only:
    /// non-compatibility and compatibility stage-for-domain, including the
    /// scan-now gate) stays fail-closed until the composition backend
    /// mounts the serializable complete+scan execution behind this seam.
    /// Deferred owners (leave, finance-version, publication brands,
    /// compatibility bind) are refused by the Stage-1 plan, never guessed.
    fn complete_generic_upload<'a>(
        &'a self,
        _: AttachmentUploadHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async { Err(content_unavailable()) })
    }
    /// Bare legacy upload create stays fail-closed until the composition
    /// backend mounts the create-set + reserve execution behind this seam.
    fn create_bare_upload<'a>(
        &'a self,
        _: AttachmentBareUploadHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async { Err(content_unavailable()) })
    }
    /// Reserve-file stays fail-closed until the composition backend
    /// mounts the write-authoritative reserver behind this seam.
    fn reserve_file<'a>(
        &'a self,
        _: AttachmentReserveFileHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async { Err(content_unavailable()) })
    }
    /// Generic bare bind stays fail-closed until the composition backend
    /// mounts the owner-routing bind decision behind this seam.
    fn bind_generic_set<'a>(
        &'a self,
        _: AttachmentGenericBindHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async { Err(content_unavailable()) })
    }
    /// Set-scoped upload completion stays fail-closed until the
    /// composition backend mounts the set-membership complete+scan
    /// execution behind this seam.
    fn complete_set_upload<'a>(
        &'a self,
        _: AttachmentSetUploadHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async { Err(content_unavailable()) })
    }
    fn bind_pms_record<'a>(
        &'a self,
        _: PmsRecordBindHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply, PmsRecordBindHttpError> {
        Box::pin(async { Err(content_unavailable().into()) })
    }
    /// Content delivery stays fail-closed until the owning composition backend
    /// mounts a byte store. The router still executes transport, validation and
    /// response shaping for every configured Holding.
    fn content_by_link<'a>(
        &'a self,
        _: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentContentHttpReply> {
        Box::pin(async { Err(content_unavailable()) })
    }
    fn content_by_attachment<'a>(
        &'a self,
        _: AttachmentContentHttpByAttachmentRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentContentHttpReply> {
        Box::pin(async { Err(content_unavailable()) })
    }
}

#[derive(Clone)]
pub struct AttachmentReadHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn AttachmentReadHttpBackend>,
}

struct AttachmentReadHttpState {
    targets: BTreeMap<(String, String), AttachmentReadHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid("ATTACHMENT_REQUEST_INVALID", "Review the file request.")
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ATTACHMENT_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn content_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_CONTENT_UNAVAILABLE",
        "The native file reader is unavailable.",
    )
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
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
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}
fn valid_link_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_IDENTIFIER_BYTES
        && !value
            .bytes()
            .any(|byte| byte.is_ascii_control() || matches!(byte, b'/' | b'\\' | b'?' | b'#'))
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
fn validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid file set.")
}
// Retained links route fallback message (`Invalid source link.`), distinct
// from the create-set route's `Invalid file set.`.
fn link_validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid source link.")
}
// Retained bare-uploads route fallback message (`Invalid upload.`).
fn upload_validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid upload.")
}
// Retained reserve-file route fallback message (`Invalid file reservation.`).
fn reserve_validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid file reservation.")
}
// Retained generic-bind route fallback message (`Invalid record document bind.`).
fn bind_validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid record document bind.")
}
fn json_body_limit() -> BusinessError {
    BusinessError::invalid("JSON_BODY_LIMIT", "The request body is too large.")
}
fn declared_body_too_large(headers: &HeaderMap, limit: usize) -> Result<bool, BusinessError> {
    Ok(
        unique_header(headers, header::CONTENT_LENGTH)?.is_some_and(|value| {
            value
                .trim()
                .parse::<usize>()
                .is_ok_and(|declared| declared > limit)
        }),
    )
}

fn created(body: Value) -> Response {
    let mut response = (StatusCode::CREATED, Json(body)).into_response();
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

fn accepted(body: Value) -> Response {
    let mut response = (StatusCode::ACCEPTED, Json(body)).into_response();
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
    state: &'a AttachmentReadHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a AttachmentReadHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
pub(crate) fn ensure_empty_body(request: Request) -> AttachmentReadHttpFuture<'static, ()> {
    Box::pin(async move {
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        if bytes.is_empty() {
            Ok(())
        } else {
            Err(malformed())
        }
    })
}
fn percent_decode(raw: &str) -> Result<String, BusinessError> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes
                    .get(index + 1)
                    .and_then(|value| (*value as char).to_digit(16))
                    .ok_or_else(malformed)?;
                let low = bytes
                    .get(index + 2)
                    .and_then(|value| (*value as char).to_digit(16))
                    .ok_or_else(malformed)?;
                out.push((high * 16 + low) as u8);
                index += 3;
            }
            value => {
                out.push(value);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}
fn query_values(query: Option<&str>) -> Result<BTreeMap<String, String>, BusinessError> {
    let mut values = BTreeMap::new();
    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
    {
        let (key, value) = pair.split_once('=').ok_or_else(malformed)?;
        let key = percent_decode(key)?;
        let value = percent_decode(value)?;
        let allowed = matches!(
            key.as_str(),
            "targetType"
                | "targetId"
                | "purposeKey"
                | "componentKind"
                | "expectedTargetVersion"
                | "readOnly"
        );
        if !allowed || values.insert(key, value).is_some() {
            return Err(malformed());
        }
    }
    Ok(values)
}
fn list_filter(
    values: &BTreeMap<String, String>,
) -> Result<(AttachmentListFilter, bool), BusinessError> {
    let target_type = values
        .get("targetType")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::invalid(
                "ATTACHMENT_TARGET_REQUIRED",
                "Choose a record before listing files.",
            )
        })?;
    let target_id = values
        .get("targetId")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::invalid(
                "ATTACHMENT_TARGET_REQUIRED",
                "Choose a record before listing files.",
            )
        })?;
    let expected = values
        .get("expectedTargetVersion")
        .map(|value| {
            value
                .parse::<i64>()
                .ok()
                .filter(|value| *value > 0)
                .ok_or_else(malformed)
        })
        .transpose()?;
    let read_only = match values.get("readOnly").map(String::as_str) {
        None | Some("false") => false,
        Some("true") => true,
        Some(_) => return Err(malformed()),
    };
    if target_type.len() > MAX_TARGET_TYPE_BYTES
        || target_id.len() > MAX_TARGET_ID_BYTES
        || values
            .get("purposeKey")
            .is_some_and(|value| value.len() > MAX_PURPOSE_BYTES)
    {
        return Err(malformed());
    }
    Ok((
        AttachmentListFilter::new(
            target_type.clone(),
            target_id.clone(),
            values.get("purposeKey").cloned(),
            values.get("componentKind").cloned(),
            expected,
        )?,
        read_only,
    ))
}

/// The two content paths accept only `variant`, `page` and the front-office
/// placement hint. `page` always selects the sanitized preview, matching the
/// retained Next route, and any unknown or repeated key fails closed.
fn content_query(query: Option<&str>) -> Result<(&'static str, Option<u32>), BusinessError> {
    let mut variant = None;
    let mut page = None;
    let mut front = false;
    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|p| !p.is_empty())
    {
        let (key, raw) = pair.split_once('=').ok_or_else(malformed)?;
        let value = percent_decode(raw)?;
        match key {
            "variant" => {
                if variant.is_some() {
                    return Err(malformed());
                }
                variant = Some(match value.as_str() {
                    "original" => "original",
                    "preview" => "preview",
                    _ => {
                        return Err(BusinessError::invalid(
                            "ATTACHMENT_VARIANT",
                            "Choose original or preview.",
                        ));
                    }
                });
            }
            "page" => {
                if page.is_some() {
                    return Err(malformed());
                }
                let number = value.parse::<u32>().map_err(|_| malformed())?;
                if number == 0 {
                    return Err(malformed());
                }
                page = Some(number);
            }
            "frontLocation" => {
                if front
                    || value.is_empty()
                    || value.chars().count() > 200
                    || value.bytes().any(|byte| byte.is_ascii_control())
                {
                    return Err(malformed());
                }
                front = true;
            }
            _ => return Err(malformed()),
        }
    }
    let variant = match variant {
        Some("preview") => "preview",
        _ if page.is_some() => "preview",
        _ => "original",
    };
    Ok((variant, page))
}

// The holding-wide attachment ID route treats the mere presence of page
// as a preview request. Its other query parameters do not select file bytes.
fn ordinary_content_variant(query: Option<&str>) -> &'static str {
    let mut variant = None;
    for pair in query.unwrap_or_default().split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        match percent_decode(key).as_deref() {
            Ok("page") => return "preview",
            Ok("variant") if variant.is_none() => {
                variant = Some(percent_decode(value).is_ok_and(|value| value == "preview"));
            }
            _ => {}
        }
    }
    if variant == Some(true) {
        "preview"
    } else {
        "original"
    }
}

fn encode_filename(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn content_response(
    reply: AttachmentContentHttpReply,
    variant: &str,
) -> Result<Response, BusinessError> {
    const PREVIEW_TYPES: &[&str] = &["image/jpeg", "image/webp"];
    const ORIGINAL_TYPES: &[&str] = &[
        "image/jpeg",
        "image/png",
        "image/webp",
        "image/heic",
        "image/heif",
        "application/pdf",
    ];
    let allowed = if variant == "preview" {
        PREVIEW_TYPES
    } else {
        ORIGINAL_TYPES
    };
    if !allowed.contains(&reply.media_type.as_str()) {
        return Err(content_unavailable());
    }
    verified_content_response(reply)
}

fn verified_content_response(reply: AttachmentContentHttpReply) -> Result<Response, BusinessError> {
    if reply.body.is_empty()
        || reply.body.len() > CONTENT_BODY_LIMIT
        || reply.checksum_sha256.len() != 64
        || !reply
            .checksum_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || hex::encode(Sha256::digest(&reply.body)) != reply.checksum_sha256
        || reply.media_type.is_empty()
        || reply.filename.is_empty()
    {
        return Err(content_unavailable());
    }
    let Ok(media) = HeaderValue::from_str(&reply.media_type) else {
        return Err(content_unavailable());
    };
    let disposition = format!(
        "{}; filename*=UTF-8''{}",
        if reply.inline { "inline" } else { "attachment" },
        encode_filename(&reply.filename)
    );
    let Ok(disposition) = HeaderValue::from_str(&disposition) else {
        return Err(content_unavailable());
    };
    let Ok(checksum) = HeaderValue::from_str(&reply.checksum_sha256) else {
        return Err(content_unavailable());
    };
    let mut response = Response::new(
        erpx_platform_runtime_server::public::http_support::body::Body::from(reply.body),
    );
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, media);
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    headers.insert(HeaderName::from_static("x-erpx-checksum-sha256"), checksum);
    // Byte ranges are deliberately closed on both the retained Next route and
    // the native Field/Project content routes. One bounded 200 body is served.
    headers.insert(
        HeaderName::from_static("accept-ranges"),
        HeaderValue::from_static("none"),
    );
    if reply.inline {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox; default-src 'none'"),
        );
    }
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    Ok(response)
}

/// Customer ticket-portal preview wire: the sanitized-preview bytes with the
/// exact retired Next route headers (bare `inline` disposition, no filename,
/// no checksum/referrer proof headers). Byte/checksum verification is the
/// shared `verified_content_response` core; only frame headers differ.
pub(crate) fn customer_preview_response(
    reply: AttachmentContentHttpReply,
) -> Result<Response, BusinessError> {
    if !reply.inline {
        return Err(content_unavailable());
    }
    let mut response = verified_content_response(reply)?;
    let headers = response.headers_mut();
    headers.remove("x-erpx-checksum-sha256");
    headers.remove(header::REFERRER_POLICY);
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline"),
    );
    Ok(response)
}

fn verified_link_content_response(
    mut reply: AttachmentContentHttpReply,
    variant: &str,
) -> Result<Response, BusinessError> {
    if reply.inline != (variant == "preview") || reply.filename.is_empty() {
        return Err(content_unavailable());
    }
    if reply.inline {
        reply.filename.insert_str(0, "preview-");
    }
    let mut response = verified_content_response(reply)?;
    // Preserve the browser link response while keeping the integrity proof private.
    let headers = response.headers_mut();
    headers.remove("x-erpx-checksum-sha256");
    headers.remove(header::REFERRER_POLICY);
    Ok(response)
}

/// Generic shared-link wire shaping. Mirrors the retained generic route
/// headers exactly (`Content-Type`, disposition, `private, no-store`,
/// `nosniff`, `Accept-Ranges: none`, inline-only CSP) with no media
/// allowlist and no extra prefix: the generic use case already names the
/// preview wire filename.
fn verified_generic_content_response(
    reply: AttachmentContentHttpReply,
    variant: &str,
) -> Result<Response, BusinessError> {
    if reply.inline != (variant == "preview") || reply.filename.is_empty() {
        return Err(content_unavailable());
    }
    let mut response = verified_content_response(reply)?;
    let headers = response.headers_mut();
    headers.remove("x-erpx-checksum-sha256");
    headers.remove(header::REFERRER_POLICY);
    Ok(response)
}

fn ordinary_content_response(
    mut reply: AttachmentContentHttpReply,
    variant: &str,
) -> Result<Response, BusinessError> {
    reply.inline = variant == "preview";
    // The canonical content use case uses a preview- prefix on the private
    // link wire. The legacy ordinary ID wire keeps the original filename.
    if reply.inline
        && let Some(original) = reply.filename.strip_prefix("preview-")
    {
        reply.filename = original.to_owned();
    }
    // Retained generic route parity: the ordinary (public) wire serves any
    // non-empty stored media type that passed the content selection gates
    // (csv/xlsx/docx originals included). The private strict path keeps the
    // `content_response` allowlist. Byte/checksum verification still applies.
    let mut response = verified_content_response(reply)?;
    let headers = response.headers_mut();
    headers.remove(HeaderName::from_static("x-erpx-checksum-sha256"));
    headers.remove(header::REFERRER_POLICY);
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    Ok(response)
}

pub fn attachment_read_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: true,
            withdraw: true,
            public_withdrawal: false,
            pms_record_bind: false,
            create_set: false,
            link_existing: false,
            upload: false,
            content: false,
            bare_upload: false,
            reserve_file: false,
            generic_bind: false,
            set_upload: false,
            include_list: false,
        },
    )
}

pub fn attachment_read_router_without_withdraw(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: true,
            withdraw: false,
            public_withdrawal: false,
            pms_record_bind: false,
            create_set: false,
            link_existing: false,
            upload: false,
            content: false,
            bare_upload: false,
            reserve_file: false,
            generic_bind: false,
            set_upload: false,
            include_list: false,
        },
    )
}

/// Bare-path content GETs only (`attachment-links/{id}/content` and
/// `attachments/{id}/content`). Kept separate from the reads router so
/// composition can mount content beside the Field/Finance namespaced
/// routers without re-registering the generic list and status routes
/// those owners already claim.
pub fn attachment_content_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: false,
            withdraw: false,
            public_withdrawal: false,
            pms_record_bind: false,
            create_set: false,
            link_existing: false,
            upload: false,
            content: true,
            bare_upload: false,
            reserve_file: false,
            generic_bind: false,
            set_upload: false,
            include_list: false,
        },
    )
}

/// Bare-path list + content GETs (`attachment-sets` list and the two
/// content GETs), without link status. For composition mounts where the
/// field-service reservation read router already owns bare link status:
/// mounting the full reads router there would duplicate that route.
pub fn attachment_list_content_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: false,
            withdraw: false,
            public_withdrawal: false,
            pms_record_bind: false,
            create_set: false,
            link_existing: false,
            upload: false,
            content: true,
            bare_upload: false,
            reserve_file: false,
            generic_bind: false,
            set_upload: false,
            include_list: true,
        },
    )
}

pub fn attachment_withdraw_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: false,
            withdraw: true,
            public_withdrawal: true,
            pms_record_bind: false,
            create_set: false,
            link_existing: false,
            upload: false,
            content: false,
            bare_upload: false,
            reserve_file: false,
            generic_bind: false,
            set_upload: false,
            include_list: false,
        },
    )
}

/// Bare-path generic `POST /attachment-sets` create. Kept on its own router
/// so composition can mount it beside the existing GET list router without
/// changing either one's registered verbs.
pub fn attachment_create_set_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: false,
            withdraw: false,
            public_withdrawal: false,
            pms_record_bind: false,
            create_set: true,
            link_existing: false,
            upload: false,
            content: false,
            bare_upload: false,
            reserve_file: false,
            generic_bind: false,
            set_upload: false,
            include_list: false,
        },
    )
}

/// Generic `POST /attachment-sets/{setId}/links` reuse. Kept on its own
/// router so composition can mount it beside the create router.
pub fn attachment_link_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: false,
            withdraw: false,
            public_withdrawal: false,
            pms_record_bind: false,
            create_set: false,
            link_existing: true,
            upload: false,
            content: false,
            bare_upload: false,
            reserve_file: false,
            generic_bind: false,
            set_upload: false,
            include_list: false,
        },
    )
}

/// Generic bare `PUT /uploads/{uploadId}/content` completion (Stage 1
/// starter owners). Kept on its own router so composition can mount it
/// beside the create/link routers without changing either one's
/// registered verbs. Not mounted by composition in this stage: the
/// retained TS handler stays authoritative until the execution backend
/// and the gateway flip land.
pub fn attachment_upload_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: false,
            withdraw: false,
            public_withdrawal: false,
            pms_record_bind: false,
            create_set: false,
            link_existing: false,
            upload: true,
            content: false,
            bare_upload: false,
            reserve_file: false,
            generic_bind: false,
            set_upload: false,
            include_list: false,
        },
    )
}

/// Bare legacy `POST /uploads` create (set + first file reservation).
/// Kept on its own router so composition can mount it beside the
/// create/link/upload routers without changing either one's registered
/// verbs. Not mounted by composition in this stage: the retained TS
/// handler stays authoritative until the execution backend lands.
pub fn attachment_bare_upload_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: false,
            withdraw: false,
            public_withdrawal: false,
            pms_record_bind: false,
            create_set: false,
            link_existing: false,
            upload: false,
            content: false,
            bare_upload: true,
            reserve_file: false,
            generic_bind: false,
            set_upload: false,
            include_list: false,
        },
    )
}

/// Generic `POST /attachment-sets/{setId}/files` reservation. Kept on
/// its own router so composition can mount it beside the create/link
/// routers. Not mounted by composition in this stage.
pub fn attachment_reserve_file_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: false,
            withdraw: false,
            public_withdrawal: false,
            pms_record_bind: false,
            create_set: false,
            link_existing: false,
            upload: false,
            content: false,
            bare_upload: false,
            reserve_file: true,
            generic_bind: false,
            set_upload: false,
            include_list: false,
        },
    )
}

/// Generic bare `POST /attachment-sets/{setId}/bind`. Kept on its own
/// router so composition can mount it beside the create/link routers
/// without colliding with the private shared-bind ingress. Not mounted
/// by composition in this stage.
pub fn attachment_generic_bind_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: false,
            withdraw: false,
            public_withdrawal: false,
            pms_record_bind: false,
            create_set: false,
            link_existing: false,
            upload: false,
            content: false,
            bare_upload: false,
            reserve_file: false,
            generic_bind: true,
            set_upload: false,
            include_list: false,
        },
    )
}

/// Set-scoped `PUT /attachment-sets/{setId}/uploads/{uploadId}/content`
/// completion. Kept on its own router so composition can mount it beside
/// the bare upload router. Not mounted by composition in this stage.
pub fn attachment_set_upload_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: false,
            withdraw: false,
            public_withdrawal: false,
            pms_record_bind: false,
            create_set: false,
            link_existing: false,
            upload: false,
            content: false,
            bare_upload: false,
            reserve_file: false,
            generic_bind: false,
            set_upload: true,
            include_list: false,
        },
    )
}

pub fn pms_record_bind_router(
    targets: Vec<AttachmentReadHttpTarget>,
) -> Result<Router, BusinessError> {
    routes(
        targets,
        RouteFlags {
            reads: false,
            withdraw: false,
            public_withdrawal: false,
            pms_record_bind: true,
            create_set: false,
            link_existing: false,
            upload: false,
            content: false,
            bare_upload: false,
            reserve_file: false,
            generic_bind: false,
            set_upload: false,
            include_list: false,
        },
    )
}

struct RouteFlags {
    reads: bool,
    withdraw: bool,
    public_withdrawal: bool,
    pms_record_bind: bool,
    create_set: bool,
    link_existing: bool,
    upload: bool,
    content: bool,
    bare_upload: bool,
    reserve_file: bool,
    generic_bind: bool,
    set_upload: bool,
    include_list: bool,
}

fn routes(
    targets: Vec<AttachmentReadHttpTarget>,
    flags: RouteFlags,
) -> Result<Router, BusinessError> {
    let RouteFlags {
        reads,
        withdraw,
        public_withdrawal,
        pms_record_bind,
        create_set,
        link_existing,
        upload,
        content,
        bare_upload,
        reserve_file,
        generic_bind,
        set_upload,
        include_list,
    } = flags;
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
    let mut router = Router::new();
    if withdraw {
        let path = "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/withdraw";
        router = if public_withdrawal {
            router.route(path, post(withdraw_public_link))
        } else {
            router.route(path, post(withdraw_link))
        };
    }
    if pms_record_bind {
        router = router.route(
            "/api/v1/holdings/{holding_slug}/pms/front/attachment-sets/{set_id}/bind",
            post(bind_pms_record),
        ).route(
            "/api/v1/holdings/{holding_slug}/attachment-sets/{set_id}/shared-bind",
            post(bind_shared_record),
        ).route(
            "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/content-owner",
            get(content_owner),
        ).route(
            "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/shared-project-content",
            get(shared_project_content),
        ).route(
            "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/shared-supplier-bill-content",
            get(shared_supplier_bill_content),
        ).route(
            "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/shared-messaging-content",
            get(shared_messaging_content),
        ).route(
            "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/shared-talent-content",
            get(shared_talent_content),
        ).route(
            "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/shared-incident-content",
            get(shared_incident_content),
        ).route(
            "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/shared-ticket-content",
            get(shared_ticket_content),
        ).route(
            "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/shared-brand-content",
            get(shared_brand_content),
        ).route(
            "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/shared-generic-content",
            get(shared_generic_content),
        );
    }
    if create_set {
        router = router.route(
            "/api/v1/holdings/{holding_slug}/attachment-sets",
            post(create_attachment_set),
        );
    }
    if link_existing {
        router = router.route(
            "/api/v1/holdings/{holding_slug}/attachment-sets/{set_id}/links",
            post(link_existing_attachment),
        );
    }
    if upload {
        router = router.route(
            "/api/v1/holdings/{holding_slug}/uploads/{upload_id}/content",
            put(upload_content),
        );
    }
    if bare_upload {
        router = router.route(
            "/api/v1/holdings/{holding_slug}/uploads",
            post(create_bare_upload),
        );
    }
    if reserve_file {
        router = router.route(
            "/api/v1/holdings/{holding_slug}/attachment-sets/{set_id}/files",
            post(reserve_attachment_file),
        );
    }
    if generic_bind {
        router = router.route(
            "/api/v1/holdings/{holding_slug}/attachment-sets/{set_id}/bind",
            post(bind_generic_attachment_set),
        );
    }
    if set_upload {
        router = router.route(
            "/api/v1/holdings/{holding_slug}/attachment-sets/{set_id}/uploads/{upload_id}/content",
            put(set_upload_content),
        );
    }
    if reads || include_list {
        router = router.route("/api/v1/holdings/{holding_slug}/attachment-sets", get(list));
    }
    if reads {
        router = router.route(
            "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/status",
            get(status_of_link),
        );
    }
    if reads || content {
        router = router
            .route(
                "/api/v1/holdings/{holding_slug}/attachment-links/{link_id}/content",
                get(content_by_link),
            )
            .route(
                "/api/v1/holdings/{holding_slug}/attachments/{attachment_id}/content",
                get(content_by_attachment),
            );
    }
    Ok(router.with_state(Arc::new(AttachmentReadHttpState {
        targets: configured,
    })))
}

async fn list(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        let values = query_values(request.uri().query())?;
        let (filter, read_only) = list_filter(&values)?;
        ensure_empty_body(request).await?;
        target
            .backend
            .list(AttachmentReadHttpListRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                filter: &filter,
                read_only,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn status_of_link(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(malformed());
        }
        if !valid_link_id(&link_id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_LINK_NOT_FOUND",
                "File link not found.",
            ));
        }
        ensure_empty_body(request).await?;
        target
            .backend
            .status(AttachmentReadHttpStatusRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                link_id: &link_id,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn content_owner(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if headers
            .get("x-erpx-api-transport")
            .is_some_and(|value| value == "public")
        {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        }
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(malformed());
        }
        if link_id.is_empty() || link_id.contains('\0') {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_NOT_FOUND",
                "File evidence not found.",
            ));
        }
        ensure_empty_body(request).await?;
        target
            .backend
            .content_owner(AttachmentReadHttpStatusRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                link_id: &link_id,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

/// Mirror of the retained route's zod `createSchema`: lengths are Unicode-scalar
/// counts.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateSetBody {
    target_type: String,
    target_id: String,
    component_kind: String,
    #[serde(default)]
    component_ref: Option<String>,
    purpose_key: String,
    expected_target_version: i64,
}

fn scalars(value: &str) -> usize {
    value.chars().count()
}

fn validate_create_set(body: &CreateSetBody) -> Result<(), BusinessError> {
    let valid = (1..=80).contains(&scalars(&body.target_type))
        && (1..=180).contains(&scalars(&body.target_id))
        && COMPONENT_KINDS.contains(&body.component_kind.as_str())
        && body
            .component_ref
            .as_deref()
            .is_none_or(|value| scalars(value) <= 180)
        && (1..=80).contains(&scalars(&body.purpose_key))
        && (1..=9_007_199_254_740_991).contains(&body.expected_target_version);
    if valid {
        Ok(())
    } else {
        Err(validation_failed())
    }
}

async fn create_attachment_set(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(malformed());
        }
        // Retained route: a present Origin must equal the public origin; an
        // absent Origin is not rejected at the router (backend still owns
        // the current WorkContext resolution).
        let origin = unique_header(&headers, header::ORIGIN)?;
        if origin.is_some_and(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        json_content_type(&headers)?;
        // Retained route: `boundedJsonBody` rejects over-limit bodies with
        // 413 JSON_BODY_LIMIT before parsing.
        if declared_body_too_large(&headers, CREATE_SET_BODY_LIMIT)? {
            return Err(json_body_limit());
        }
        let bytes = to_bytes(request.into_body(), CREATE_SET_BODY_LIMIT)
            .await
            .map_err(|_| validation_failed())?;
        let body: CreateSetBody =
            serde_json::from_slice(&bytes).map_err(|_| validation_failed())?;
        validate_create_set(&body)?;
        let key = command_key(&headers)?;
        target
            .backend
            .create_set(AttachmentCreateSetHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                target_type: &body.target_type,
                target_id: &body.target_id,
                component_kind: &body.component_kind,
                component_ref: body.component_ref.as_deref(),
                purpose_key: &body.purpose_key,
                expected_target_version: body.expected_target_version,
                command_key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => created(reply.value()),
        Err(error) if error.code == "JSON_BODY_LIMIT" => {
            let mut response = error_response(error);
            *response.status_mut() = StatusCode::PAYLOAD_TOO_LARGE;
            response
        }
        Err(error) => error_response(error),
    }
}

/// Mirror of the retained bare route's zod schema: exact 13-owner and
/// 7-media enums, Unicode-scalar length bounds, declared bytes 1..=10 MiB, and
/// an optional positive `expectedVersion`. No unknown fields.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BareUploadBody {
    owner_type: String,
    #[serde(default)]
    expected_version: Option<i64>,
    owner_id: String,
    purpose: String,
    filename: String,
    media_type: String,
    bytes: i64,
}

fn validate_bare_upload(body: &BareUploadBody) -> Result<(), BusinessError> {
    let valid = BARE_UPLOAD_OWNER_TYPES.contains(&body.owner_type.as_str())
        && body
            .expected_version
            .is_none_or(|value| (1..=9_007_199_254_740_991).contains(&value))
        && (1..=128).contains(&scalars(&body.owner_id))
        && (1..=64).contains(&scalars(&body.purpose))
        && (1..=255).contains(&scalars(&body.filename))
        && BARE_UPLOAD_MEDIA_TYPES.contains(&body.media_type.as_str())
        && (1..=10 * 1024 * 1024).contains(&body.bytes);
    if valid {
        Ok(())
    } else {
        Err(upload_validation_failed())
    }
}

async fn create_bare_upload(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(malformed());
        }
        // Retained route: a present Origin must equal the public origin;
        // an absent Origin is not rejected at the router (the backend
        // still owns current WorkContext resolution).
        let origin = unique_header(&headers, header::ORIGIN)?;
        if origin.is_some_and(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        json_content_type(&headers)?;
        // The retained route parses unbounded JSON before its schema;
        // the router bounds transport at the command limit and maps any
        // excess to the route's validation refusal, exactly as the
        // link-reuse route does.
        let bytes = to_bytes(request.into_body(), COMMAND_BODY_LIMIT)
            .await
            .map_err(|_| upload_validation_failed())?;
        let body: BareUploadBody =
            serde_json::from_slice(&bytes).map_err(|_| upload_validation_failed())?;
        validate_bare_upload(&body)?;
        // Retained order (read-only branch): the schema is proven before
        // the command key, so a schema failure wins over a key failure.
        let key = command_key(&headers)?;
        target
            .backend
            .create_bare_upload(AttachmentBareUploadHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                owner_type: &body.owner_type,
                owner_id: &body.owner_id,
                purpose: &body.purpose,
                filename: &body.filename,
                media_type: &body.media_type,
                bytes: body.bytes,
                expected_version: body.expected_version,
                command_key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => created(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn upload_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, upload_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(malformed());
        }
        // Retained bare route: a present Origin must equal the public
        // origin; an absent Origin is not rejected at the router (the
        // backend still owns current WorkContext resolution).
        let origin = unique_header(&headers, header::ORIGIN)?;
        if origin.is_some_and(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        if !valid_link_id(&upload_id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "UPLOAD_NOT_FOUND",
                "Upload intent was not migrated to an authorized attachment set.",
            ));
        }
        let content_type = unique_header(&headers, header::CONTENT_TYPE)?.map(str::to_owned);
        let content_length = unique_header(&headers, header::CONTENT_LENGTH)?.map(str::to_owned);
        // Retained bound is the reservation's declared bytes; the router
        // enforces only the outer 10 MiB transport bound and the backend
        // preflight enforces the exact declared match.
        let bytes = to_bytes(request.into_body(), CONTENT_BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid(
                    "UPLOAD_SIZE",
                    "Content-Length must exactly match the bounded file reservation.",
                )
            })?;
        target
            .backend
            .complete_generic_upload(AttachmentUploadHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                upload_id: &upload_id,
                content_type: content_type.as_deref(),
                content_length: content_length.as_deref(),
                bytes: &bytes,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => accepted(reply.value()),
        Err(error) => upload_error_response(error),
    }
}

/// The upload routes' scan gate is 423 Locked and the MinIO-full refusal
/// is 507; both codes ride the Conflict/Unavailable kinds in-process and
/// are mapped back to their wire statuses here.
fn upload_error_response(error: BusinessError) -> Response {
    if error.code == "ATTACHMENT_NOT_AVAILABLE" {
        return (
            StatusCode::LOCKED,
            Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response();
    }
    if error.code == "UPLOAD_STORAGE_FULL" {
        return (
            StatusCode::INSUFFICIENT_STORAGE,
            Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response();
    }
    error_response(error)
}

async fn set_upload_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, set_id, upload_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(malformed());
        }
        // Retained set-scoped route: a present Origin must equal the
        // public origin; an absent Origin is not rejected at the router
        // (the backend still owns current WorkContext resolution).
        let origin = unique_header(&headers, header::ORIGIN)?;
        if origin.is_some_and(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        if !valid_link_id(&upload_id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_UPLOAD_NOT_FOUND",
                "Upload intent not found.",
            ));
        }
        let content_type = unique_header(&headers, header::CONTENT_TYPE)?.map(str::to_owned);
        let content_length = unique_header(&headers, header::CONTENT_LENGTH)?.map(str::to_owned);
        // No router set-id shape gate: the backend owns the set-scoped
        // reservation load and answers 404 when the upload is not a
        // member of this set, exactly as the bare completion leaves its
        // reservation load to the backend.
        let bytes = to_bytes(request.into_body(), CONTENT_BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid(
                    "UPLOAD_SIZE",
                    "Content-Length must exactly match the bounded file reservation.",
                )
            })?;
        target
            .backend
            .complete_set_upload(AttachmentSetUploadHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                set_id: &set_id,
                upload_id: &upload_id,
                content_type: content_type.as_deref(),
                content_length: content_length.as_deref(),
                bytes: &bytes,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => accepted(reply.value()),
        Err(error) => upload_error_response(error),
    }
}

/// Mirror of the retained route's zod schema: `sourceLinkId` 1..=180 Unicode
/// scalars, `caption` at most 1000, no unknown fields.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LinkBody {
    source_link_id: String,
    #[serde(default)]
    caption: Option<String>,
}

fn validate_link(body: &LinkBody) -> Result<(), BusinessError> {
    let valid = (1..=180).contains(&scalars(&body.source_link_id))
        && body
            .caption
            .as_deref()
            .is_none_or(|value| scalars(value) <= 1000);
    if valid {
        Ok(())
    } else {
        Err(link_validation_failed())
    }
}

async fn link_existing_attachment(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, set_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(malformed());
        }
        // Retained route: a present Origin must equal the public origin; an
        // absent Origin is not rejected at the router.
        let origin = unique_header(&headers, header::ORIGIN)?;
        if origin.is_some_and(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        // Retained route order: Idempotency-Key is proven before the body
        // schema, so a key failure wins over a body failure.
        let key = command_key(&headers)?;
        json_content_type(&headers)?;
        let bytes = to_bytes(request.into_body(), COMMAND_BODY_LIMIT)
            .await
            .map_err(|_| link_validation_failed())?;
        let body: LinkBody =
            serde_json::from_slice(&bytes).map_err(|_| link_validation_failed())?;
        validate_link(&body)?;
        // No router set-id shape gate: the retained route passes `setId` to
        // the service, which answers 404 ATTACHMENT_SET_NOT_FOUND when the
        // set does not exist. The backend seam owns that lookup.
        target
            .backend
            .link_existing(AttachmentLinkHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                set_id: &set_id,
                source_link_id: &body.source_link_id,
                caption: body.caption.as_deref(),
                command_key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => created(reply.value()),
        Err(error) => error_response(error),
    }
}

/// Mirror of the retained reserve route's zod schema: `filename`
/// 1..=255, `mediaType` 1..=100, `bytes` a positive int at most 10 MiB,
/// optional `caption` at most 1000 and `supersedesLinkId` 1..=180, all
/// Unicode-scalar counts. No unknown fields.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReserveFileBody {
    filename: String,
    media_type: String,
    bytes: i64,
    #[serde(default)]
    caption: Option<String>,
    #[serde(default)]
    supersedes_link_id: Option<String>,
}

fn validate_reserve_file(body: &ReserveFileBody) -> Result<(), BusinessError> {
    let supersedes_valid = body
        .supersedes_link_id
        .as_deref()
        .is_none_or(|value| (1..=180).contains(&scalars(value)));
    let valid = (1..=255).contains(&scalars(&body.filename))
        && (1..=100).contains(&scalars(&body.media_type))
        && (1..=10 * 1024 * 1024).contains(&body.bytes)
        && body
            .caption
            .as_deref()
            .is_none_or(|value| scalars(value) <= 1000)
        && supersedes_valid;
    if valid {
        Ok(())
    } else {
        Err(reserve_validation_failed())
    }
}

async fn reserve_attachment_file(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, set_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(malformed());
        }
        // Retained route: a present Origin must equal the public origin;
        // an absent Origin is not rejected at the router.
        let origin = unique_header(&headers, header::ORIGIN)?;
        if origin.is_some_and(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        // Retained route order: Idempotency-Key is proven before the
        // body schema, so a key failure wins over a body failure.
        let key = command_key(&headers)?;
        json_content_type(&headers)?;
        // Retained route: `boundedJsonBody` at 64 KiB rejects over-limit
        // bodies with 413 JSON_BODY_LIMIT before parsing.
        if declared_body_too_large(&headers, RESERVE_BODY_LIMIT)? {
            return Err(json_body_limit());
        }
        let bytes = to_bytes(request.into_body(), RESERVE_BODY_LIMIT)
            .await
            .map_err(|_| reserve_validation_failed())?;
        let body: ReserveFileBody =
            serde_json::from_slice(&bytes).map_err(|_| reserve_validation_failed())?;
        validate_reserve_file(&body)?;
        // No router set-id shape gate: the retained route passes `setId`
        // to the service, which owns the set lookup. The backend seam
        // owns that lookup and its authorization.
        target
            .backend
            .reserve_file(AttachmentReserveFileHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                set_id: &set_id,
                filename: &body.filename,
                media_type: &body.media_type,
                bytes: body.bytes,
                caption: body.caption.as_deref(),
                supersedes_link_id: body.supersedes_link_id.as_deref(),
                command_key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => created(reply.value()),
        Err(error) if error.code == "JSON_BODY_LIMIT" => {
            let mut response = error_response(error);
            *response.status_mut() = StatusCode::PAYLOAD_TOO_LARGE;
            response
        }
        Err(error) => error_response(error),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WithdrawBody {
    reason: String,
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let key =
        unique_header(headers, HeaderName::from_static("idempotency-key"))?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "A valid Idempotency-Key is required.",
            )
        })?;
    if !valid_command_key(key) {
        return Err(BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "A valid Idempotency-Key is required.",
        ));
    }
    Ok(key.to_owned())
}

fn json_content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
    let value = unique_header(headers, header::CONTENT_TYPE)?.ok_or_else(|| {
        BusinessError::invalid("ATTACHMENT_REQUEST_INVALID", "Review the file request.")
    })?;
    let mut parts = value.split(';');
    let media_type = parts.next().unwrap_or_default().trim();
    if !media_type.eq_ignore_ascii_case("application/json")
        || parts.any(|part| !part.trim().eq_ignore_ascii_case("charset=utf-8"))
    {
        return Err(BusinessError::invalid(
            "ATTACHMENT_REQUEST_INVALID",
            "Review the file request.",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PmsRecordBindBody {
    expected_target_version: i64,
}

/// Mirror of the retained generic bind route's zod schema: one positive
/// `expectedTargetVersion`. No unknown fields.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GenericBindBody {
    expected_target_version: i64,
}

fn validate_generic_bind(body: &GenericBindBody) -> Result<(), BusinessError> {
    if (1..=9_007_199_254_740_991).contains(&body.expected_target_version) {
        Ok(())
    } else {
        Err(bind_validation_failed())
    }
}

async fn bind_generic_attachment_set(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, set_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(malformed());
        }
        // Retained bare route: a present Origin must equal the public
        // origin; an absent Origin is not rejected at the router (the
        // backend still owns current WorkContext resolution). The
        // private PMS/shared ingresses below keep their exact-origin
        // requirement instead.
        let origin = unique_header(&headers, header::ORIGIN)?;
        if origin.is_some_and(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        // Retained route order: Idempotency-Key is proven before the
        // body schema, so a key failure wins over a body failure.
        let key = command_key(&headers)?;
        json_content_type(&headers)?;
        // Retained route: `boundedJsonBody` at 2 MiB rejects over-limit
        // bodies with 413 JSON_BODY_LIMIT before parsing.
        if declared_body_too_large(&headers, CREATE_SET_BODY_LIMIT)? {
            return Err(json_body_limit());
        }
        let bytes = to_bytes(request.into_body(), CREATE_SET_BODY_LIMIT)
            .await
            .map_err(|_| bind_validation_failed())?;
        let body: GenericBindBody =
            serde_json::from_slice(&bytes).map_err(|_| bind_validation_failed())?;
        validate_generic_bind(&body)?;
        // No router set-id shape gate: the retained route passes `setId`
        // to the owner-routing decision behind the backend seam, which
        // owns the set lookup and its authorization.
        target
            .backend
            .bind_generic_set(AttachmentGenericBindHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                set_id: &set_id,
                expected_target_version: body.expected_target_version,
                command_key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) if error.code == "JSON_BODY_LIMIT" => {
            let mut response = error_response(error);
            *response.status_mut() = StatusCode::PAYLOAD_TOO_LARGE;
            response
        }
        Err(error) => error_response(error),
    }
}

async fn bind_pms_record(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, set_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    attachment_bind_response(state, slug, set_id, request, false).await
}

async fn bind_shared_record(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, set_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    attachment_bind_response(state, slug, set_id, request, true).await
}

async fn attachment_bind_response(
    state: Arc<AttachmentReadHttpState>,
    slug: String,
    set_id: String,
    request: Request,
    shared: bool,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        if unique_header(&headers, HeaderName::from_static("x-erpx-api-transport"))?
            == Some("public")
        {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        if request.uri().query().is_some() {
            return Err(malformed().into());
        }
        if unique_header(&headers, header::ORIGIN)? != Some(target.origin.as_str()) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            )
            .into());
        }
        if if shared {
            set_id.is_empty() || set_id.chars().count() > 2 * 1024 * 1024 || set_id.contains('\0')
        } else {
            !valid_link_id(&set_id)
        } {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Hotel file set not found.",
            )
            .into());
        }
        json_content_type(&headers)?;
        let key = command_key(&headers)?;
        let body = to_bytes(request.into_body(), COMMAND_BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let body: PmsRecordBindBody = serde_json::from_slice(&body).map_err(|_| malformed())?;
        if !(1..=9_007_199_254_740_991).contains(&body.expected_target_version) {
            return Err(malformed().into());
        }
        target
            .backend
            .bind_pms_record(PmsRecordBindHttpRequest {
                shared,
                host: &target.host,
                headers: &headers,
                set_id: &set_id,
                command_key: &key,
                expected_version: body.expected_target_version,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(failure) => match failure.message {
            Some(message) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error":{"code":failure.error.code,"message":message}})),
            )
                .into_response(),
            None => error_response(failure.error),
        },
    }
}

async fn withdraw_link(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    withdraw_response(state, slug, link_id, request, false).await
}

async fn withdraw_public_link(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    withdraw_response(state, slug, link_id, request, true).await
}

async fn withdraw_response(
    state: Arc<AttachmentReadHttpState>,
    slug: String,
    link_id: String,
    request: Request,
    public: bool,
) -> Response {
    let headers = request.headers().clone();
    let dedicated = public;
    let public = match unique_header(&headers, HeaderName::from_static("x-erpx-api-transport")) {
        Ok(value) => public && value == Some("public"),
        Err(error) => return error_response(error),
    };
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        let legacy_field = dedicated && !public && target.backend.uses_field_withdrawal_alias();
        if !legacy_field && request.uri().query().is_some_and(|value| !value.is_empty()) {
            return Err(malformed());
        }
        if if public || legacy_field {
            link_id.is_empty()
                || link_id.chars().count() > 2 * 1024 * 1024
                || link_id.contains('\0')
        } else {
            !valid_link_id(&link_id)
        } {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_LINK_NOT_FOUND",
                "File link not found.",
            ));
        }
        let origin = unique_header(&headers, header::ORIGIN)?;
        if origin.is_some_and(|origin| origin != target.origin)
            || (!public && !legacy_field && origin.is_none())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        if !legacy_field {
            json_content_type(&headers)?;
        }
        let key = command_key(&headers)?;
        let bytes = match to_bytes(
            request.into_body(),
            if public || legacy_field {
                2 * 1024 * 1024
            } else {
                COMMAND_BODY_LIMIT
            },
        )
        .await
        {
            Ok(bytes) => bytes,
            Err(_) if public => {
                return Err(BusinessError::invalid(
                    "JSON_BODY_LIMIT",
                    "The request body is too large.",
                ));
            }
            Err(_) => return Err(malformed()),
        };
        if bytes.is_empty() {
            return Err(malformed());
        }
        let reason = if public || legacy_field {
            let body: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
            body.get("reason")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| (3..=1000).contains(&value.chars().count()))
                .ok_or_else(|| {
                    BusinessError::invalid("VALIDATION_FAILED", "A withdrawal reason is required.")
                })?
                .to_owned()
        } else {
            serde_json::from_slice::<WithdrawBody>(&bytes)
                .map_err(|_| malformed())?
                .reason
        };
        target
            .backend
            .withdraw(AttachmentCommandHttpWithdrawRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                link_id: &link_id,
                reason: &reason,
                command_key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) if public && reply.context.is_null() => {
            bounded(serde_json::json!({ "data": reply.data }))
        }
        Ok(reply) => bounded(reply.value()),
        Err(error) if error.code == "JSON_BODY_LIMIT" => {
            let mut response = error_response(error);
            *response.status_mut() = StatusCode::PAYLOAD_TOO_LARGE;
            response
        }
        Err(error) => error_response(error),
    }
}

async fn content_by_link(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let (variant, page) = match content_query(request.uri().query()) {
        Ok(value) => value,
        Err(error) => return error_response(error),
    };
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if !valid_link_id(&link_id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_LINK_NOT_FOUND",
                "File link not found.",
            ));
        }
        ensure_empty_body(request).await?;
        target
            .backend
            .content_by_link(AttachmentContentHttpByLinkRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                link_id: &link_id,
                variant,
                page,
            })
            .await
    }
    .await;
    // Retained generic route parity: the bare public wire serves any
    // verified media type (csv/xlsx/docx originals included) with the
    // retained TS headers only. The strict allowlist + proof headers stay
    // on the private by-attachment wire below.
    match result.and_then(|reply| verified_generic_content_response(reply, variant)) {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

async fn shared_project_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        if headers.contains_key("x-erpx-api-transport") {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        }
        let target = target(&state, &headers, &slug)?;
        let variant = match request.uri().query() {
            None | Some("") | Some("variant=original") => "original",
            Some("variant=preview") => "preview",
            _ => return Err(malformed()),
        };
        if link_id.is_empty() || link_id.contains('\0') {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_LINK_NOT_FOUND",
                "File link not found.",
            ));
        }
        ensure_empty_body(request).await?;
        target
            .backend
            .shared_project_content(AttachmentContentHttpByLinkRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                link_id: &link_id,
                variant,
                page: None,
            })
            .await
    }
    .await;
    match result {
        Ok(Some(content)) => project_attachment_file_response(content),
        Ok(None) => (
            StatusCode::NO_CONTENT,
            [(header::CACHE_CONTROL, "private, no-store")],
        )
            .into_response(),
        Err(error) => error_response(error),
    }
}

async fn shared_supplier_bill_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(
        state,
        slug,
        link_id,
        request,
        PrivateContentOwner::SupplierBill,
    )
    .await
}

async fn shared_messaging_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(
        state,
        slug,
        link_id,
        request,
        PrivateContentOwner::Messaging,
    )
    .await
}

async fn shared_talent_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(state, slug, link_id, request, PrivateContentOwner::Talent).await
}

async fn shared_incident_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(state, slug, link_id, request, PrivateContentOwner::Incident).await
}

async fn shared_ticket_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(state, slug, link_id, request, PrivateContentOwner::Ticket).await
}

async fn shared_brand_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(state, slug, link_id, request, PrivateContentOwner::Brand).await
}

async fn shared_generic_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(state, slug, link_id, request, PrivateContentOwner::Generic).await
}

enum PrivateContentOwner {
    SupplierBill,
    Messaging,
    Talent,
    Incident,
    Ticket,
    Brand,
    Generic,
}

async fn shared_private_content(
    state: Arc<AttachmentReadHttpState>,
    slug: String,
    link_id: String,
    request: Request,
    owner: PrivateContentOwner,
) -> Response {
    if request.headers().contains_key("x-erpx-api-transport") {
        return error_response(missing());
    }
    if request.method().as_str() != "GET" {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let result = async move {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        let variant = match request.uri().query() {
            None | Some("") | Some("variant=original") => "original",
            Some("variant=preview") => "preview",
            _ => return Err(malformed()),
        };
        if link_id.is_empty() || link_id.contains('\0') {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_NOT_FOUND",
                "File evidence not found.",
            ));
        }
        ensure_empty_body(request).await?;
        let request = AttachmentContentHttpByLinkRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            link_id: &link_id,
            variant,
            page: None,
        };
        let generic = matches!(owner, PrivateContentOwner::Generic);
        let reply = match owner {
            PrivateContentOwner::SupplierBill => {
                target.backend.shared_supplier_bill_content(request).await
            }
            PrivateContentOwner::Messaging => {
                target.backend.shared_messaging_content(request).await
            }
            PrivateContentOwner::Talent => target.backend.shared_talent_content(request).await,
            PrivateContentOwner::Incident => target.backend.shared_incident_content(request).await,
            PrivateContentOwner::Ticket => target.backend.shared_ticket_content(request).await,
            PrivateContentOwner::Brand => target.backend.shared_brand_content(request).await,
            PrivateContentOwner::Generic => target.backend.shared_generic_content(request).await,
        };
        reply?
            .map(|reply| {
                if generic {
                    verified_generic_content_response(reply, variant)
                } else {
                    verified_link_content_response(reply, variant)
                }
            })
            .transpose()
    }
    .await;
    match result {
        Ok(Some(response)) => response,
        Ok(None) => (
            StatusCode::NO_CONTENT,
            [(header::CACHE_CONTROL, "private, no-store")],
        )
            .into_response(),
        Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => (
            StatusCode::LOCKED,
            Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response(),
        Err(error) => error_response(error),
    }
}

async fn content_by_attachment(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, attachment_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let public = match unique_header(&headers, HeaderName::from_static("x-erpx-api-transport")) {
        Ok(value) => value == Some("public"),
        Err(error) => return error_response(error),
    };
    let (variant, page) = if public {
        (ordinary_content_variant(request.uri().query()), None)
    } else {
        match content_query(request.uri().query()) {
            Ok(value) => value,
            Err(error) => return error_response(error),
        }
    };
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        if !valid_link_id(&attachment_id) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_NOT_FOUND",
                "Attachment not found.",
            ));
        }
        ensure_empty_body(request).await?;
        target
            .backend
            .content_by_attachment(AttachmentContentHttpByAttachmentRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                attachment_id: &attachment_id,
                variant,
                page,
            })
            .await
    }
    .await;
    match result.and_then(|reply| {
        if public {
            ordinary_content_response(reply, variant)
        } else {
            content_response(reply, variant)
        }
    }) {
        Ok(response) => response,
        // Retained generic service: a quarantined/rejected source is 423
        // LOCKED on this wire, not the generic Conflict mapping (mirrors the
        // shared-private content arm above).
        Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => (
            StatusCode::LOCKED,
            Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response(),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    const ORIGINAL: &[u8] = b"%PDF-1.4 native attachment";
    const PREVIEW: &[u8] = b"\x89WEBP native preview";

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        broken: bool,
    }

    fn denied() -> BusinessError {
        BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
    }

    impl AttachmentReadHttpBackend for Probe {
        fn list<'a>(
            &'a self,
            _: AttachmentReadHttpListRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            Box::pin(async { Err(denied()) })
        }
        fn status<'a>(
            &'a self,
            _: AttachmentReadHttpStatusRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            Box::pin(async { Err(denied()) })
        }
        fn withdraw<'a>(
            &'a self,
            _: AttachmentCommandHttpWithdrawRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            Box::pin(async { Err(denied()) })
        }
        fn create_set<'a>(
            &'a self,
            request: AttachmentCreateSetHttpRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            self.seen.lock().unwrap().push(format!(
                "create|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.target_type,
                request.target_id,
                request.component_kind,
                request.component_ref.unwrap_or("-"),
                request.purpose_key,
                request.expected_target_version,
                request.command_key,
                request.headers[header::COOKIE].to_str().unwrap(),
            ));
            Box::pin(async move {
                Ok(AttachmentReadHttpReply {
                    data: serde_json::json!({"id": "set-1"}),
                    context: serde_json::json!({"holdingSlug": "acme"}),
                })
            })
        }
        fn link_existing<'a>(
            &'a self,
            request: AttachmentLinkHttpRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            self.seen.lock().unwrap().push(format!(
                "link|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.set_id,
                request.source_link_id,
                request.caption.unwrap_or("-"),
                request.command_key,
            ));
            Box::pin(async move {
                Ok(AttachmentReadHttpReply {
                    data: serde_json::json!({"attachmentLinkId": "link-1", "sourceId": "att-1"}),
                    context: serde_json::json!({"holdingSlug": "acme"}),
                })
            })
        }
        fn complete_generic_upload<'a>(
            &'a self,
            request: AttachmentUploadHttpRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            self.seen.lock().unwrap().push(format!(
                "upload|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.upload_id,
                request.content_type.unwrap_or("-"),
                request.content_length.unwrap_or("-"),
                request.bytes.len(),
            ));
            let upload_id = request.upload_id.to_owned();
            Box::pin(async move {
                match upload_id.as_str() {
                    // Compat scan gate: source is not yet available.
                    "up-scan" => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "ATTACHMENT_NOT_AVAILABLE",
                        "The file did not pass security scanning.",
                    )),
                    // Provider storage-full refusal.
                    "up-full" => Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "UPLOAD_STORAGE_FULL",
                        "File storage is temporarily full. Your draft is saved; try the upload again later.",
                    )),
                    // Reservation expired or minted for another actor.
                    "up-missing" => Err(BusinessError::new(
                        FailureKind::NotFound,
                        "UPLOAD_NOT_FOUND",
                        "Upload intent not found or expired.",
                    )),
                    // Compatibility context drift.
                    "up-compat" => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED",
                        "This legacy upload no longer matches an approved domain binding context.",
                    )),
                    _ => Ok(AttachmentReadHttpReply {
                        data: serde_json::json!({
                            "uploadIntentId": upload_id,
                            "attachmentLinkId": "link-1",
                            "sourceId": format!("attachment-{upload_id}"),
                            "state": "quarantined",
                            "status": "scan_pending",
                        }),
                        context: serde_json::json!({"holdingSlug": "acme"}),
                    }),
                }
            })
        }
        fn create_bare_upload<'a>(
            &'a self,
            request: AttachmentBareUploadHttpRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            self.seen.lock().unwrap().push(format!(
                "bare|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.owner_type,
                request.owner_id,
                request.purpose,
                request.filename,
                request.media_type,
                request.bytes,
                request
                    .expected_version
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "-".into()),
                request.command_key,
            ));
            Box::pin(async move {
                Ok(AttachmentReadHttpReply {
                    data: serde_json::json!({
                        "id": "up-intent-1",
                        "uploadIntentId": "up-intent-1",
                        "attachmentSetId": "set-1",
                        "expectedTargetVersion": 3,
                    }),
                    context: serde_json::json!({"holdingSlug": "acme"}),
                })
            })
        }
        fn reserve_file<'a>(
            &'a self,
            request: AttachmentReserveFileHttpRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            self.seen.lock().unwrap().push(format!(
                "reserve|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.set_id,
                request.filename,
                request.media_type,
                request.bytes,
                request.caption.unwrap_or("-"),
                request.supersedes_link_id.unwrap_or("-"),
                request.command_key,
            ));
            Box::pin(async move {
                Ok(AttachmentReadHttpReply {
                    data: serde_json::json!({
                        "uploadIntentId": "up-1",
                        "attachmentLinkId": "link-1",
                    }),
                    context: serde_json::json!({"holdingSlug": "acme"}),
                })
            })
        }
        fn bind_generic_set<'a>(
            &'a self,
            request: AttachmentGenericBindHttpRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            self.seen.lock().unwrap().push(format!(
                "bind|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.set_id,
                request.expected_target_version,
                request.command_key,
            ));
            Box::pin(async move {
                Ok(AttachmentReadHttpReply {
                    data: serde_json::json!({"setId": "set-1", "version": 4}),
                    context: serde_json::json!({"holdingSlug": "acme"}),
                })
            })
        }
        fn complete_set_upload<'a>(
            &'a self,
            request: AttachmentSetUploadHttpRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            self.seen.lock().unwrap().push(format!(
                "setupload|{}|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.set_id,
                request.upload_id,
                request.content_type.unwrap_or("-"),
                request.content_length.unwrap_or("-"),
                request.bytes.len(),
            ));
            let upload_id = request.upload_id.to_owned();
            Box::pin(async move {
                Ok(AttachmentReadHttpReply {
                    data: serde_json::json!({
                        "uploadIntentId": upload_id,
                        "attachmentLinkId": "link-1",
                        "sourceId": format!("attachment-{upload_id}"),
                        "state": "quarantined",
                        "status": "scan_pending",
                    }),
                    context: serde_json::json!({"holdingSlug": "acme"}),
                })
            })
        }
        fn shared_supplier_bill_content<'a>(
            &'a self,
            request: AttachmentContentHttpByLinkRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
            self.seen.lock().unwrap().push(format!(
                "supplier|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.link_id,
                request.variant,
                request.headers["x-erpx-context-assignment"]
                    .to_str()
                    .unwrap(),
                request.headers[header::COOKIE].to_str().unwrap(),
            ));
            assert_eq!(request.page, None);
            Box::pin(async move {
                if request.link_id == "other-owner" {
                    return Ok(None);
                }
                if request.link_id == "quarantined" {
                    return Err(BusinessError::new(
                        FailureKind::NotFound,
                        "ATTACHMENT_NOT_AVAILABLE",
                        "The file is still quarantined or was rejected.",
                    ));
                }
                let preview = request.variant == "preview";
                let bytes = if preview {
                    PREVIEW
                } else {
                    b"name,amount\nfee,100\n"
                };
                Ok(Some(AttachmentContentHttpReply {
                    media_type: if preview { "image/webp" } else { "text/csv" }.into(),
                    filename: "préview (2).csv".into(),
                    inline: preview,
                    body: bytes.to_vec(),
                    checksum_sha256: if request.link_id == "corrupt" {
                        "0".repeat(64)
                    } else {
                        hex::encode(Sha256::digest(bytes))
                    },
                }))
            })
        }
        fn shared_generic_content<'a>(
            &'a self,
            request: AttachmentContentHttpByLinkRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
            self.seen.lock().unwrap().push(format!(
                "generic|{}|{}|{}|{}",
                request.host, request.holding_slug, request.link_id, request.variant,
            ));
            assert_eq!(request.page, None);
            Box::pin(async move {
                match request.link_id {
                    // Outside the Generic owner: the shared dispatcher
                    // fallback signal.
                    "other-owner" => return Ok(None),
                    "generic-quarantined" => {
                        return Err(BusinessError::new(
                            FailureKind::Conflict,
                            "ATTACHMENT_NOT_AVAILABLE",
                            "The file is still quarantined or was rejected.",
                        ));
                    }
                    "generic-missing-store" => {
                        return Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "FILE_UNAVAILABLE",
                            "The private file is temporarily unavailable.",
                        ));
                    }
                    "generic-preview-missing" => {
                        return Err(BusinessError::new(
                            FailureKind::NotFound,
                            "ATTACHMENT_PREVIEW_NOT_FOUND",
                            "A safe preview is not available.",
                        ));
                    }
                    _ => {}
                }
                let preview = request.variant == "preview";
                let bytes = if preview {
                    PREVIEW
                } else {
                    b"name,amount\nfee,100\n"
                };
                Ok(Some(AttachmentContentHttpReply {
                    media_type: if preview { "image/webp" } else { "text/csv" }.into(),
                    // Wire filename, as the generic use case produces it:
                    // the preview variant already carries the prefix.
                    filename: if preview {
                        "preview-préview (2).csv".into()
                    } else {
                        "préview (2).csv".into()
                    },
                    inline: preview,
                    body: bytes.to_vec(),
                    checksum_sha256: if request.link_id == "generic-corrupt" {
                        "0".repeat(64)
                    } else {
                        hex::encode(Sha256::digest(bytes))
                    },
                }))
            })
        }
        fn content_by_link<'a>(
            &'a self,
            request: AttachmentContentHttpByLinkRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentContentHttpReply> {
            let cookie = request
                .headers
                .get("cookie")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .to_owned();
            self.seen.lock().unwrap().push(format!(
                "link|{}|{}|{}|{}|{}|{cookie}",
                request.host,
                request.holding_slug,
                request.link_id,
                request.variant,
                request.page.unwrap_or(0)
            ));
            let preview = request.variant == "preview";
            let csv_link = request.link_id == "csv-link" && !preview;
            Box::pin(async move {
                if csv_link {
                    let bytes = b"name,amount\nfee,100\n";
                    return Ok(AttachmentContentHttpReply {
                        media_type: "text/csv".into(),
                        filename: "evidence.csv".into(),
                        inline: false,
                        body: bytes.to_vec(),
                        checksum_sha256: hex::encode(Sha256::digest(bytes)),
                    });
                }
                Ok(AttachmentContentHttpReply {
                    media_type: if preview {
                        "image/webp"
                    } else {
                        "application/pdf"
                    }
                    .into(),
                    filename: if preview {
                        "preview.png"
                    } else {
                        "evidence.pdf"
                    }
                    .into(),
                    inline: preview,
                    body: if preview { PREVIEW } else { ORIGINAL }.to_vec(),
                    checksum_sha256: if self.broken {
                        "0".repeat(64)
                    } else {
                        hex::encode(Sha256::digest(if preview { PREVIEW } else { ORIGINAL }))
                    },
                })
            })
        }
        fn content_by_attachment<'a>(
            &'a self,
            request: AttachmentContentHttpByAttachmentRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentContentHttpReply> {
            self.seen.lock().unwrap().push(format!(
                "attachment|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.attachment_id,
                request.variant,
                request.page.unwrap_or(0)
            ));
            Box::pin(async move {
                if request.attachment_id == "quarantined" {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "ATTACHMENT_NOT_AVAILABLE",
                        "The file is still quarantined or was rejected.",
                    ));
                }
                if request.attachment_id == "csv-attachment" {
                    let bytes = b"name,amount\nfee,100\n";
                    return Ok(AttachmentContentHttpReply {
                        media_type: "text/csv".into(),
                        filename: "résumé fees.csv".into(),
                        inline: false,
                        body: bytes.to_vec(),
                        checksum_sha256: hex::encode(Sha256::digest(bytes)),
                    });
                }
                Ok(AttachmentContentHttpReply {
                    media_type: "image/webp".into(),
                    filename: "preview.png".into(),
                    inline: true,
                    body: PREVIEW.to_vec(),
                    checksum_sha256: hex::encode(Sha256::digest(PREVIEW)),
                })
            })
        }
    }

    struct DefaultBackend;
    impl AttachmentReadHttpBackend for DefaultBackend {
        fn list<'a>(
            &'a self,
            _: AttachmentReadHttpListRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            Box::pin(async { Err(denied()) })
        }
        fn status<'a>(
            &'a self,
            _: AttachmentReadHttpStatusRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            Box::pin(async { Err(denied()) })
        }
        fn withdraw<'a>(
            &'a self,
            _: AttachmentCommandHttpWithdrawRequest<'a>,
        ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
            Box::pin(async { Err(denied()) })
        }
    }

    fn target(host: &str, backend: Arc<dyn AttachmentReadHttpBackend>) -> AttachmentReadHttpTarget {
        AttachmentReadHttpTarget {
            host: host.into(),
            holding_slug: "acme".into(),
            origin: format!("https://{host}"),
            backend,
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, Vec<u8>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let split = bytes
            .windows(4)
            .position(|part| part == b"\r\n\r\n")
            .unwrap()
            + 4;
        let text = String::from_utf8_lossy(&bytes[..split]).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        (status, text.to_ascii_lowercase(), bytes[split..].to_vec())
    }

    fn get(path: &str, host: &str) -> String {
        format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n"
        )
    }

    #[test]
    fn create_set_bounds_count_unicode_scalars() {
        let mut body = CreateSetBody {
            target_type: "asset".into(),
            target_id: "ก".repeat(180),
            component_kind: "record".into(),
            component_ref: None,
            purpose_key: "manual".into(),
            expected_target_version: 1,
        };
        assert!(validate_create_set(&body).is_ok());
        body.target_id = "\u{1F600}".repeat(181);
        assert!(validate_create_set(&body).is_err());
        body.target_id = "record-1".into();
        body.purpose_key = "ก".repeat(80);
        assert!(validate_create_set(&body).is_ok());
        body.purpose_key = "ก".repeat(81);
        assert!(validate_create_set(&body).is_err());
    }

    #[tokio::test]
    async fn supplier_bill_ingress_keeps_private_routing_and_legacy_link_response() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = pms_record_bind_router(vec![target(
            "acme.example.test",
            Arc::new(Probe {
                seen: seen.clone(),
                broken: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let path = |id: &str, query: &str| {
            format!(
                "/api/v1/holdings/acme/attachment-links/{id}/shared-supplier-bill-content{query}"
            )
        };
        let request = |method, path: String, host, extra: &str| {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nX-ERPX-Context-Assignment: finance-role\r\nRange: bytes=1-2\r\n{extra}Connection: close\r\n\r\n"
            )
        };
        for (id, query, variant, media_type, body, disposition) in [
            (
                "link%2Fopaque",
                "?variant=original",
                "original",
                "text/csv",
                b"name,amount\nfee,100\n".as_slice(),
                "attachment; filename*=utf-8''pr%c3%a9view%20(2).csv",
            ),
            (
                "link%2Fopaque",
                "?variant=preview",
                "preview",
                "image/webp",
                PREVIEW,
                "inline; filename*=utf-8''preview-pr%c3%a9view%20(2).csv",
            ),
        ] {
            let (status, headers, bytes) = http(
                addr,
                request("GET", path(id, query), "acme.example.test", ""),
            )
            .await;
            assert_eq!(status, 200);
            assert_eq!(bytes, body);
            assert!(headers.contains(&format!("content-type: {media_type}")));
            assert!(headers.contains(&format!("content-disposition: {disposition}")));
            assert!(headers.contains("cache-control: private, no-store"));
            assert!(headers.contains("x-content-type-options: nosniff"));
            assert!(headers.contains("accept-ranges: none"));
            assert_eq!(
                headers.contains("content-security-policy: sandbox; default-src 'none'"),
                variant == "preview",
            );
            assert!(!headers.contains("x-erpx-checksum-sha256"));
            assert!(!headers.contains("referrer-policy"));
        }

        for (method, id, query, host, extra, expected) in [
            ("GET", "quarantined", "", "acme.example.test", "", 423),
            ("GET", "other-owner", "", "acme.example.test", "", 204),
            ("GET", "corrupt", "", "acme.example.test", "", 503),
            (
                "GET",
                "link",
                "?variant=original&variant=preview",
                "acme.example.test",
                "",
                422,
            ),
            ("GET", "link", "", "foreign.example.test", "", 404),
            (
                "GET",
                "link",
                "",
                "acme.example.test",
                "X-ERPX-API-Transport: public\r\n",
                404,
            ),
            ("HEAD", "link", "", "acme.example.test", "", 405),
        ] {
            let (status, _, _) = http(addr, request(method, path(id, query), host, extra)).await;
            assert_eq!(status, expected);
        }
        assert_eq!(
            seen.lock().unwrap()[..2],
            [
                "supplier|acme.example.test|acme|link/opaque|original|finance-role|erpx=session",
                "supplier|acme.example.test|acme|link/opaque|preview|finance-role|erpx=session",
            ],
        );
        assert_eq!(seen.lock().unwrap().len(), 5);
        server.abort();
    }

    #[test]
    fn content_query_normalizes_page_and_rejects_unknown_keys() {
        assert_eq!(content_query(None).unwrap(), ("original", None));
        assert_eq!(
            content_query(Some("variant=original")).unwrap(),
            ("original", None)
        );
        assert_eq!(
            content_query(Some("variant=original&page=2&frontLocation=front")).unwrap(),
            ("preview", Some(2))
        );
        assert_eq!(content_query(Some("page=1")).unwrap(), ("preview", Some(1)));
        assert!(content_query(Some("variant=thumb")).is_err());
        assert!(content_query(Some("page=0")).is_err());
        assert!(content_query(Some("variant=a&variant=b")).is_err());
        assert!(content_query(Some("extra=1")).is_err());
    }

    #[test]
    fn ordinary_content_browser_variant_and_verified_headers_match_legacy() {
        assert_eq!(ordinary_content_variant(None), "original");
        assert_eq!(ordinary_content_variant(Some("extra=1&page")), "preview");
        assert_eq!(ordinary_content_variant(Some("%70age=bad")), "preview");
        assert_eq!(
            ordinary_content_variant(Some("variant=bogus&variant=preview")),
            "original"
        );
        assert_eq!(
            ordinary_content_variant(Some("varia%6et=prev%69ew")),
            "preview"
        );

        let preview = AttachmentContentHttpReply {
            media_type: "image/webp".into(),
            filename: "preview-résumé.pdf".into(),
            inline: true,
            body: PREVIEW.to_vec(),
            checksum_sha256: hex::encode(Sha256::digest(PREVIEW)),
        };
        let response = ordinary_content_response(preview.clone(), "preview").unwrap();
        assert_eq!(
            response.headers()[header::CONTENT_DISPOSITION],
            "inline; filename*=UTF-8''r%C3%A9sum%C3%A9.pdf"
        );
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            "default-src 'none'; sandbox"
        );
        assert!(!response.headers().contains_key("x-erpx-checksum-sha256"));
        let original = AttachmentContentHttpReply {
            media_type: "application/pdf".into(),
            filename: "original.pdf".into(),
            inline: false,
            body: ORIGINAL.to_vec(),
            checksum_sha256: hex::encode(Sha256::digest(ORIGINAL)),
        };
        let response = ordinary_content_response(original, "original").unwrap();
        assert_eq!(
            response.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename*=UTF-8''original.pdf"
        );
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            "default-src 'none'; sandbox"
        );
        let corrupted = AttachmentContentHttpReply {
            body: b"changed".to_vec(),
            ..preview
        };
        assert!(ordinary_content_response(corrupted, "preview").is_err());

        // Retained generic route parity: any stored media type that passed
        // selection is served on the ordinary wire (no private allowlist).
        for (media_type, filename, body) in [
            (
                "text/csv",
                "résumé fees.csv",
                b"name,amount\nfee,100\n".as_slice(),
            ),
            (
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                "fees.xlsx",
                b"PK\x03\x04 native sheet".as_slice(),
            ),
        ] {
            let reply = AttachmentContentHttpReply {
                media_type: media_type.into(),
                filename: filename.into(),
                inline: false,
                body: body.to_vec(),
                checksum_sha256: hex::encode(Sha256::digest(body)),
            };
            let response = ordinary_content_response(reply, "original").unwrap();
            assert_eq!(response.headers()[header::CONTENT_TYPE], media_type);
            assert_eq!(
                response.headers()[header::CONTENT_SECURITY_POLICY],
                "default-src 'none'; sandbox"
            );
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "private, no-store"
            );
            assert_eq!(
                response.headers()[header::X_CONTENT_TYPE_OPTIONS],
                "nosniff"
            );
            assert_eq!(
                response.headers()[HeaderName::from_static("accept-ranges")],
                "none"
            );
            assert!(!response.headers().contains_key("x-erpx-checksum-sha256"));
            assert!(!response.headers().contains_key(header::REFERRER_POLICY));
        }
        let csv = AttachmentContentHttpReply {
            media_type: "text/csv".into(),
            filename: "résumé fees.csv".into(),
            inline: false,
            body: b"name,amount\nfee,100\n".to_vec(),
            checksum_sha256: hex::encode(Sha256::digest(b"name,amount\nfee,100\n")),
        };
        let response = ordinary_content_response(csv, "original").unwrap();
        assert_eq!(
            response.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename*=UTF-8''r%C3%A9sum%C3%A9%20fees.csv"
        );
    }

    #[tokio::test]
    async fn content_routes_serve_exact_status_type_range_and_bytes() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = attachment_read_router(vec![target(
            "acme.example.test",
            Arc::new(Probe {
                seen: seen.clone(),
                broken: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let (status, headers, body) = http(
            addr,
            get(
                "/api/v1/holdings/acme/attachment-links/link-1/content?variant=original",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(headers.contains("content-type: application/pdf"));
        assert!(headers.contains("content-disposition: attachment; filename*=utf-8''evidence.pdf"));
        assert!(headers.contains("accept-ranges: none"));
        assert!(headers.contains("cache-control: private, no-store"));
        assert!(!headers.contains("referrer-policy"));
        assert!(headers.contains("x-content-type-options: nosniff"));
        assert!(!headers.contains("x-erpx-checksum-sha256"));
        assert!(!headers.contains("content-security-policy"));
        assert_eq!(body, ORIGINAL);

        let (status, headers, body) = http(
            addr,
            get(
                "/api/v1/holdings/acme/attachments/attachment-1/content?page=2",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(headers.contains("content-type: image/webp"));
        assert!(headers.contains("content-disposition: inline; filename*=utf-8''preview.png"));
        assert!(headers.contains("content-security-policy: sandbox; default-src 'none'"));
        assert!(headers.contains("accept-ranges: none"));
        assert_eq!(body, PREVIEW);
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "link|acme.example.test|acme|link-1|original|0|erpx=session",
                "attachment|acme.example.test|acme|attachment-1|preview|2",
            ]
        );
        let (status, headers, body) = http(
            addr,
            get(
                "/api/v1/holdings/acme/attachments/attachment-1/content?extra=1&page=bad",
                "acme.example.test",
            )
            .replace("Connection:", "X-Erpx-Api-Transport: public\r\nConnection:"),
        )
        .await;
        assert_eq!(status, 200);
        assert!(headers.contains("content-security-policy: default-src 'none'; sandbox"));
        assert!(!headers.contains("x-erpx-checksum-sha256"));
        assert_eq!(body, PREVIEW);
        assert_eq!(
            seen.lock().unwrap().last().unwrap(),
            "attachment|acme.example.test|acme|attachment-1|preview|0",
        );
        // Retained generic route has no media allowlist: a csv original
        // serves on the bare link wire exactly as the TS fallback serves it.
        let (status, headers, body) = http(
            addr,
            get(
                "/api/v1/holdings/acme/attachment-links/csv-link/content?variant=original",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(headers.contains("content-type: text/csv"));
        assert!(headers.contains("content-disposition: attachment; filename*=utf-8''evidence.csv"));
        assert_eq!(body, b"name,amount\nfee,100\n");
    }

    #[tokio::test]
    async fn list_content_router_mounts_list_and_content_without_status() {
        // N322 T2 guard: the list+content router must merge beside the
        // withdraw router without panic, mount list/content, and leave
        // bare link status unmounted (field-service reservation reads
        // own it in PDA; re-registering it would panic on merge).
        let backend: Arc<dyn AttachmentReadHttpBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            broken: false,
        });
        let router =
            attachment_list_content_router(vec![target("acme.example.test", backend.clone())])
                .unwrap()
                .merge(
                    attachment_withdraw_router(vec![target("acme.example.test", backend)]).unwrap(),
                );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        // List mounted: handler filter validation rejects the bare
        // query (422), not axum plain 404.
        let (status, _, body) = http(
            addr,
            get("/api/v1/holdings/acme/attachment-sets", "acme.example.test"),
        )
        .await;
        assert_eq!(status, 422);
        assert_ne!(body, b"Not Found");
        // Status deliberately unmounted here: axum plain 404.
        let (status, _, body) = http(
            addr,
            get(
                "/api/v1/holdings/acme/attachment-links/link-1/status",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert!(body.is_empty() || body == b"Not Found");
        // Content mounted.
        let (status, _, _) = http(
            addr,
            get(
                "/api/v1/holdings/acme/attachment-links/link-1/content?variant=original",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 200);
    }

    #[tokio::test]
    async fn ordinary_attachment_content_serves_any_stored_media_and_quarantine_is_locked() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = attachment_read_router(vec![target(
            "acme.example.test",
            Arc::new(Probe {
                seen: seen.clone(),
                broken: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let public = |path: &str| {
            get(path, "acme.example.test")
                .replace("Connection:", "X-Erpx-Api-Transport: public\r\nConnection:")
        };

        // Public ordinary wire: a stored text/csv original is served as-is
        // (no media allowlist), with the retained generic header set.
        let (status, headers, body) = http(
            addr,
            public("/api/v1/holdings/acme/attachments/csv-attachment/content?variant=original"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, b"name,amount\nfee,100\n");
        assert!(headers.contains("content-type: text/csv"));
        assert!(headers.contains(
            "content-disposition: attachment; filename*=utf-8''r%c3%a9sum%c3%a9%20fees.csv"
        ));
        assert!(headers.contains("content-security-policy: default-src 'none'; sandbox"));
        assert!(headers.contains("cache-control: private, no-store"));
        assert!(headers.contains("x-content-type-options: nosniff"));
        assert!(headers.contains("accept-ranges: none"));
        assert!(!headers.contains("x-erpx-checksum-sha256"));
        assert!(!headers.contains("referrer-policy"));

        // Private strict wire keeps the media allowlist: csv fails closed.
        let (status, _, _) = http(
            addr,
            get(
                "/api/v1/holdings/acme/attachments/csv-attachment/content?variant=original",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 503);

        // Quarantined source: 423 LOCKED with the retained code/message on
        // both the public ordinary and private wires.
        for raw in [
            public("/api/v1/holdings/acme/attachments/quarantined/content"),
            get(
                "/api/v1/holdings/acme/attachments/quarantined/content",
                "acme.example.test",
            ),
        ] {
            let (status, _, body) = http(addr, raw).await;
            assert_eq!(status, 423);
            assert_eq!(
                body,
                br#"{"error":{"code":"ATTACHMENT_NOT_AVAILABLE","message":"The file is still quarantined or was rejected."}}"#
            );
        }
        server.abort();
    }

    #[tokio::test]
    async fn content_routes_fail_closed_before_the_backend_and_on_bad_bytes() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = attachment_read_router(vec![
            target(
                "acme.example.test",
                Arc::new(Probe {
                    seen: seen.clone(),
                    broken: false,
                }),
            ),
            target(
                "broken.example.test",
                Arc::new(Probe {
                    seen: seen.clone(),
                    broken: true,
                }),
            ),
            target("default.example.test", Arc::new(DefaultBackend)),
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        for path in [
            "/api/v1/holdings/acme/attachment-links/link-1/content?variant=thumb",
            "/api/v1/holdings/acme/attachment-links/link-1/content?page=0",
            "/api/v1/holdings/acme/attachment-links/link-1/content?extra=1",
            "/api/v1/holdings/other/attachment-links/link-1/content",
            "/api/v1/holdings/acme/attachment-links/link%2Fother/content",
        ] {
            let (status, _, _) = http(addr, get(path, "acme.example.test")).await;
            assert_eq!(
                status,
                if path.contains("/holdings/other/") || path.contains("%2F") {
                    404
                } else {
                    422
                },
                "{path}"
            );
        }
        let (status, _, _) = http(
            addr,
            get(
                "/api/v1/holdings/acme/attachment-links/link-1/content",
                "other.example.test",
            ),
        )
        .await;
        assert_eq!(status, 404);
        let (status, _, _) = http(
            addr,
            get(
                "/api/v1/holdings/acme/attachment-links/link-1/content",
                "broken.example.test",
            ),
        )
        .await;
        assert_eq!(status, 503);
        let (status, _, body) = http(
            addr,
            get(
                "/api/v1/holdings/acme/attachment-links/link-1/content",
                "default.example.test",
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"]["code"],
            "ATTACHMENT_CONTENT_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn create_set_post_mirrors_retained_route_contract() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = attachment_create_set_router(vec![target(
            "acme.example.test",
            Arc::new(Probe {
                seen: seen.clone(),
                broken: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let valid_body = r#"{"targetType":"leave_request","targetId":"leave-1","componentKind":"record","purposeKey":"evidence","expectedTargetVersion":3}"#;
        let post = |path: &str, host: &str, extra: &str, body: &str| {
            format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{body}",
                body.len(),
            )
        };
        let path = "/api/v1/holdings/acme/attachment-sets";

        let (status, headers, body) =
            http(addr, post(path, "acme.example.test", "", valid_body)).await;
        assert_eq!(status, 201);
        assert!(headers.contains("cache-control: private, no-store"));
        assert!(headers.contains("referrer-policy: no-referrer"));
        assert!(headers.contains("x-content-type-options: nosniff"));
        // Exact-body pin: byte equality with the canonical {data, context}
        // envelope serialization.
        assert_eq!(
            body,
            serde_json::to_string(
                &serde_json::json!({"data": {"id": "set-1"}, "context": {"holdingSlug": "acme"}})
            )
            .unwrap()
            .into_bytes()
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "create|acme.example.test|acme|leave_request|leave-1|record|-|evidence|3|command-key-1|erpx=session",
            ]
        );

        let with_ref = r#"{"targetType":"leave_request","targetId":"leave-1","componentKind":"line","componentRef":"line-9","purposeKey":"evidence","expectedTargetVersion":3}"#;
        let (status, _, _) = http(addr, post(path, "acme.example.test", "", with_ref)).await;
        assert_eq!(status, 201);
        assert_eq!(
            seen.lock().unwrap().last().unwrap(),
            "create|acme.example.test|acme|leave_request|leave-1|line|line-9|evidence|3|command-key-1|erpx=session"
        );

        const ORIGIN_FORBIDDEN: &str =
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
        const COMMAND_KEY_REQUIRED: &str = r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"A valid Idempotency-Key is required."}}"#;
        const VALIDATION_FAILED: &str =
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Invalid file set."}}"#;
        const REQUEST_INVALID: &str = r#"{"error":{"code":"ATTACHMENT_REQUEST_INVALID","message":"Review the file request."}}"#;
        const NOT_FOUND: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        for (raw, expected, expected_body) in [
            // Foreign Origin fails closed before the backend.
            (
                post(path, "acme.example.test", "", valid_body).replace(
                    "Origin: https://acme.example.test",
                    "Origin: https://evil.example.test",
                ),
                403,
                ORIGIN_FORBIDDEN,
            ),
            // Missing Idempotency-Key.
            (
                post(path, "acme.example.test", "", valid_body)
                    .replace("Idempotency-Key: command-key-1\r\n", ""),
                422,
                COMMAND_KEY_REQUIRED,
            ),
            // componentKind outside the retained enum.
            (
                post(
                    path,
                    "acme.example.test",
                    "",
                    &valid_body.replace("\"record\"", "\"bogus\""),
                ),
                422,
                VALIDATION_FAILED,
            ),
            // expectedTargetVersion must be a positive int.
            (
                post(
                    path,
                    "acme.example.test",
                    "",
                    &valid_body.replace(":3}", ":0}"),
                ),
                422,
                VALIDATION_FAILED,
            ),
            // Unknown target fields are denied.
            (
                post(
                    path,
                    "acme.example.test",
                    "",
                    &valid_body.replace(
                        "\"expectedTargetVersion\"",
                        "\"extra\":1,\"expectedTargetVersion\"",
                    ),
                ),
                422,
                VALIDATION_FAILED,
            ),
            // Missing JSON Content-Type.
            (
                post(path, "acme.example.test", "", valid_body)
                    .replace("Content-Type: application/json\r\n", ""),
                422,
                REQUEST_INVALID,
            ),
            // Query strings are not part of the bare-path contract.
            (
                post(
                    &format!("{path}?targetType=leave_request"),
                    "acme.example.test",
                    "",
                    valid_body,
                ),
                422,
                REQUEST_INVALID,
            ),
            // Declared over-limit body: retained 413 JSON_BODY_LIMIT pin.
            (
                format!(
                    "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{{}}",
                    CREATE_SET_BODY_LIMIT + 1,
                ),
                413,
                r#"{"error":{"code":"JSON_BODY_LIMIT","message":"The request body is too large."}}"#,
            ),
            // Unregistered Host/Holding pair.
            (
                post(path, "foreign.example.test", "", valid_body),
                404,
                NOT_FOUND,
            ),
            // Wrong method on the bare path.
            (
                format!(
                    "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n"
                ),
                405,
                "",
            ),
        ] {
            let (status, _, body) = http(addr, raw).await;
            assert_eq!(status, expected);
            assert_eq!(body, expected_body.as_bytes());
        }
        // Only the two valid creates reached the backend.
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn create_set_default_backend_stays_unavailable() {
        let router = attachment_create_set_router(vec![target(
            "acme.example.test",
            Arc::new(DefaultBackend),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let body = r#"{"targetType":"leave_request","targetId":"leave-1","componentKind":"record","purposeKey":"evidence","expectedTargetVersion":3}"#;
        let (status, _, bytes) = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/attachment-sets HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            bytes,
            br#"{"error":{"code":"ATTACHMENT_CONTENT_UNAVAILABLE","message":"The native file reader is unavailable."}}"#
                .as_slice()
        );
    }

    #[tokio::test]
    async fn link_existing_post_mirrors_retained_route_contract() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = attachment_link_router(vec![target(
            "acme.example.test",
            Arc::new(Probe {
                seen: seen.clone(),
                broken: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let path = "/api/v1/holdings/acme/attachment-sets/set-1/links";
        let valid_body = r#"{"sourceLinkId":"link-src-1","caption":"cover"}"#;
        let post = |path: &str, host: &str, body: &str| {
            format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            )
        };
        let (status, headers, body) = http(addr, post(path, "acme.example.test", valid_body)).await;
        assert_eq!(status, 201);
        assert!(headers.contains("cache-control: private, no-store"));
        assert!(headers.contains("referrer-policy: no-referrer"));
        assert!(headers.contains("x-content-type-options: nosniff"));
        // Exact-body pin: byte equality with the canonical {data, context}
        // envelope serialization.
        assert_eq!(
            body,
            serde_json::to_string(&serde_json::json!({"data": {"attachmentLinkId": "link-1", "sourceId": "att-1"}, "context": {"holdingSlug": "acme"}}))
                .unwrap()
                .into_bytes()
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["link|acme.example.test|acme|set-1|link-src-1|cover|command-key-1"]
        );
        const ORIGIN_FORBIDDEN: &str =
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
        const COMMAND_KEY_REQUIRED: &str = r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"A valid Idempotency-Key is required."}}"#;
        const LINK_VALIDATION_FAILED: &str =
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Invalid source link."}}"#;
        const REQUEST_INVALID: &str = r#"{"error":{"code":"ATTACHMENT_REQUEST_INVALID","message":"Review the file request."}}"#;
        const NOT_FOUND: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        for (raw, expected, expected_body) in [
            (
                post(path, "acme.example.test", valid_body).replace(
                    "Origin: https://acme.example.test",
                    "Origin: https://evil.example.test",
                ),
                403,
                ORIGIN_FORBIDDEN,
            ),
            (
                post(path, "acme.example.test", valid_body)
                    .replace("Idempotency-Key: command-key-1\r\n", ""),
                422,
                COMMAND_KEY_REQUIRED,
            ),
            // Retained order: a missing key wins over an invalid body.
            (
                post(path, "acme.example.test", r#"{"sourceLinkId":""}"#)
                    .replace("Idempotency-Key: command-key-1\r\n", ""),
                422,
                COMMAND_KEY_REQUIRED,
            ),
            (
                post(
                    path,
                    "acme.example.test",
                    r#"{"sourceLinkId":"link-src-1","extra":1}"#,
                ),
                422,
                LINK_VALIDATION_FAILED,
            ),
            (
                post(path, "acme.example.test", r#"{"sourceLinkId":""}"#),
                422,
                LINK_VALIDATION_FAILED,
            ),
            (
                post(
                    path,
                    "acme.example.test",
                    r#"{"sourceLinkId":"link-src-1","caption":"x"}"#,
                )
                .replace("Content-Type: application/json\r\n", ""),
                422,
                REQUEST_INVALID,
            ),
            (
                post(&format!("{path}?x=1"), "acme.example.test", valid_body),
                422,
                REQUEST_INVALID,
            ),
            (
                post(path, "foreign.example.test", valid_body),
                404,
                NOT_FOUND,
            ),
            (
                format!(
                    "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n"
                ),
                405,
                "",
            ),
        ] {
            let (status, _, body) = http(addr, raw).await;
            assert_eq!(status, expected);
            assert_eq!(body, expected_body.as_bytes());
        }
        assert_eq!(seen.lock().unwrap().len(), 1);
        // No router set-id shape gate: an over-long set id reaches the
        // backend, which owns the 404 ATTACHMENT_SET_NOT_FOUND lookup.
        let long_set_id = "s".repeat(200);
        let long_path = format!("/api/v1/holdings/acme/attachment-sets/{long_set_id}/links");
        let (status, _, _) = http(addr, post(&long_path, "acme.example.test", valid_body)).await;
        assert_eq!(status, 201);
        assert_eq!(
            seen.lock().unwrap().last().unwrap(),
            &format!("link|acme.example.test|acme|{long_set_id}|link-src-1|cover|command-key-1")
        );
    }

    #[tokio::test]
    async fn link_existing_default_backend_stays_unavailable() {
        let router =
            attachment_link_router(vec![target("acme.example.test", Arc::new(DefaultBackend))])
                .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let body = r#"{"sourceLinkId":"link-src-1"}"#;
        let (status, _, bytes) = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/attachment-sets/set-1/links HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            bytes,
            br#"{"error":{"code":"ATTACHMENT_CONTENT_UNAVAILABLE","message":"The native file reader is unavailable."}}"#
                .as_slice()
        );
    }

    #[tokio::test]
    async fn generic_shared_content_mirrors_retained_generic_route() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = pms_record_bind_router(vec![target(
            "acme.example.test",
            Arc::new(Probe {
                seen: seen.clone(),
                broken: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let path = |id: &str, query: &str| {
            format!("/api/v1/holdings/acme/attachment-links/{id}/shared-generic-content{query}")
        };
        let request = |method, path: String, host, extra: &str| {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nRange: bytes=1-2\r\n{extra}Connection: close\r\n\r\n"
            )
        };
        // Retained generic route: exact bytes, media type, disposition
        // (preview- prefixed only on the preview variant), private
        // no-store, nosniff, accept-ranges none, inline-only CSP, and no
        // checksum/referrer leaks. Generic has no media allowlist:
        // text/csv originals are served as-is.
        for (query, variant, media_type, body, disposition) in [
            (
                "?variant=original",
                "original",
                "text/csv",
                b"name,amount\nfee,100\n".as_slice(),
                "attachment; filename*=utf-8''pr%c3%a9view%20(2).csv",
            ),
            (
                "?variant=preview",
                "preview",
                "image/webp",
                PREVIEW,
                "inline; filename*=utf-8''preview-pr%c3%a9view%20(2).csv",
            ),
        ] {
            let (status, headers, bytes) = http(
                addr,
                request("GET", path("generic-link", query), "acme.example.test", ""),
            )
            .await;
            assert_eq!(status, 200, "{query}");
            assert_eq!(bytes, body);
            assert!(headers.contains(&format!("content-type: {media_type}")));
            assert!(headers.contains(&format!("content-disposition: {disposition}")));
            assert!(headers.contains("cache-control: private, no-store"));
            assert!(headers.contains("x-content-type-options: nosniff"));
            assert!(headers.contains("accept-ranges: none"));
            assert_eq!(
                headers.contains("content-security-policy: sandbox; default-src 'none'"),
                variant == "preview",
            );
            assert!(!headers.contains("x-erpx-checksum-sha256"));
            assert!(!headers.contains("referrer-policy"));
        }

        for (id, query, host, extra, expected, expected_body) in [
            ("generic-quarantined", "", "acme.example.test", "", 423, br#"{"error":{"code":"ATTACHMENT_NOT_AVAILABLE","message":"The file is still quarantined or was rejected."}}"#.as_slice()),
            ("generic-missing-store", "", "acme.example.test", "", 503, br#"{"error":{"code":"FILE_UNAVAILABLE","message":"The private file is temporarily unavailable."}}"#.as_slice()),
            ("generic-preview-missing", "?variant=preview", "acme.example.test", "", 404, br#"{"error":{"code":"ATTACHMENT_PREVIEW_NOT_FOUND","message":"A safe preview is not available."}}"#.as_slice()),
            ("generic-corrupt", "", "acme.example.test", "", 503, br#"{"error":{"code":"ATTACHMENT_CONTENT_UNAVAILABLE","message":"The native file reader is unavailable."}}"#.as_slice()),
            ("other-owner", "", "acme.example.test", "", 204, b"".as_slice()),
            ("generic-link", "?variant=thumb", "acme.example.test", "", 422, br#"{"error":{"code":"ATTACHMENT_REQUEST_INVALID","message":"Review the file request."}}"#.as_slice()),
            ("generic-link", "", "foreign.example.test", "", 404, br#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.as_slice()),
            ("generic-link", "", "acme.example.test", "X-ERPX-API-Transport: public\r\n", 404, br#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.as_slice()),
        ] {
            let (status, headers, body) =
                http(addr, request("GET", path(id, query), host, extra)).await;
            assert_eq!(status, expected, "{id}{query}");
            assert_eq!(body, expected_body, "{id}{query}");
            if expected == 204 {
                assert!(headers.contains("cache-control: private, no-store"));
            }
        }
        let (status, _, _) = http(
            addr,
            request("HEAD", path("generic-link", ""), "acme.example.test", ""),
        )
        .await;
        assert_eq!(status, 405);
        assert_eq!(
            seen.lock().unwrap()[..2],
            [
                "generic|acme.example.test|acme|generic-link|original",
                "generic|acme.example.test|acme|generic-link|preview",
            ],
        );
        server.abort();
    }

    #[tokio::test]
    async fn generic_shared_content_default_backend_keeps_fallback_signal() {
        // No composition Generic authority mounted: the trait default
        // claims no link (204) and serves no bytes, preserving the
        // dispatcher's existing fallback instead of inventing authority.
        let router =
            pms_record_bind_router(vec![target("acme.example.test", Arc::new(DefaultBackend))])
                .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let (status, headers, body) = http(
            addr,
            get(
                "/api/v1/holdings/acme/attachment-links/link-1/shared-generic-content?variant=original",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 204);
        assert!(body.is_empty());
        assert!(headers.contains("cache-control: private, no-store"));
    }

    fn put_upload(path: &str, host: &str, origin: Option<&str>, body: &[u8]) -> String {
        let origin = origin
            .map(|value| format!("Origin: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "PUT {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nContent-Type: text/csv\r\nContent-Length: {}\r\n{origin}Connection: close\r\n\r\n{}",
            body.len(),
            std::str::from_utf8(body).unwrap(),
        )
    }

    #[tokio::test]
    async fn upload_route_shapes_stage1_replies_and_errors() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = attachment_upload_router(vec![target(
            "acme.example.test",
            Arc::new(Probe {
                seen: seen.clone(),
                broken: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let path = |id: &str| format!("/api/v1/holdings/acme/uploads/{id}/content");
        let origin = Some("https://acme.example.test");
        let csv = b"a,b\n1,2\n";

        // Non-compatibility completion: 202 with the retained payload.
        let (status, headers, body) = http(
            addr,
            put_upload(&path("up-1"), "acme.example.test", origin, csv),
        )
        .await;
        assert_eq!(status, 202);
        assert!(headers.contains("cache-control: private, no-store"));
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            serde_json::json!({
                "data": {
                    "uploadIntentId": "up-1",
                    "attachmentLinkId": "link-1",
                    "sourceId": "attachment-up-1",
                    "state": "quarantined",
                    "status": "scan_pending",
                },
                "context": {"holdingSlug": "acme"},
            })
        );
        assert_eq!(
            seen.lock().unwrap()[0],
            "upload|acme.example.test|acme|up-1|text/csv|8|8"
        );

        // Transport refusals before the backend: foreign origin, unknown
        // Holding target, malformed id shape and a query string.
        for (raw, expected, expected_body) in [
            (
                put_upload(&path("up-1"), "acme.example.test", Some("https://evil.example.test"), csv),
                403,
                br#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#.as_slice(),
            ),
            (
                put_upload(&path("up-1"), "foreign.example.test", origin, csv),
                404,
                br#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.as_slice(),
            ),
            (
                put_upload(&path(&"u".repeat(201)), "acme.example.test", origin, csv),
                404,
                br#"{"error":{"code":"UPLOAD_NOT_FOUND","message":"Upload intent was not migrated to an authorized attachment set."}}"#.as_slice(),
            ),
            (
                put_upload(&format!("{}?x=1", path("up-1")), "acme.example.test", origin, csv),
                422,
                br#"{"error":{"code":"ATTACHMENT_REQUEST_INVALID","message":"Review the file request."}}"#.as_slice(),
            ),
        ] {
            let (status, _, body) = http(addr, raw).await;
            assert_eq!(status, expected);
            assert_eq!(body, expected_body);
        }

        // Backend refusals keep their wire statuses: 423 scan gate, 507
        // storage full, 404 expired reservation, 409 compatibility drift.
        for (id, expected, expected_body) in [
            ("up-scan", 423, br#"{"error":{"code":"ATTACHMENT_NOT_AVAILABLE","message":"The file did not pass security scanning."}}"#.as_slice()),
            ("up-full", 507, br#"{"error":{"code":"UPLOAD_STORAGE_FULL","message":"File storage is temporarily full. Your draft is saved; try the upload again later."}}"#.as_slice()),
            ("up-missing", 404, br#"{"error":{"code":"UPLOAD_NOT_FOUND","message":"Upload intent not found or expired."}}"#.as_slice()),
            ("up-compat", 409, br#"{"error":{"code":"ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED","message":"This legacy upload no longer matches an approved domain binding context."}}"#.as_slice()),
        ] {
            let (status, _, body) =
                http(addr, put_upload(&path(id), "acme.example.test", origin, csv)).await;
            assert_eq!(status, expected, "{id}");
            assert_eq!(body, expected_body, "{id}");
        }

        // The upload route is PUT-only.
        let (status, _, _) = http(addr, get(&path("up-1"), "acme.example.test")).await;
        assert_eq!(status, 405);
        server.abort();
    }

    #[tokio::test]
    async fn upload_route_default_backend_fails_closed() {
        // No composition execution mounted behind the seam: the trait
        // default refuses with 503 and stores nothing, so the retained TS
        // handler stays authoritative instead of a half-native complete.
        let router =
            attachment_upload_router(vec![target("acme.example.test", Arc::new(DefaultBackend))])
                .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let (status, _, body) = http(
            addr,
            put_upload(
                "/api/v1/holdings/acme/uploads/up-1/content",
                "acme.example.test",
                Some("https://acme.example.test"),
                b"a,b\n1,2\n",
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            serde_json::json!({"error": {"code": "ATTACHMENT_CONTENT_UNAVAILABLE", "message": "The native file reader is unavailable."}})
        );
    }

    #[tokio::test]
    async fn bare_upload_post_mirrors_retained_route_contract() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = attachment_bare_upload_router(vec![target(
            "acme.example.test",
            Arc::new(Probe {
                seen: seen.clone(),
                broken: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let path = "/api/v1/holdings/acme/uploads";
        let valid_body = r#"{"ownerType":"expense_claim","ownerId":"claim-1","purpose":"receipt","filename":"receipt.pdf","mediaType":"application/pdf","bytes":2048,"expectedVersion":3}"#;
        let post = |path: &str, host: &str, body: &str| {
            format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            )
        };
        let (status, headers, body) = http(addr, post(path, "acme.example.test", valid_body)).await;
        assert_eq!(status, 201);
        assert!(headers.contains("cache-control: private, no-store"));
        assert!(headers.contains("referrer-policy: no-referrer"));
        assert!(headers.contains("x-content-type-options: nosniff"));
        assert_eq!(
            body,
            serde_json::to_string(&serde_json::json!({"data": {"id": "up-intent-1", "uploadIntentId": "up-intent-1", "attachmentSetId": "set-1", "expectedTargetVersion": 3}, "context": {"holdingSlug": "acme"}}))
                .unwrap()
                .into_bytes()
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "bare|acme.example.test|acme|expense_claim|claim-1|receipt|receipt.pdf|application/pdf|2048|3|command-key-1"
            ]
        );
        // Absent expectedVersion reaches the backend as None; resolution
        // against the authorized target version is a backend duty.
        let no_version = valid_body.replace(r#","expectedVersion":3"#, "");
        let (status, _, _) = http(addr, post(path, "acme.example.test", &no_version)).await;
        assert_eq!(status, 201);
        assert_eq!(
            seen.lock().unwrap().last().unwrap(),
            "bare|acme.example.test|acme|expense_claim|claim-1|receipt|receipt.pdf|application/pdf|2048|-|command-key-1"
        );
        const ORIGIN_FORBIDDEN: &str =
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
        const COMMAND_KEY_REQUIRED: &str = r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"A valid Idempotency-Key is required."}}"#;
        const UPLOAD_VALIDATION_FAILED: &str =
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Invalid upload."}}"#;
        const REQUEST_INVALID: &str = r#"{"error":{"code":"ATTACHMENT_REQUEST_INVALID","message":"Review the file request."}}"#;
        const NOT_FOUND: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        for (raw, expected, expected_body) in [
            (
                post(path, "acme.example.test", valid_body).replace(
                    "Origin: https://acme.example.test",
                    "Origin: https://evil.example.test",
                ),
                403,
                ORIGIN_FORBIDDEN,
            ),
            // Retained order: the schema is proven before the key, so a
            // bad ownerType wins over a missing key.
            (
                post(
                    path,
                    "acme.example.test",
                    &valid_body.replace("expense_claim", "bogus"),
                )
                .replace("Idempotency-Key: command-key-1\r\n", ""),
                422,
                UPLOAD_VALIDATION_FAILED,
            ),
            (
                post(path, "acme.example.test", valid_body)
                    .replace("Idempotency-Key: command-key-1\r\n", ""),
                422,
                COMMAND_KEY_REQUIRED,
            ),
            (
                post(
                    path,
                    "acme.example.test",
                    &valid_body
                        .replace("image/gif", "application/pdf")
                        .replace("application/pdf", "image/gif"),
                ),
                422,
                UPLOAD_VALIDATION_FAILED,
            ),
            (
                post(
                    path,
                    "acme.example.test",
                    &valid_body.replace(":2048,", ":0,"),
                ),
                422,
                UPLOAD_VALIDATION_FAILED,
            ),
            (
                post(
                    path,
                    "acme.example.test",
                    &valid_body.replace(":2048,", ":10485761,"),
                ),
                422,
                UPLOAD_VALIDATION_FAILED,
            ),
            (
                post(
                    path,
                    "acme.example.test",
                    &valid_body.replace("\"ownerType\"", "\"extra\":1,\"ownerType\""),
                ),
                422,
                UPLOAD_VALIDATION_FAILED,
            ),
            (
                post(path, "acme.example.test", &valid_body.replace(":3}", ":0}")),
                422,
                UPLOAD_VALIDATION_FAILED,
            ),
            (
                post(path, "acme.example.test", valid_body)
                    .replace("Content-Type: application/json\r\n", ""),
                422,
                REQUEST_INVALID,
            ),
            (
                post(&format!("{path}?x=1"), "acme.example.test", valid_body),
                422,
                REQUEST_INVALID,
            ),
            (
                post(path, "foreign.example.test", valid_body),
                404,
                NOT_FOUND,
            ),
            (
                format!(
                    "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n"
                ),
                405,
                "",
            ),
        ] {
            let (status, _, body) = http(addr, raw).await;
            assert_eq!(status, expected);
            assert_eq!(body, expected_body.as_bytes());
        }
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn bare_upload_default_backend_fails_closed() {
        let router = attachment_bare_upload_router(vec![target(
            "acme.example.test",
            Arc::new(DefaultBackend),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let body = r#"{"ownerType":"staff_task","ownerId":"task-1","purpose":"evidence","filename":"photo.png","mediaType":"image/png","bytes":4096}"#;
        let (status, _, bytes) = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/uploads HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            bytes,
            br#"{"error":{"code":"ATTACHMENT_CONTENT_UNAVAILABLE","message":"The native file reader is unavailable."}}"#
                .as_slice()
        );
    }

    #[tokio::test]
    async fn reserve_file_post_mirrors_retained_route_contract() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = attachment_reserve_file_router(vec![target(
            "acme.example.test",
            Arc::new(Probe {
                seen: seen.clone(),
                broken: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let path = "/api/v1/holdings/acme/attachment-sets/set-1/files";
        let valid_body = r#"{"filename":"photo.png","mediaType":"image/png","bytes":4096,"caption":"front","supersedesLinkId":"link-old"}"#;
        let post = |path: &str, host: &str, body: &str| {
            format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            )
        };
        let (status, headers, body) = http(addr, post(path, "acme.example.test", valid_body)).await;
        assert_eq!(status, 201);
        assert!(headers.contains("cache-control: private, no-store"));
        assert_eq!(
            body,
            serde_json::to_string(&serde_json::json!({"data": {"uploadIntentId": "up-1", "attachmentLinkId": "link-1"}, "context": {"holdingSlug": "acme"}}))
                .unwrap()
                .into_bytes()
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "reserve|acme.example.test|acme|set-1|photo.png|image/png|4096|front|link-old|command-key-1"
            ]
        );
        const ORIGIN_FORBIDDEN: &str =
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
        const COMMAND_KEY_REQUIRED: &str = r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"A valid Idempotency-Key is required."}}"#;
        const RESERVE_VALIDATION_FAILED: &str =
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Invalid file reservation."}}"#;
        const REQUEST_INVALID: &str = r#"{"error":{"code":"ATTACHMENT_REQUEST_INVALID","message":"Review the file request."}}"#;
        const NOT_FOUND: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        for (raw, expected, expected_body) in [
            (
                post(path, "acme.example.test", valid_body).replace(
                    "Origin: https://acme.example.test",
                    "Origin: https://evil.example.test",
                ),
                403,
                ORIGIN_FORBIDDEN,
            ),
            (
                post(path, "acme.example.test", valid_body)
                    .replace("Idempotency-Key: command-key-1\r\n", ""),
                422,
                COMMAND_KEY_REQUIRED,
            ),
            // Retained order: a missing key wins over an invalid body.
            (
                post(
                    path,
                    "acme.example.test",
                    r#"{"filename":"","mediaType":"image/png","bytes":4096}"#,
                )
                .replace("Idempotency-Key: command-key-1\r\n", ""),
                422,
                COMMAND_KEY_REQUIRED,
            ),
            (
                post(
                    path,
                    "acme.example.test",
                    &valid_body.replace(":4096", ":0"),
                ),
                422,
                RESERVE_VALIDATION_FAILED,
            ),
            (
                post(
                    path,
                    "acme.example.test",
                    &valid_body.replace("\"filename\"", "\"extra\":1,\"filename\""),
                ),
                422,
                RESERVE_VALIDATION_FAILED,
            ),
            (
                post(path, "acme.example.test", valid_body)
                    .replace("Content-Type: application/json\r\n", ""),
                422,
                REQUEST_INVALID,
            ),
            (
                post(&format!("{path}?x=1"), "acme.example.test", valid_body),
                422,
                REQUEST_INVALID,
            ),
            (
                format!(
                    "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{{}}",
                    RESERVE_BODY_LIMIT + 1,
                ),
                413,
                r#"{"error":{"code":"JSON_BODY_LIMIT","message":"The request body is too large."}}"#,
            ),
            (
                post(path, "foreign.example.test", valid_body),
                404,
                NOT_FOUND,
            ),
            (
                format!(
                    "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n"
                ),
                405,
                "",
            ),
        ] {
            let (status, _, body) = http(addr, raw).await;
            assert_eq!(status, expected);
            assert_eq!(body, expected_body.as_bytes());
        }
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn reserve_file_default_backend_fails_closed() {
        let router = attachment_reserve_file_router(vec![target(
            "acme.example.test",
            Arc::new(DefaultBackend),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let body = r#"{"filename":"photo.png","mediaType":"image/png","bytes":4096}"#;
        let (status, _, bytes) = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/attachment-sets/set-1/files HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            bytes,
            br#"{"error":{"code":"ATTACHMENT_CONTENT_UNAVAILABLE","message":"The native file reader is unavailable."}}"#
                .as_slice()
        );
    }

    #[tokio::test]
    async fn generic_bind_post_mirrors_retained_route_contract() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = attachment_generic_bind_router(vec![target(
            "acme.example.test",
            Arc::new(Probe {
                seen: seen.clone(),
                broken: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let path = "/api/v1/holdings/acme/attachment-sets/set-1/bind";
        let valid_body = r#"{"expectedTargetVersion":3}"#;
        let post = |path: &str, host: &str, body: &str| {
            format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            )
        };
        let (status, headers, body) = http(addr, post(path, "acme.example.test", valid_body)).await;
        assert_eq!(status, 200);
        assert!(headers.contains("cache-control: private, no-store"));
        assert_eq!(
            body,
            serde_json::to_string(&serde_json::json!({"data": {"setId": "set-1", "version": 4}, "context": {"holdingSlug": "acme"}}))
                .unwrap()
                .into_bytes()
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["bind|acme.example.test|acme|set-1|3|command-key-1"]
        );
        const ORIGIN_FORBIDDEN: &str =
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
        const COMMAND_KEY_REQUIRED: &str = r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"A valid Idempotency-Key is required."}}"#;
        const BIND_VALIDATION_FAILED: &str =
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Invalid record document bind."}}"#;
        const REQUEST_INVALID: &str = r#"{"error":{"code":"ATTACHMENT_REQUEST_INVALID","message":"Review the file request."}}"#;
        const NOT_FOUND: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        for (raw, expected, expected_body) in [
            (
                post(path, "acme.example.test", valid_body).replace(
                    "Origin: https://acme.example.test",
                    "Origin: https://evil.example.test",
                ),
                403,
                ORIGIN_FORBIDDEN,
            ),
            (
                post(path, "acme.example.test", valid_body)
                    .replace("Idempotency-Key: command-key-1\r\n", ""),
                422,
                COMMAND_KEY_REQUIRED,
            ),
            (
                post(path, "acme.example.test", r#"{"expectedTargetVersion":0}"#),
                422,
                BIND_VALIDATION_FAILED,
            ),
            (
                post(
                    path,
                    "acme.example.test",
                    r#"{"expectedTargetVersion":3,"extra":1}"#,
                ),
                422,
                BIND_VALIDATION_FAILED,
            ),
            (
                post(path, "acme.example.test", valid_body)
                    .replace("Content-Type: application/json\r\n", ""),
                422,
                REQUEST_INVALID,
            ),
            (
                post(&format!("{path}?x=1"), "acme.example.test", valid_body),
                422,
                REQUEST_INVALID,
            ),
            (
                post(path, "foreign.example.test", valid_body),
                404,
                NOT_FOUND,
            ),
            (
                format!(
                    "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nConnection: close\r\n\r\n"
                ),
                405,
                "",
            ),
        ] {
            let (status, _, body) = http(addr, raw).await;
            assert_eq!(status, expected);
            assert_eq!(body, expected_body.as_bytes());
        }
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn generic_bind_default_backend_fails_closed() {
        let router = attachment_generic_bind_router(vec![target(
            "acme.example.test",
            Arc::new(DefaultBackend),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let body = r#"{"expectedTargetVersion":3}"#;
        let (status, _, bytes) = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/attachment-sets/set-1/bind HTTP/1.1\r\nHost: acme.example.test\r\nCookie: erpx=session\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: command-key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            bytes,
            br#"{"error":{"code":"ATTACHMENT_CONTENT_UNAVAILABLE","message":"The native file reader is unavailable."}}"#
                .as_slice()
        );
    }

    #[tokio::test]
    async fn set_upload_route_shapes_replies_and_errors() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = attachment_set_upload_router(vec![target(
            "acme.example.test",
            Arc::new(Probe {
                seen: seen.clone(),
                broken: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let path =
            |id: &str| format!("/api/v1/holdings/acme/attachment-sets/set-1/uploads/{id}/content");
        let origin = Some("https://acme.example.test");
        let csv = b"a,b\n1,2\n";
        let (status, headers, body) = http(
            addr,
            put_upload(&path("up-1"), "acme.example.test", origin, csv),
        )
        .await;
        assert_eq!(status, 202);
        assert!(headers.contains("cache-control: private, no-store"));
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            serde_json::json!({
                "data": {
                    "uploadIntentId": "up-1",
                    "attachmentLinkId": "link-1",
                    "sourceId": "attachment-up-1",
                    "state": "quarantined",
                    "status": "scan_pending",
                },
                "context": {"holdingSlug": "acme"},
            })
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["setupload|acme.example.test|acme|set-1|up-1|text/csv|8|8"]
        );
        for (raw, expected, expected_body) in [
            (
                put_upload(&path("up-1"), "acme.example.test", Some("https://evil.example.test"), csv),
                403,
                br#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#.as_slice(),
            ),
            (
                put_upload(&path("up-1"), "foreign.example.test", origin, csv),
                404,
                br#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.as_slice(),
            ),
            (
                put_upload(&path(&"u".repeat(201)), "acme.example.test", origin, csv),
                404,
                br#"{"error":{"code":"ATTACHMENT_UPLOAD_NOT_FOUND","message":"Upload intent not found."}}"#.as_slice(),
            ),
            (
                put_upload(&format!("{}?x=1", path("up-1")), "acme.example.test", origin, csv),
                422,
                br#"{"error":{"code":"ATTACHMENT_REQUEST_INVALID","message":"Review the file request."}}"#.as_slice(),
            ),
        ] {
            let (status, _, body) = http(addr, raw).await;
            assert_eq!(status, expected);
            assert_eq!(body, expected_body);
        }
        let (status, _, _) = http(addr, get(&path("up-1"), "acme.example.test")).await;
        assert_eq!(status, 405);
        server.abort();
    }

    #[tokio::test]
    async fn set_upload_default_backend_fails_closed() {
        let router = attachment_set_upload_router(vec![target(
            "acme.example.test",
            Arc::new(DefaultBackend),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _server = tokio::spawn(async move { serve(listener, router).await.unwrap() });
        let (status, _, body) = http(
            addr,
            put_upload(
                "/api/v1/holdings/acme/attachment-sets/set-1/uploads/up-1/content",
                "acme.example.test",
                Some("https://acme.example.test"),
                b"a,b\n1,2\n",
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            serde_json::json!({"error": {"code": "ATTACHMENT_CONTENT_UNAVAILABLE", "message": "The native file reader is unavailable."}})
        );
    }
}
