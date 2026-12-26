//! R3 native writes: `POST|DELETE /api/v1/holdings/{holding_slug}/profiles/me/media/{kind}`.
//!
//! Owner module mounted by composition patch 002 (N491) beside the read
//! router in `native_r3_profile_media`, reusing the same per-Holding
//! `ProfileMediaTarget` + row/file stores and `ProfileMediaAuthority`.
//! Transport repeats the TS route gates in order (target, Origin, kind,
//! session context), then the retained application flow from
//! `organization/server/src/application/profile-media-command.ts`: bounded
//! metadata, exact-size body read, byte sniff (`detected_attachment_media_type`),
//! replay, malware scan, sanitized preview, put-if-absent object store, and
//! the Organization catalogue commit (version guard + owner statement +
//! `command.receipt` ledger) implemented by `PgProfileMediaRowStore`.
//! Stored-object cleanup mirrors TS: remove after a failed commit, and
//! remove after a successful removal commit.

use std::{
    collections::BTreeMap,
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::{Body, to_bytes},
    header,
    routing::post,
    serde_json,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, FailureKind, RecordId, TimestampMillis,
};
use futures_util::StreamExt;
use sha2::{Digest, Sha256};

use crate::adapters::clamav::{ClamAvConfig, ClamAvScanner};
use crate::adapters::native_r3_profile_media::{
    MediaKind, ProfileMediaAuthority, ProfileMediaFileStore, ProfileMediaRowStore,
    ProfileMediaTarget, ProfileMediaWriteActor, valid_slug,
};
use crate::domain::malware_scan::MalwareVerdict;
use crate::domain::media_signature::detected_attachment_media_type;

pub type ProfileMediaStores = (Arc<dyn ProfileMediaRowStore>, Arc<dyn ProfileMediaFileStore>);
pub type ProfileMediaTargetEntry = (
    ProfileMediaTarget,
    Arc<dyn ProfileMediaRowStore>,
    Arc<dyn ProfileMediaFileStore>,
);

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const PROFILE_VERSION: HeaderName = HeaderName::from_static("x-profile-version");
const IDEMPOTENCY_KEY: HeaderName = HeaderName::from_static("idempotency-key");

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn not_found_kind() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PROFILE_MEDIA_NOT_FOUND",
        "Unknown profile image.",
    )
}

fn media_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PROFILE_MEDIA_NOT_FOUND",
        "Profile image unavailable.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn scanner_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROFILE_SCANNER_UNAVAILABLE",
        "Image scanning is temporarily unavailable.",
    )
}

fn storage_failed() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROFILE_IMAGE_STORAGE",
        "Unable to store the image.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROFILE_MEDIA_UNAVAILABLE",
        "Profile image temporarily unavailable.",
    )
}

fn upload_size_body() -> BusinessError {
    invalid(
        "UPLOAD_SIZE",
        "The uploaded bytes do not match Content-Length.",
    )
}

fn now_millis() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(0)
}

// domain: retained metadata validation (organization domain) ----------------

/// TS `profileUploadMetadata`: declared JPEG/PNG/WebP only, avatar ≤2MB /
/// cover ≤5MB from `Content-Length`, `x-profile-version` ≥0, command key
/// `[A-Za-z0-9:_.-]{8,180}`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UploadMeta {
    pub media_type: String,
    pub size: usize,
    pub expected_version: i64,
    pub command_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemovalMeta {
    pub version: i64,
    pub command_id: String,
}

fn valid_command_key(value: &str) -> bool {
    (8..=180).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

fn command_key(raw: Option<&str>) -> Result<String, BusinessError> {
    let key = raw.unwrap_or("");
    if !valid_command_key(key) {
        return Err(invalid(
            "COMMAND_KEY_REQUIRED",
            "A valid Idempotency-Key is required.",
        ));
    }
    Ok(key.to_owned())
}

/// TS `Number(header)` + `Number.isSafeInteger` gate (organization domain
/// `profile-media-command.ts`): a missing or blank header is `0`, decimal,
/// fraction, exponent and `0x`/`0o`/`0b` forms parse as JS numbers, and only
/// finite safe integers (`|v| <= 2^53 - 1`) pass. Returns `None` exactly
/// where the TS `Number.isSafeInteger(...)` check fails.
fn js_number(raw: Option<&str>) -> Option<i64> {
    let text = raw.unwrap_or("").trim();
    if text.is_empty() {
        return Some(0);
    }
    let value = if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        i64::try_from(u64::from_str_radix(hex, 16).ok()?).ok()?
    } else if let Some(oct) = text.strip_prefix("0o").or_else(|| text.strip_prefix("0O")) {
        i64::try_from(u64::from_str_radix(oct, 8).ok()?).ok()?
    } else if let Some(bin) = text.strip_prefix("0b").or_else(|| text.strip_prefix("0B")) {
        i64::try_from(u64::from_str_radix(bin, 2).ok()?).ok()?
    } else {
        // JS accepts "Infinity" spellings only; Rust also parses "inf"/"NaN",
        // but the finite safe-integer gate below rejects every non-finite or
        // non-integral result, matching `Number.isSafeInteger` there.
        let parsed: f64 = text.parse().ok()?;
        if !parsed.is_finite() || parsed.fract() != 0.0 {
            return None;
        }
        if parsed.abs() > 9_007_199_254_740_991.0 {
            return None;
        }
        parsed as i64
    };
    if value.unsigned_abs() > 9_007_199_254_740_991 {
        return None;
    }
    Some(value)
}

pub fn upload_metadata(
    kind: MediaKind,
    content_type: Option<&str>,
    content_length: Option<&str>,
    version: Option<&str>,
    command_id: Option<&str>,
) -> Result<UploadMeta, BusinessError> {
    let media_type = content_type
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    if !matches!(
        media_type.as_str(),
        "image/jpeg" | "image/png" | "image/webp"
    ) {
        return Err(invalid(
            "PROFILE_IMAGE_TYPE",
            "Choose a JPEG, PNG or WebP image.",
        ));
    }
    let max = match kind {
        MediaKind::Avatar => 2 * 1024 * 1024,
        MediaKind::Cover => 5 * 1024 * 1024,
    };
    let size = js_number(content_length).filter(|value| *value >= 1 && *value <= max as i64);
    let Some(size) = size else {
        return Err(invalid(
            "PROFILE_IMAGE_SIZE",
            match kind {
                MediaKind::Avatar => "Avatar must be 2 MB or smaller.",
                MediaKind::Cover => "Cover must be 5 MB or smaller.",
            },
        ));
    };
    let expected_version = js_number(version).filter(|value| *value >= 0);
    let Some(expected_version) = expected_version else {
        return Err(invalid(
            "PROFILE_VERSION_REQUIRED",
            "Refresh your profile before uploading.",
        ));
    };
    Ok(UploadMeta {
        media_type,
        size: size as usize,
        expected_version,
        command_id: command_key(command_id)?,
    })
}

/// TS `profileRemovalMetadata`: `x-profile-version` ≥1 plus the same key.
pub fn removal_metadata(
    version: Option<&str>,
    command_id: Option<&str>,
) -> Result<RemovalMeta, BusinessError> {
    let version = js_number(version).filter(|value| *value >= 1);
    let Some(version) = version else {
        return Err(invalid(
            "PROFILE_VERSION_REQUIRED",
            "Refresh your profile before removing an image.",
        ));
    };
    Ok(RemovalMeta {
        version,
        command_id: command_key(command_id)?,
    })
}

// application: image ports (scan + sanitized preview) ------------------------

pub type ImageFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// TS `scanAttachmentBytes` + `sanitizedAttachmentPreview` ports.
/// `scan` returning `Err` is the retained scanner-unavailable outcome;
/// `preview` returning `None` is the retained unable-to-process outcome.
pub trait ProfileMediaImagePorts: Send + Sync {
    fn scan<'a>(&'a self, bytes: &'a [u8]) -> ImageFuture<'a, bool>;
    fn preview<'a>(
        &'a self,
        bytes: &'a [u8],
        declared: &'a str,
        checksum_sha256: &'a str,
    ) -> ImageFuture<'a, Option<(Vec<u8>, String)>>;
}

struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(now_millis())
    }
}

fn bounded_timeout_ms(raw: Option<String>, fallback: u64, max: u64) -> u64 {
    raw.and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value >= 25 && *value <= max)
        .unwrap_or(fallback)
}

fn scanner_from_env() -> Option<ClamAvScanner> {
    let configured = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let socket = PathBuf::from(configured("ERPX_CLAMD_SOCKET")?);
    let database = PathBuf::from(configured("ERPX_CLAMAV_DATABASE_DIR")?);
    if !socket.is_absolute() || !database.is_absolute() {
        return None;
    }
    let max_definition_age_ms = configured("ERPX_CLAMAV_MAX_DEFINITION_AGE_MS")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value >= 60_000)
        .unwrap_or(24 * 60 * 60_000);
    ClamAvScanner::new(ClamAvConfig {
        socket,
        database_directory: database,
        maximum_definition_age: Duration::from_millis(max_definition_age_ms),
        command_timeout: Duration::from_millis(bounded_timeout_ms(
            configured("ERPX_CLAMD_COMMAND_TIMEOUT_MS"),
            5_000,
            5_000,
        )),
        scan_timeout: Duration::from_millis(bounded_timeout_ms(
            configured("ERPX_CLAMD_SCAN_TIMEOUT_MS"),
            30_000,
            30_000,
        )),
        concurrent_scans: 4,
    })
    .ok()
}

#[cfg(feature = "preview-provider")]
fn renderer_from_env() -> Option<crate::adapters::preview_process::BoundedPreviewRenderer> {
    use crate::adapters::preview_engine::PreviewToolConfiguration;
    let configured = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let binary = PathBuf::from(configured("ERPX_FILES_PREVIEW_BIN")?);
    if !binary.is_absolute() {
        return None;
    }
    let heif = configured("ERPX_HEIF_CONVERT")
        .unwrap_or_else(|| "/opt/homebrew/opt/libheif/bin/heif-convert".to_owned());
    let pdf =
        configured("ERPX_PDFTOPPM_BIN").unwrap_or_else(|| "/opt/homebrew/bin/pdftoppm".to_owned());
    let tools =
        PreviewToolConfiguration::new(std::path::Path::new(&heif), std::path::Path::new(&pdf))
            .ok()?;
    let private_root = std::env::temp_dir().join("erpx-profile-media-preview");
    crate::adapters::preview_process::BoundedPreviewRenderer::new(&binary, &private_root, tools)
        .ok()
}

/// Native scan/preview assembly from the same environment names the TS
/// adapters use. Construction failures degrade per-request to the retained
/// fail-closed codes (scan unavailable / unable to process) instead of
/// failing the mount; the router constructor never fails on this port.
pub struct NativeProfileMediaImagePorts {
    scanner: Option<ClamAvScanner>,
    #[cfg(feature = "preview-provider")]
    renderer: Option<crate::adapters::preview_process::BoundedPreviewRenderer>,
}

impl NativeProfileMediaImagePorts {
    pub fn from_env() -> Self {
        Self {
            scanner: scanner_from_env(),
            #[cfg(feature = "preview-provider")]
            renderer: renderer_from_env(),
        }
    }
}

impl ProfileMediaImagePorts for NativeProfileMediaImagePorts {
    fn scan<'a>(&'a self, bytes: &'a [u8]) -> ImageFuture<'a, bool> {
        Box::pin(async move {
            let Some(scanner) = &self.scanner else {
                return Err(scanner_unavailable());
            };
            let scanned = scanner.scan(bytes, &SystemClock).await?;
            Ok(matches!(scanned.verdict, MalwareVerdict::Clean))
        })
    }

    fn preview<'a>(
        &'a self,
        bytes: &'a [u8],
        declared: &'a str,
        checksum_sha256: &'a str,
    ) -> ImageFuture<'a, Option<(Vec<u8>, String)>> {
        #[cfg(feature = "preview-provider")]
        {
            use crate::application::preview::PreviewRenderer;
            use crate::domain::preview::{
                PreviewComputeBudget, PreviewInput, PreviewResult, PreviewSourceMedia,
            };
            let bytes = bytes.to_vec();
            let declared = declared.to_owned();
            let checksum_sha256 = checksum_sha256.to_owned();
            Box::pin(async move {
                let Some(renderer) = &self.renderer else {
                    return Ok(None);
                };
                let media = PreviewSourceMedia::try_from(declared.as_str())
                    .map_err(|_| invalid("PROFILE_IMAGE_TYPE", "Unable to process this image."))?;
                let input = PreviewInput::new(bytes, media, &checksum_sha256)
                    .map_err(|_| invalid("PROFILE_IMAGE_TYPE", "Unable to process this image."))?;
                let budget = PreviewComputeBudget::new(40_000)
                    .map_err(|_| invalid("PROFILE_IMAGE_TYPE", "Unable to process this image."))?;
                let rendered = renderer.render(input, budget).await;
                match rendered {
                    Ok(PreviewResult::Rendered(artifact)) => Ok(Some((
                        artifact.bytes().to_vec(),
                        artifact.media().as_mime().to_owned(),
                    ))),
                    Ok(PreviewResult::NoPreview) | Err(_) => Ok(None),
                }
            })
        }
        #[cfg(not(feature = "preview-provider"))]
        {
            let _ = (bytes, declared, checksum_sha256);
            Box::pin(async move { Ok(None) })
        }
    }
}

// application: retained upload/remove flow -----------------------------------

pub struct UploadCall {
    pub kind: MediaKind,
    pub meta: UploadMeta,
    pub body: Vec<u8>,
    pub object_id: String,
}

/// Full TS `upload` flow including the ready (active-member) gate.
pub async fn handle_upload(
    rows: &dyn ProfileMediaRowStore,
    files: &dyn ProfileMediaFileStore,
    ports: &dyn ProfileMediaImagePorts,
    actor: &ProfileMediaWriteActor,
    call: UploadCall,
) -> Result<i64, BusinessError> {
    rows.ready_write(actor).await?;
    // TS `readyUpload` also resolves the file store (`files.ready()`)
    // before any metadata or body handling; propagate its failure.
    files.ready().await?;
    upload_after_ready(rows, files, ports, actor, call).await
}

/// TS `upload` after `readyUpload`: sniff, replay, scan, preview, store,
/// commit with stored-object cleanup on commit failure.
pub async fn upload_after_ready(
    rows: &dyn ProfileMediaRowStore,
    files: &dyn ProfileMediaFileStore,
    ports: &dyn ProfileMediaImagePorts,
    actor: &ProfileMediaWriteActor,
    call: UploadCall,
) -> Result<i64, BusinessError> {
    let UploadCall {
        kind,
        meta,
        body,
        object_id,
    } = call;
    if body.len() != meta.size {
        return Err(upload_size_body());
    }
    if detected_attachment_media_type(&body, &meta.media_type) != Some(meta.media_type.as_str()) {
        return Err(invalid(
            "PROFILE_IMAGE_TYPE",
            "Image contents do not match its type.",
        ));
    }
    let digest = hex::encode(Sha256::digest(&body));
    if let Some(version) = rows
        .replay_upload(
            actor,
            &meta.command_id,
            kind,
            meta.expected_version,
            &digest,
        )
        .await?
    {
        return Ok(version);
    }
    let clean = ports.scan(&body).await.map_err(|_| scanner_unavailable())?;
    if !clean {
        return Err(invalid(
            "PROFILE_IMAGE_REJECTED",
            "This image did not pass security scanning.",
        ));
    }
    let preview = ports
        .preview(&body, &meta.media_type, &digest)
        .await
        .map_err(|_| invalid("PROFILE_IMAGE_TYPE", "Unable to process this image."))?
        .ok_or_else(|| invalid("PROFILE_IMAGE_TYPE", "Unable to process this image."))?;
    let object_key = format!(
        "{}/profiles/{}/{}/{}.webp",
        actor.holding_id,
        actor.user_id,
        kind.as_str(),
        object_id
    );
    let stored = files
        .put(&object_key, &preview.0, &preview.1, &digest)
        .await
        .map_err(|_| storage_failed())?;
    if !stored {
        return Err(storage_failed());
    }
    let next_version = meta.expected_version + 1;
    match rows
        .commit_upload(
            actor,
            &meta.command_id,
            kind,
            meta.expected_version,
            &digest,
            &object_key,
            &preview.1,
            next_version,
            now_millis(),
        )
        .await
    {
        Ok(version) => Ok(version),
        Err(error) => {
            let _ = files.remove(&object_key).await;
            Err(error)
        }
    }
}

/// Full TS `remove` flow including the ready (active-member) gate.
pub async fn handle_removal(
    rows: &dyn ProfileMediaRowStore,
    files: &dyn ProfileMediaFileStore,
    actor: &ProfileMediaWriteActor,
    kind: MediaKind,
    meta: RemovalMeta,
) -> Result<i64, BusinessError> {
    rows.ready_write(actor).await?;
    removal_after_ready(rows, files, actor, kind, meta).await
}

/// TS `remove` after `readyRemoval`: replay, image-at-version, commit, then
/// stored-object removal (errors swallowed exactly as TS `.catch`).
pub async fn removal_after_ready(
    rows: &dyn ProfileMediaRowStore,
    files: &dyn ProfileMediaFileStore,
    actor: &ProfileMediaWriteActor,
    kind: MediaKind,
    meta: RemovalMeta,
) -> Result<i64, BusinessError> {
    if let Some(version) = rows
        .replay_removal(actor, &meta.command_id, kind, meta.version)
        .await?
    {
        return Ok(version);
    }
    let object_key = rows
        .image_key_at_version(actor, kind, meta.version)
        .await?
        .filter(|key| !key.is_empty())
        .ok_or_else(media_unavailable)?;
    let next_version = meta.version + 1;
    let result = rows
        .commit_removal(
            actor,
            &meta.command_id,
            kind,
            meta.version,
            &object_key,
            next_version,
            now_millis(),
        )
        .await?;
    // TS `readyStoredRemoval` runs after the commit and its failure
    // propagates (the commit and its receipt already stand); only the
    // physical delete below is swallowed, exactly as TS `.catch` does.
    files.ready().await?;
    let _ = files.remove(&object_key).await;
    Ok(result)
}

// adapters: axum transport -----------------------------------------------------

struct WritesState {
    targets: BTreeMap<(String, String), ProfileMediaStores>,
    authority: Arc<dyn ProfileMediaAuthority>,
    ports: Arc<dyn ProfileMediaImagePorts>,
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

fn version_response(version: i64) -> Response {
    let mut response = (
        StatusCode::OK,
        Json(serde_json::json!({"data":{"version":version}})),
    )
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unavailable());
    }
    match first {
        Some(value) => value
            .to_str()
            .map(|value| Some(value.to_owned()))
            .map_err(|_| unavailable()),
        None => Ok(None),
    }
}

fn header_value(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

fn authority_json(
    context: &crate::adapters::native_r3_profile_media::ProfileMediaContext,
    user_id: &str,
    assignment_id: &str,
    headers: &HeaderMap,
) -> Result<String, BusinessError> {
    let mut fields = vec![
        ("companyId".to_owned(), serde_json::json!(context.company)),
        (
            "holdingId".to_owned(),
            serde_json::json!(context.holding_id),
        ),
        ("userId".to_owned(), serde_json::json!(user_id)),
        ("assignmentId".to_owned(), serde_json::json!(assignment_id)),
    ];
    for (key, name) in [
        ("revision", CONTEXT_REVISION),
        ("assignmentVersion", CONTEXT_ASSIGNMENT_VERSION),
    ] {
        if let Some(value) = header_value(headers, name)
            && let Ok(number) = value.trim().parse::<i64>() {
                fields.push((key.to_owned(), serde_json::json!(number)));
            }
    }
    for (key, name) in [
        ("branchId", WORKSPACE_BRANCH),
        ("departmentId", WORKSPACE_DEPARTMENT),
    ] {
        if let Some(value) = header_value(headers, name).filter(|value| !value.is_empty()) {
            fields.push((key.to_owned(), serde_json::json!(value)));
        }
    }
    let text = serde_json::Value::Object(fields.into_iter().collect()).to_string();
    if text.len() > 16 * 1024 {
        return Err(unavailable());
    }
    Ok(text)
}

/// Shared route preamble in TS order: exact target, kind gate, Origin gate,
/// then the gateway-proven session context. The write actor's user comes
/// only from `x-erpx-context-user`.
async fn preamble(
    state: &WritesState,
    slug: &str,
    kind_raw: &str,
    headers: &HeaderMap,
) -> Result<
    (
        Arc<dyn ProfileMediaRowStore>,
        Arc<dyn ProfileMediaFileStore>,
        MediaKind,
        ProfileMediaWriteActor,
    ),
    BusinessError,
> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
    let Some((rows, files)) = state.targets.get(&(host.clone(), slug.to_owned())) else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Not found.",
        ));
    };
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != format!("https://{host}") {
            return Err(origin_forbidden());
        }
    let kind = MediaKind::parse(kind_raw).ok_or_else(not_found_kind)?;
    let context = state.authority.context(&host, slug, headers).await?;
    let user_id = unique_header(headers, CONTEXT_USER)?
        .filter(|value| RecordId::new(value.as_str()).is_ok())
        .ok_or_else(|| invalid("PROFILE_MEDIA_INVALID", "Use one bounded request."))?;
    let assignment_id = unique_header(headers, CONTEXT_ASSIGNMENT)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .ok_or_else(|| invalid("PROFILE_MEDIA_INVALID", "Use one bounded request."))?;
    let authority = authority_json(&context, &user_id, &assignment_id, headers)?;
    Ok((
        rows.clone(),
        files.clone(),
        kind,
        ProfileMediaWriteActor {
            company: context.company,
            holding_id: context.holding_id,
            user_id,
            assignment_id,
            authority_json: authority,
        },
    ))
}

/// Per-Holding constructor for patch 002: each target owns the same row/file
/// stores as the byte read, with native scan/preview ports from the
/// environment. Never merge per-Holding copies (identical paths panic).
pub fn profile_media_writes_router_per_target(
    targets: Vec<ProfileMediaTargetEntry>,
    authority: Arc<dyn ProfileMediaAuthority>,
) -> Result<Router, BusinessError> {
    profile_media_writes_router_with_ports(
        targets,
        authority,
        Arc::new(NativeProfileMediaImagePorts::from_env()),
    )
}

/// Constructor with explicit image ports (composition wiring / tests).
pub fn profile_media_writes_router_with_ports(
    targets: Vec<ProfileMediaTargetEntry>,
    authority: Arc<dyn ProfileMediaAuthority>,
    ports: Arc<dyn ProfileMediaImagePorts>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, rows, files) in targets {
        if target.host.is_empty() || !valid_slug(&target.holding_slug) {
            return Err(invalid(
                "FILES_PROFILE_MEDIA_WRITES_ROUTE_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
        if configured
            .insert((target.host, target.holding_slug), (rows, files))
            .is_some()
        {
            return Err(invalid(
                "FILES_PROFILE_MEDIA_WRITES_ROUTE_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(invalid(
            "FILES_PROFILE_MEDIA_WRITES_ROUTE_CONFIG_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/profiles/me/media/{kind}",
            post(upload).delete(remove),
        )
        .with_state(Arc::new(WritesState {
            targets: configured,
            authority,
            ports,
        })))
}

/// Discard an unread request body before an early error response.
/// Responding while the client is still sending makes the socket close
/// with unread kernel data, which surfaces as a connection reset instead
/// of the contracted error shape (observed for oversize uploads).
/// The discard is capped well above the largest contracted upload
/// (cover 5 MiB); beyond the cap the body is simply dropped.
async fn drain_body(body: Body) {
    const DRAIN_CAP: usize = 16 * 1024 * 1024;
    let mut stream = body.into_data_stream();
    let mut drained = 0usize;
    while let Some(frame) = stream.next().await {
        match frame {
            Ok(bytes) => {
                drained += bytes.len();
                if drained > DRAIN_CAP {
                    break;
                }
            }
            Err(_) => break,
        }
    }
}

async fn upload(
    State(state): State<Arc<WritesState>>,
    Path((slug, kind_raw)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let mut body = request.into_body();
    let result = async {
        let (rows, files, kind, actor) = preamble(&state, &slug, &kind_raw, &headers).await?;
        rows.ready_write(&actor).await?;
        files.ready().await?;
        let meta = upload_metadata(
            kind,
            header_value(&headers, header::CONTENT_TYPE).as_deref(),
            header_value(&headers, header::CONTENT_LENGTH).as_deref(),
            header_value(&headers, PROFILE_VERSION).as_deref(),
            header_value(&headers, IDEMPOTENCY_KEY).as_deref(),
        )?;
        let taken = std::mem::replace(&mut body, Body::empty());
        let bytes = to_bytes(taken, meta.size)
            .await
            .map_err(|_| upload_size_body())?;
        if bytes.len() != meta.size {
            return Err(upload_size_body());
        }
        upload_after_ready(
            rows.as_ref(),
            files.as_ref(),
            state.ports.as_ref(),
            &actor,
            UploadCall {
                kind,
                meta,
                body: bytes.to_vec(),
                object_id: uuid::Uuid::new_v4().to_string(),
            },
        )
        .await
    }
    .await;
    if result.is_err() {
        drain_body(body).await;
    }
    match result {
        Ok(version) => version_response(version),
        Err(error) => error_response(error),
    }
}

async fn remove(
    State(state): State<Arc<WritesState>>,
    Path((slug, kind_raw)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let (rows, files, kind, actor) = preamble(&state, &slug, &kind_raw, &headers).await?;
        rows.ready_write(&actor).await?;
        let meta = removal_metadata(
            header_value(&headers, PROFILE_VERSION).as_deref(),
            header_value(&headers, IDEMPOTENCY_KEY).as_deref(),
        )?;
        removal_after_ready(rows.as_ref(), files.as_ref(), &actor, kind, meta).await
    }
    .await;
    match result {
        Ok(version) => version_response(version),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_profile_media::{MediaFuture, MediaRow, ProfileMediaContext};
    use std::sync::Mutex;

    fn actor() -> ProfileMediaWriteActor {
        ProfileMediaWriteActor {
            company: "acme-co".into(),
            holding_id: "holding-1".into(),
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            authority_json: "{}".into(),
        }
    }

    fn jpeg_bytes() -> Vec<u8> {
        let mut bytes = vec![0xff, 0xd8, 0xff, 0xe0];
        bytes.extend_from_slice(&[0u8; 16]);
        bytes.extend_from_slice(&[0xff, 0xd9]);
        bytes
    }

    fn png_bytes() -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        bytes.extend_from_slice(&[0u8; 16]);
        bytes.extend_from_slice(&[0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82]);
        bytes
    }

    struct FakeRows {
        replay: Option<i64>,
        image_key: Option<String>,
        commit_error: Option<BusinessError>,
        commits: Arc<Mutex<u32>>,
    }

    impl FakeRows {
        fn new() -> Self {
            Self {
                replay: None,
                image_key: None,
                commit_error: None,
                commits: Arc::new(Mutex::new(0)),
            }
        }
    }

    impl ProfileMediaRowStore for FakeRows {
        fn row<'a>(
            &'a self,
            _context: &ProfileMediaContext,
            _user_id: &'a str,
            _kind: MediaKind,
        ) -> MediaFuture<'a, Option<MediaRow>> {
            Box::pin(async { Ok(None) })
        }
        fn ready_write<'a>(&'a self, _actor: &'a ProfileMediaWriteActor) -> MediaFuture<'a, ()> {
            Box::pin(async { Ok(()) })
        }
        fn replay_upload<'a>(
            &'a self,
            _actor: &'a ProfileMediaWriteActor,
            _key: &'a str,
            _kind: MediaKind,
            _expected_version: i64,
            _digest: &'a str,
        ) -> MediaFuture<'a, Option<i64>> {
            let replay = self.replay;
            Box::pin(async move { Ok(replay) })
        }
        fn replay_removal<'a>(
            &'a self,
            _actor: &'a ProfileMediaWriteActor,
            _key: &'a str,
            _kind: MediaKind,
            _version: i64,
        ) -> MediaFuture<'a, Option<i64>> {
            let replay = self.replay;
            Box::pin(async move { Ok(replay) })
        }
        fn image_key_at_version<'a>(
            &'a self,
            _actor: &'a ProfileMediaWriteActor,
            _kind: MediaKind,
            _version: i64,
        ) -> MediaFuture<'a, Option<String>> {
            let key = self.image_key.clone();
            Box::pin(async move { Ok(key) })
        }
        fn commit_upload<'a>(
            &'a self,
            _actor: &'a ProfileMediaWriteActor,
            _key: &'a str,
            _kind: MediaKind,
            _expected_version: i64,
            _digest: &'a str,
            _object_key: &'a str,
            _media_type: &'a str,
            next_version: i64,
            _now: i64,
        ) -> MediaFuture<'a, i64> {
            *self.commits.lock().unwrap() += 1;
            let error = self.commit_error.clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => Ok(next_version),
                }
            })
        }
        fn commit_removal<'a>(
            &'a self,
            _actor: &'a ProfileMediaWriteActor,
            _key: &'a str,
            _kind: MediaKind,
            _version: i64,
            _object_key: &'a str,
            next_version: i64,
            _now: i64,
        ) -> MediaFuture<'a, i64> {
            *self.commits.lock().unwrap() += 1;
            let error = self.commit_error.clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => Ok(next_version),
                }
            })
        }
    }

    #[derive(Default)]
    struct FakeFiles {
        stored: Arc<Mutex<Vec<(String, Vec<u8>, String)>>>,
        removed: Arc<Mutex<Vec<String>>>,
        put_ok: bool,
        ready_error: Option<BusinessError>,
    }

    impl ProfileMediaFileStore for FakeFiles {
        fn ready<'a>(&'a self) -> MediaFuture<'a, ()> {
            let error = self.ready_error.clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => Ok(()),
                }
            })
        }
        fn get<'a>(&'a self, _key: &'a str) -> MediaFuture<'a, Option<Vec<u8>>> {
            Box::pin(async { Ok(None) })
        }
        fn put<'a>(
            &'a self,
            key: &'a str,
            bytes: &'a [u8],
            media_type: &'a str,
            _source_sha256: &'a str,
        ) -> MediaFuture<'a, bool> {
            if self.put_ok {
                self.stored.lock().unwrap().push((
                    key.to_owned(),
                    bytes.to_vec(),
                    media_type.to_owned(),
                ));
            }
            let ok = self.put_ok;
            Box::pin(async move { Ok(ok) })
        }
        fn remove<'a>(&'a self, key: &'a str) -> MediaFuture<'a, ()> {
            self.removed.lock().unwrap().push(key.to_owned());
            Box::pin(async { Ok(()) })
        }
    }

    struct FakePorts {
        clean: bool,
        scan_calls: Arc<Mutex<u32>>,
        preview: Option<(Vec<u8>, String)>,
    }

    impl ProfileMediaImagePorts for FakePorts {
        fn scan<'a>(&'a self, _bytes: &'a [u8]) -> ImageFuture<'a, bool> {
            *self.scan_calls.lock().unwrap() += 1;
            let clean = self.clean;
            Box::pin(async move { Ok(clean) })
        }
        fn preview<'a>(
            &'a self,
            _bytes: &'a [u8],
            _declared: &'a str,
            _checksum_sha256: &'a str,
        ) -> ImageFuture<'a, Option<(Vec<u8>, String)>> {
            let preview = self.preview.clone();
            Box::pin(async move { Ok(preview) })
        }
    }

    fn meta(body_len: usize) -> UploadMeta {
        UploadMeta {
            media_type: "image/jpeg".into(),
            size: body_len,
            expected_version: 0,
            command_id: "key-00000001".into(),
        }
    }

    #[test]
    fn metadata_gates_match_ts_domain() {
        let ok = upload_metadata(
            MediaKind::Avatar,
            Some("image/jpeg; charset=binary"),
            Some("100"),
            Some("0"),
            Some("key-00000001"),
        )
        .expect("valid");
        assert_eq!(ok.media_type, "image/jpeg");
        assert_eq!(
            upload_metadata(
                MediaKind::Avatar,
                Some("image/gif"),
                Some("100"),
                Some("0"),
                Some("key-00000001"),
            )
            .unwrap_err()
            .code,
            "PROFILE_IMAGE_TYPE"
        );
        assert_eq!(
            upload_metadata(
                MediaKind::Avatar,
                Some("image/png"),
                Some(&((2 * 1024 * 1024 + 1).to_string())),
                Some("0"),
                Some("key-00000001"),
            )
            .unwrap_err()
            .code,
            "PROFILE_IMAGE_SIZE"
        );
        assert!(
            upload_metadata(
                MediaKind::Cover,
                Some("image/png"),
                Some(&((2 * 1024 * 1024 + 1).to_string())),
                Some("0"),
                Some("key-00000001"),
            )
            .is_ok()
        );
        assert_eq!(
            upload_metadata(
                MediaKind::Avatar,
                Some("image/png"),
                Some("100"),
                Some("-1"),
                Some("key-00000001"),
            )
            .unwrap_err()
            .code,
            "PROFILE_VERSION_REQUIRED"
        );
        assert_eq!(
            removal_metadata(Some("0"), Some("key-00000001"))
                .unwrap_err()
                .code,
            "PROFILE_VERSION_REQUIRED"
        );
        assert_eq!(
            removal_metadata(Some("1"), Some("short")).unwrap_err().code,
            "COMMAND_KEY_REQUIRED"
        );
    }

    #[test]
    fn metadata_number_semantics_match_ts_number() {
        // TS `Number(null) === 0`: a missing upload version header is 0.
        let missing = upload_metadata(
            MediaKind::Avatar,
            Some("image/png"),
            Some("100"),
            None,
            Some("key-00000001"),
        )
        .expect("missing version is 0 like TS");
        assert_eq!(missing.expected_version, 0);
        // Fraction/exponent/hex header forms are JS numbers.
        let formed = upload_metadata(
            MediaKind::Avatar,
            Some("image/png"),
            Some("100.0"),
            Some("0x0"),
            Some("key-00000001"),
        )
        .expect("100.0 and 0x0 parse like TS Number");
        assert_eq!((formed.size, formed.expected_version), (100, 0));
        assert_eq!(
            upload_metadata(
                MediaKind::Avatar,
                Some("image/png"),
                Some("100"),
                Some("1e2"),
                Some("key-00000001"),
            )
            .expect("1e2 parses like TS Number")
            .expected_version,
            100
        );
        // Blank removal version is Number("") === 0, below the >= 1 gate.
        assert_eq!(
            removal_metadata(Some(""), Some("key-00000001"))
                .unwrap_err()
                .code,
            "PROFILE_VERSION_REQUIRED"
        );
        // Non-integral and unsafe magnitudes fail the safe-integer gate.
        assert_eq!(
            upload_metadata(
                MediaKind::Avatar,
                Some("image/png"),
                Some("100.5"),
                Some("0"),
                Some("key-00000001"),
            )
            .unwrap_err()
            .code,
            "PROFILE_IMAGE_SIZE"
        );
        assert_eq!(
            removal_metadata(Some("9007199254740992"), Some("key-00000001"))
                .unwrap_err()
                .code,
            "PROFILE_VERSION_REQUIRED"
        );
    }

    #[test]
    fn jpeg_passes_sniff_and_preview_input_admission() {
        use crate::domain::preview::{PreviewInput, PreviewSourceMedia};
        let body = jpeg_bytes();
        assert_eq!(
            detected_attachment_media_type(&body, "image/jpeg"),
            Some("image/jpeg")
        );
        let digest = hex::encode(Sha256::digest(&body));
        assert!(PreviewInput::new(body, PreviewSourceMedia::Jpeg, &digest).is_ok());
    }

    #[tokio::test]
    async fn upload_success_stores_preview_then_commits() {
        let rows = FakeRows::new();
        let files = FakeFiles {
            put_ok: true,
            ..Default::default()
        };
        let ports = FakePorts {
            clean: true,
            scan_calls: Arc::new(Mutex::new(0)),
            preview: Some((b"webp-bytes".to_vec(), "image/webp".into())),
        };
        let body = jpeg_bytes();
        let version = handle_upload(
            &rows,
            &files,
            &ports,
            &actor(),
            UploadCall {
                kind: MediaKind::Avatar,
                meta: meta(body.len()),
                body: body,
                object_id: "uuid-1".into(),
            },
        )
        .await
        .expect("upload succeeds");
        assert_eq!(version, 1);
        let stored = files.stored.lock().unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].0, "holding-1/profiles/user-1/avatar/uuid-1.webp");
        assert_eq!(stored[0].2, "image/webp");
    }

    #[tokio::test]
    async fn upload_replay_short_circuits_scan_and_store() {
        let mut rows = FakeRows::new();
        rows.replay = Some(3);
        let files = FakeFiles {
            put_ok: true,
            ..Default::default()
        };
        let scans = Arc::new(Mutex::new(0));
        let ports = FakePorts {
            clean: true,
            scan_calls: scans.clone(),
            preview: Some((b"webp".to_vec(), "image/webp".into())),
        };
        let body = jpeg_bytes();
        let version = handle_upload(
            &rows,
            &files,
            &ports,
            &actor(),
            UploadCall {
                kind: MediaKind::Avatar,
                meta: meta(body.len()),
                body: body,
                object_id: "uuid-1".into(),
            },
        )
        .await
        .expect("replay succeeds");
        assert_eq!(version, 3);
        assert_eq!(*scans.lock().unwrap(), 0);
        assert!(files.stored.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn upload_sniff_mismatch_and_dirty_scan_fail_closed() {
        let rows = FakeRows::new();
        let files = FakeFiles::default();
        let ports = FakePorts {
            clean: true,
            scan_calls: Arc::new(Mutex::new(0)),
            preview: Some((b"webp".to_vec(), "image/webp".into())),
        };
        let png = png_bytes();
        let error = handle_upload(
            &rows,
            &files,
            &ports,
            &actor(),
            UploadCall {
                kind: MediaKind::Avatar,
                meta: meta(png.len()),
                body: png,
                object_id: "uuid-1".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PROFILE_IMAGE_TYPE");

        let dirty = FakePorts {
            clean: false,
            scan_calls: Arc::new(Mutex::new(0)),
            preview: Some((b"webp".to_vec(), "image/webp".into())),
        };
        let body = jpeg_bytes();
        let error = handle_upload(
            &rows,
            &files,
            &dirty,
            &actor(),
            UploadCall {
                kind: MediaKind::Avatar,
                meta: meta(body.len()),
                body: body,
                object_id: "uuid-1".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PROFILE_IMAGE_REJECTED");
    }

    #[tokio::test]
    async fn upload_commit_failure_removes_stored_object() {
        let mut rows = FakeRows::new();
        rows.commit_error = Some(BusinessError::new(
            FailureKind::Conflict,
            "PROFILE_VERSION_CHANGED",
            "changed",
        ));
        let files = FakeFiles {
            put_ok: true,
            ..Default::default()
        };
        let ports = FakePorts {
            clean: true,
            scan_calls: Arc::new(Mutex::new(0)),
            preview: Some((b"webp".to_vec(), "image/webp".into())),
        };
        let body = jpeg_bytes();
        let error = handle_upload(
            &rows,
            &files,
            &ports,
            &actor(),
            UploadCall {
                kind: MediaKind::Avatar,
                meta: meta(body.len()),
                body: body,
                object_id: "uuid-9".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PROFILE_VERSION_CHANGED");
        assert_eq!(
            files.removed.lock().unwrap().as_slice(),
            ["holding-1/profiles/user-1/avatar/uuid-9.webp"]
        );
    }

    #[tokio::test]
    async fn removal_missing_image_404_and_success_removes_object() {
        let files = FakeFiles::default();
        let rows = FakeRows::new();
        let error = handle_removal(
            &rows,
            &files,
            &actor(),
            MediaKind::Avatar,
            RemovalMeta {
                version: 1,
                command_id: "key-00000002".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PROFILE_MEDIA_NOT_FOUND");

        let mut rows = FakeRows::new();
        rows.image_key = Some("holding-1/profiles/user-1/avatar/old.webp".into());
        let version = handle_removal(
            &rows,
            &files,
            &actor(),
            MediaKind::Avatar,
            RemovalMeta {
                version: 1,
                command_id: "key-00000002".into(),
            },
        )
        .await
        .expect("removal succeeds");
        assert_eq!(version, 2);
        assert_eq!(
            files.removed.lock().unwrap().as_slice(),
            ["holding-1/profiles/user-1/avatar/old.webp"]
        );
    }

    #[tokio::test]
    async fn removal_commit_failure_keeps_existing_object() {
        let mut rows = FakeRows::new();
        rows.image_key = Some("holding-1/profiles/user-1/avatar/existing.webp".into());
        rows.commit_error = Some(BusinessError::new(
            FailureKind::Conflict,
            "PROFILE_VERSION_CHANGED",
            "changed",
        ));
        let commits = rows.commits.clone();
        let files = FakeFiles::default();
        let error = handle_removal(
            &rows,
            &files,
            &actor(),
            MediaKind::Avatar,
            RemovalMeta {
                version: 1,
                command_id: "key-00000002".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PROFILE_VERSION_CHANGED");
        assert_eq!(*commits.lock().unwrap(), 1);
        assert!(files.removed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn upload_put_existing_key_keeps_existing_object() {
        let rows = FakeRows::new();
        let files = FakeFiles::default();
        let ports = FakePorts {
            clean: true,
            scan_calls: Arc::new(Mutex::new(0)),
            preview: Some((b"webp".to_vec(), "image/webp".into())),
        };
        let body = jpeg_bytes();
        let error = handle_upload(
            &rows,
            &files,
            &ports,
            &actor(),
            UploadCall {
                kind: MediaKind::Avatar,
                meta: meta(body.len()),
                body,
                object_id: "existing".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PROFILE_IMAGE_STORAGE");
        assert!(files.removed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn removal_post_commit_ready_failure_propagates_after_commit() {
        // Mirrors the TS application test: the removal commits (and its
        // receipt stands), then `readyStoredRemoval` failing propagates
        // instead of the version response; the object is not deleted.
        let mut rows = FakeRows::new();
        rows.image_key = Some("holding-1/profiles/user-1/avatar/old.webp".into());
        let commits = rows.commits.clone();
        let files = FakeFiles {
            ready_error: Some(BusinessError::new(
                FailureKind::Unavailable,
                "PROFILE_IMAGE_STORAGE",
                "storage unavailable",
            )),
            ..Default::default()
        };
        let error = handle_removal(
            &rows,
            &files,
            &actor(),
            MediaKind::Avatar,
            RemovalMeta {
                version: 1,
                command_id: "key-00000002".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PROFILE_IMAGE_STORAGE");
        assert_eq!(*commits.lock().unwrap(), 1);
        assert!(files.removed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn upload_ready_failure_prevents_scan_and_store() {
        let rows = FakeRows::new();
        let files = FakeFiles {
            put_ok: true,
            ready_error: Some(BusinessError::new(
                FailureKind::Unavailable,
                "PROFILE_IMAGE_STORAGE",
                "storage unavailable",
            )),
            ..Default::default()
        };
        let scans = Arc::new(Mutex::new(0));
        let ports = FakePorts {
            clean: true,
            scan_calls: scans.clone(),
            preview: Some((b"webp".to_vec(), "image/webp".into())),
        };
        let body = jpeg_bytes();
        let error = handle_upload(
            &rows,
            &files,
            &ports,
            &actor(),
            UploadCall {
                kind: MediaKind::Avatar,
                meta: meta(body.len()),
                body: body,
                object_id: "uuid-1".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PROFILE_IMAGE_STORAGE");
        assert_eq!(*scans.lock().unwrap(), 0);
        assert!(files.stored.lock().unwrap().is_empty());
    }

    struct Authority;

    impl ProfileMediaAuthority for Authority {
        fn context<'a>(
            &'a self,
            _host: &'a str,
            _slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> MediaFuture<'a, crate::adapters::native_r3_profile_media::ProfileMediaContext>
        {
            Box::pin(async {
                Ok(
                    crate::adapters::native_r3_profile_media::ProfileMediaContext {
                        company: "acme-co".into(),
                        holding_id: "holding-1".into(),
                    },
                )
            })
        }
    }

    #[tokio::test]
    async fn router_gates_kind_origin_and_host_before_io() {
        let rows = Arc::new(FakeRows::new());
        let files = Arc::new(FakeFiles::default());
        let ports = Arc::new(FakePorts {
            clean: true,
            scan_calls: Arc::new(Mutex::new(0)),
            preview: None,
        });
        let router = profile_media_writes_router_with_ports(
            vec![(
                ProfileMediaTarget {
                    host: "acme.jesadakorn.com".into(),
                    holding_slug: "acme".into(),
                },
                rows,
                files,
            )],
            Arc::new(Authority),
            ports,
        )
        .expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let send = |raw: String| async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        let context = "x-erpx-context-company: acme-co\r\nx-erpx-context-holding: holding-1\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assignment-1\r\n";
        let bad_kind = send(format!(
            "POST /api/v1/holdings/acme/profiles/me/media/banner HTTP/1.1\r\nHost: acme.jesadakorn.com\r\n{context}Content-Length: 0\r\nConnection: close\r\n\r\n"
        ))
        .await;
        assert!(bad_kind.contains(" 404 "), "{bad_kind}");
        assert!(bad_kind.contains("PROFILE_MEDIA_NOT_FOUND"), "{bad_kind}");
        let bad_origin = send(format!(
            "DELETE /api/v1/holdings/acme/profiles/me/media/avatar HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nOrigin: https://evil.test\r\n{context}Connection: close\r\n\r\n"
        ))
        .await;
        assert!(bad_origin.contains(" 403 "), "{bad_origin}");
        assert!(bad_origin.contains("ORIGIN_FORBIDDEN"), "{bad_origin}");
        let wrong_host = send(format!(
            "DELETE /api/v1/holdings/acme/profiles/me/media/avatar HTTP/1.1\r\nHost: other.jesadakorn.com\r\n{context}Connection: close\r\n\r\n"
        ))
        .await;
        assert!(wrong_host.contains(" 404 "), "{wrong_host}");
        assert!(
            wrong_host.contains("\"code\":\"NOT_FOUND\""),
            "{wrong_host}"
        );
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        // Oversize must answer the contracted 422 after draining the body;
        // an early response over an unread 2 MiB body resets the connection.
        let oversize_len = 2 * 1024 * 1024 + 1;
        let mut raw = format!(
            "POST /api/v1/holdings/acme/profiles/me/media/avatar HTTP/1.1\r\nHost: acme.jesadakorn.com\r\n{context}Content-Type: image/jpeg\r\nContent-Length: {oversize_len}\r\nx-profile-version: 0\r\nIdempotency-Key: key-00000001\r\nConnection: close\r\n\r\n"
        )
        .into_bytes();
        raw.extend_from_slice(&vec![0u8; oversize_len]);
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(&raw).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let oversize = String::from_utf8_lossy(&bytes);
        assert!(
            oversize.contains(" 422 "),
            "{}",
            &oversize[..oversize.len().min(200)]
        );
        assert!(
            oversize.contains("PROFILE_IMAGE_SIZE"),
            "{}",
            &oversize[..oversize.len().min(300)]
        );
    }
}
