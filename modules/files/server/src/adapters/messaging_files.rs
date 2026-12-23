//! Files-owned Messaging attachment port.
//!
//! Messaging authorizes the current Account session and conversation membership
//! through [`MessagingFilesAudience`]. This adapter then enforces the Files
//! quarantine/scan lifecycle, binds only current draft `message_attachment`
//! sets, and reads bounded original/preview bytes through the injected private
//! store. It never duplicates storage, scanning or quarantine logic.
//!
//! Upload mirrors the retained TS `uploadMessagingFile` chain (create set,
//! reserve file, complete quarantined upload, synchronous scan, then the
//! `messaging_files` source row) inside one serializable unit. Byte
//! publication and malware scanning are injected ports bound by composition
//! through [`PgMessagingFiles::with_upload_ports`]; without them upload fails
//! closed and bind/content keep their prior behavior.
use crate::adapters::clamav::ClamAvScanner;
use crate::adapters::local_field_quarantine_writer::{
    FieldQuarantinePublication, LocalFieldQuarantineWriter,
};
use crate::application::canonical_original::OriginalByteStore;
use crate::domain::malware_scan::MalwareVerdict;
use crate::domain::media_signature::detected_attachment_media_type;
use erpx_collaboration_server::public::messaging_http::{
    MessagingFileBinding, MessagingFileContent, MessagingFileUploadReceipt,
    MessagingFilesBindRequest, MessagingFilesContentRequest, MessagingFilesPort,
    MessagingFilesUploadRequest, MessagingHttpFuture,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, TimestampMillis,
};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type MessagingFilesFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The maximum message attachment size accepted by the Messaging/Files schema.
pub const MAX_MESSAGING_FILE_BYTES: usize = 10 * 1024 * 1024;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_MESSAGING_UNAVAILABLE",
        "The private conversation file is temporarily unavailable.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MESSAGING_FILE_NOT_FOUND",
        "The conversation file is unavailable.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MESSAGING_ATTACHMENT_CHANGED",
        "The original conversation file or current account changed.",
    )
}

fn scan_pending() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MESSAGING_ATTACHMENT_SCAN_REQUIRED",
        "Every message file must pass malware scanning before it can be bound.",
    )
}

/// Retained TS intake bounds for one messaging upload.
const UPLOAD_MEDIA_TYPES: [&str; 7] = [
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/heic",
    "image/heif",
    "application/pdf",
    "text/csv",
];
/// TS `ATTACHMENT_RESERVATION_MS`: a reservation lives 15 minutes.
const UPLOAD_RESERVATION_MS: i64 = 15 * 60_000;
/// TS `ATTACHMENT_DRAFT_MS`: a cleaned source is retained seven days.
const UPLOAD_DRAFT_MS: i64 = 7 * 24 * 60 * 60_000;
/// TS `attachmentPolicy("messaging_room", "message_attachment", "message")`.
const UPLOAD_MAX_FILES: i64 = 10;

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key was already used for another attachment command.",
    )
}

fn upload_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "UPLOAD_CONFLICT",
        "This upload already contains different bytes.",
    )
}

fn scanner_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_SCANNER_UNAVAILABLE",
        "File intake is unavailable until the malware scanner and current signatures are ready.",
    )
}

fn scan_rejected() -> BusinessError {
    BusinessError::invalid(
        "MESSAGE_FILE_REJECTED",
        "The message file was rejected by malware scanning.",
    )
}

fn scan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MESSAGE_FILE_SCAN_UNAVAILABLE",
        "The message file could not pass malware scanning.",
    )
}

fn source_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_SOURCE_UNAVAILABLE",
        "The quarantined message file could not be recorded.",
    )
}

fn valid_upload_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && [8usize, 13, 18, 23].iter().all(|&at| bytes[at] == b'-')
        && bytes
            .iter()
            .enumerate()
            .all(|(at, byte)| byte.is_ascii_hexdigit() || [8usize, 13, 18, 23].contains(&at))
}

/// Pure upload validation mirroring the retained TS application: bounded
/// size, supported media type, trimmed name and a detected byte signature.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedMessagingUpload {
    pub name: String,
    pub checksum_sha256: String,
}

pub fn validate_messaging_upload(
    file_id: &str,
    name: &str,
    media_type: &str,
    body: &[u8],
) -> Result<ValidatedMessagingUpload, BusinessError> {
    if !valid_upload_id(file_id) {
        return Err(BusinessError::invalid(
            "MESSAGING_INPUT_INVALID",
            "Choose a valid file upload.",
        ));
    }
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 255 {
        return Err(BusinessError::invalid(
            "MESSAGING_INPUT_INVALID",
            "Name the file before uploading.",
        ));
    }
    if !UPLOAD_MEDIA_TYPES.contains(&media_type) {
        return Err(BusinessError::invalid(
            "MESSAGING_INPUT_INVALID",
            "Choose a supported file type.",
        ));
    }
    if body.len() > MAX_MESSAGING_FILE_BYTES {
        return Err(BusinessError::invalid(
            "FILE_SIZE",
            "Files must be at most 10 MB.",
        ));
    }
    if body.is_empty() || detected_attachment_media_type(body, media_type) != Some(media_type) {
        return Err(BusinessError::invalid(
            "FILE_TYPE",
            "The file contents do not match its type.",
        ));
    }
    Ok(ValidatedMessagingUpload {
        name: name.to_owned(),
        checksum_sha256: hex::encode(Sha256::digest(body)),
    })
}

fn stable_id(prefix: &str, company: &str, user: &str, key: &str) -> String {
    format!(
        "{prefix}-{}",
        &hex::encode(Sha256::digest(
            format!("{company}\0{user}\0{key}").as_bytes()
        ))[..32]
    )
}

/// Deterministic identities for one upload, mirroring the TS stable ids:
/// command `chat-upload-{file_id}`, set key `{command}:set`, file key
/// `{command}:file`, link and source derived from the upload intent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MessagingUploadIds {
    pub command_key: String,
    pub attachment_set_id: String,
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub source_id: String,
    pub object_key: String,
}

pub fn messaging_upload_ids(company: &str, user: &str, file_id: &str) -> MessagingUploadIds {
    let command_key = format!("chat-upload-{file_id}");
    let upload_intent_id = stable_id(
        "attachment-upload",
        company,
        user,
        &format!("{command_key}:file"),
    );
    let suffix = &upload_intent_id[upload_intent_id.len().saturating_sub(32)..];
    MessagingUploadIds {
        attachment_set_id: stable_id(
            "attachment-set",
            company,
            user,
            &format!("{command_key}:set"),
        ),
        attachment_link_id: format!("attachment-link-{suffix}"),
        source_id: format!("attachment-{upload_intent_id}"),
        object_key: format!("quarantine/{upload_intent_id}/original"),
        command_key,
        upload_intent_id,
    }
}

/// Retained reserve quota: stored bytes plus pending reservations plus the
/// new file must fit the Company storage limit.
pub fn messaging_storage_quota_exceeded(used: i64, pending: i64, bytes: i64, limit: i64) -> bool {
    used.checked_add(pending)
        .and_then(|value| value.checked_add(bytes))
        .is_none_or(|value| value > limit)
}

/// Synchronous scan evidence for one upload, bound to the exact bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MessagingScanOutcome {
    Clean {
        engine: String,
        definition_updated_at: i64,
    },
    Infected {
        engine: String,
        signature: String,
        definition_updated_at: i64,
    },
}

/// Malware scanning port for upload. Composition binds the configured
/// scanner; request input never selects it.
pub trait MessagingMalwareScanner: Send + Sync {
    fn require_ready<'a>(&'a self, now: i64) -> MessagingFilesFuture<'a, ()>;
    fn scan<'a>(
        &'a self,
        bytes: &'a [u8],
        now: i64,
    ) -> MessagingFilesFuture<'a, MessagingScanOutcome>;
}

/// Immutable quarantine publication port for upload bytes.
pub trait MessagingQuarantineWriter: Send + Sync {
    fn publish<'a>(
        &'a self,
        key: &'a str,
        bytes: &'a [u8],
        media_type: &'a str,
        checksum_sha256: &'a str,
        uploaded_at: i64,
    ) -> MessagingFilesFuture<'a, ()>;
}

struct FixedClock(i64);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

/// [`MessagingMalwareScanner`] over the configured ClamAV scanner.
pub struct ClamAvMessagingScanner {
    inner: ClamAvScanner,
}

impl ClamAvMessagingScanner {
    pub fn new(inner: ClamAvScanner) -> Self {
        Self { inner }
    }
}

impl MessagingMalwareScanner for ClamAvMessagingScanner {
    fn require_ready<'a>(&'a self, now: i64) -> MessagingFilesFuture<'a, ()> {
        Box::pin(async move {
            self.inner
                .readiness(&FixedClock(now))
                .await
                .map_err(|_| scanner_unavailable())?;
            Ok(())
        })
    }

    fn scan<'a>(
        &'a self,
        bytes: &'a [u8],
        now: i64,
    ) -> MessagingFilesFuture<'a, MessagingScanOutcome> {
        Box::pin(async move {
            let scan = self
                .inner
                .scan(bytes, &FixedClock(now))
                .await
                .map_err(|_| scan_unavailable())?;
            Ok(match scan.verdict {
                MalwareVerdict::Clean => MessagingScanOutcome::Clean {
                    engine: scan.readiness.engine,
                    definition_updated_at: scan.readiness.definition_updated_at.get(),
                },
                MalwareVerdict::Infected { signature } => MessagingScanOutcome::Infected {
                    engine: scan.readiness.engine,
                    signature,
                    definition_updated_at: scan.readiness.definition_updated_at.get(),
                },
            })
        })
    }
}

/// [`MessagingQuarantineWriter`] over the local immutable quarantine store,
/// whose published objects the private original reader can verify.
pub struct LocalMessagingQuarantineWriter {
    inner: Arc<LocalFieldQuarantineWriter>,
}

impl LocalMessagingQuarantineWriter {
    pub fn new(inner: Arc<LocalFieldQuarantineWriter>) -> Self {
        Self { inner }
    }
}

impl MessagingQuarantineWriter for LocalMessagingQuarantineWriter {
    fn publish<'a>(
        &'a self,
        key: &'a str,
        bytes: &'a [u8],
        media_type: &'a str,
        checksum_sha256: &'a str,
        uploaded_at: i64,
    ) -> MessagingFilesFuture<'a, ()> {
        Box::pin(async move {
            let publication = FieldQuarantinePublication {
                key: key.to_owned(),
                bytes: bytes.to_vec(),
                media_type: media_type.to_owned(),
                checksum_sha256: checksum_sha256.to_owned(),
                uploaded_at,
            };
            let lock = self.inner.lock_object(key).await?;
            self.inner.publish_locked(publication, lock).await?;
            Ok(())
        })
    }
}

async fn lock_write_sources(c: &mut PgConnection) -> Result<(), PgTransactionError<BusinessError>> {
    sqlx::query(
        "LOCK TABLE attachment_sets,attachment_links,attachments,attachment_events,messaging_files \
         IN SHARE ROW EXCLUSIVE MODE",
    )
    .execute(&mut *c)
    .await?;
    Ok(())
}

async fn lock_read_sources(c: &mut PgConnection) -> Result<(), PgTransactionError<BusinessError>> {
    sqlx::query(
        "LOCK TABLE attachment_sets,attachment_links,attachments,messaging_files IN SHARE MODE",
    )
    .execute(&mut *c)
    .await?;
    Ok(())
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Composition-owned audience resolver. It re-resolves the exact current
/// Account session from the passed request headers and rechecks current
/// conversation membership. It must not commit the caller's unit.
pub trait MessagingFilesAudience: Send + Sync {
    fn current<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> MessagingFilesFuture<'a, MessagingFilesActor>;

    fn current_read<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> MessagingFilesFuture<'a, MessagingFilesActor> {
        self.current(connection, host, holding_slug, headers)
    }

    fn require_room<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a MessagingFilesActor,
        room_id: &'a str,
    ) -> MessagingFilesFuture<'a, ()>;

    fn require_read_room<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a MessagingFilesActor,
        room_id: &'a str,
    ) -> MessagingFilesFuture<'a, ()> {
        self.require_room(connection, actor, room_id)
    }

    fn room_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a MessagingFilesActor,
        room_id: &'a str,
        lock: bool,
    ) -> MessagingFilesFuture<'a, MessagingRoomAuthority>;

    fn require_message<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a MessagingFilesActor,
        room_id: &'a str,
        message_id: &'a str,
    ) -> MessagingFilesFuture<'a, ()>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MessagingFilesActor {
    pub company_id: CompanyId,
    pub user_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MessagingRoomAuthority {
    pub company_id: CompanyId,
    pub room_id: String,
    pub version: i64,
}

fn room_matches(authority: &MessagingRoomAuthority, company: &str, room_id: &str) -> bool {
    authority.company_id.as_str() == company && authority.room_id == room_id
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MessagingFileVariant {
    Original,
    Preview,
}

impl MessagingFileVariant {
    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        match value {
            "original" => Ok(Self::Original),
            "preview" => Ok(Self::Preview),
            _ => Err(BusinessError::invalid(
                "MESSAGING_INPUT_INVALID",
                "Choose an original or preview file.",
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Preview => "preview",
        }
    }
}

pub struct MessagingSource<'a> {
    pub source_state: Option<&'a str>,
    pub scanned_at: Option<i64>,
    pub scanner_definition_at: Option<i64>,
    pub revoked_at: Option<i64>,
    pub destroyed_at: Option<i64>,
    pub bytes: Option<i64>,
    pub checksum_sha256: Option<&'a str>,
    pub media_type: Option<&'a str>,
}

/// Pure quarantine/scan policy shared by bind and content reads.
pub fn valid_messaging_attachment_source(source: MessagingSource<'_>) -> bool {
    let MessagingSource {
        source_state,
        scanned_at,
        scanner_definition_at,
        revoked_at,
        destroyed_at,
        bytes,
        checksum_sha256,
        media_type,
    } = source;
    source_state == Some("available")
        && scanned_at.is_some()
        && scanner_definition_at.is_some()
        && revoked_at.is_none()
        && destroyed_at.is_none()
        && bytes.is_some_and(|value| (1..=MAX_MESSAGING_FILE_BYTES as i64).contains(&value))
        && checksum_sha256.is_some_and(|value| {
            value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        && media_type.is_some_and(|value| !value.is_empty())
}

fn valid_command(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn command_key(
    headers: &HeaderMap,
    host: &str,
    holding_slug: &str,
    room_id: &str,
    message_id: Option<&str>,
    set_ids: &[String],
) -> String {
    if let Some(key) = headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .filter(|value| valid_command(value))
    {
        return format!("messaging-attachment-{key}");
    }
    let mut sorted = set_ids.to_vec();
    sorted.sort();
    let material = format!(
        "{host}\0{holding_slug}\0{room_id}\0{}\0{}",
        message_id.unwrap_or_default(),
        sorted.join("\0")
    );
    format!(
        "messaging-attachment-{}",
        &hex::encode(Sha256::digest(material.as_bytes()))[..32]
    )
}

fn event_id(command: &str, set_id: &str) -> String {
    format!(
        "attachment-bind-{}",
        &hex::encode(Sha256::digest(format!("{command}\0{set_id}").as_bytes()))[..32]
    )
}

/// Files-owned Messaging attachment adapter. Session/audience resolution is
/// supplied by composition through [`MessagingFilesAudience`]; the port owns
/// only Files ledger checks, binding and the bounded byte read. Upload is
/// bound only by [`PgMessagingFiles::with_upload_ports`].
pub struct PgMessagingFiles<A, S> {
    unit: PgUnitOfWork,
    audience: Arc<A>,
    store: Arc<S>,
    writer: Option<Arc<dyn MessagingQuarantineWriter>>,
    scanner: Option<Arc<dyn MessagingMalwareScanner>>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl<A, S> PgMessagingFiles<A, S>
where
    A: MessagingFilesAudience + 'static,
    S: OriginalByteStore + 'static,
{
    pub fn new(
        pool: DatabasePool,
        audience: Arc<A>,
        store: Arc<S>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            unit: PgUnitOfWork::new(pool),
            audience,
            store,
            writer: None,
            scanner: None,
            clock,
        }
    }

    /// Bind quarantined byte publication and synchronous malware scanning
    /// for [`MessagingFilesPort::upload`]. Replay of a completed upload does
    /// not require either port.
    pub fn with_upload_ports(
        pool: DatabasePool,
        audience: Arc<A>,
        store: Arc<S>,
        writer: Arc<dyn MessagingQuarantineWriter>,
        scanner: Arc<dyn MessagingMalwareScanner>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            unit: PgUnitOfWork::new(pool),
            audience,
            store,
            writer: Some(writer),
            scanner: Some(scanner),
            clock,
        }
    }
}

impl<A, S> MessagingFilesPort for PgMessagingFiles<A, S>
where
    A: MessagingFilesAudience + 'static,
    S: OriginalByteStore + 'static,
{
    fn bind<'a>(
        &'a self,
        request: MessagingFilesBindRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingFileBinding> {
        Box::pin(async move {
            let host = request.host.to_owned();
            let holding_slug = request.holding_slug.to_owned();
            let headers = request.headers.clone();
            let room_id = request.room_id.to_owned();
            let set_ids = request.attachment_set_ids.to_vec();
            let message_id = request.message_id.map(str::to_owned);
            let audience = Arc::clone(&self.audience);
            let now = self.clock.now().get();
            let unit = self.unit.clone();
            unit.run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    bind_attachment(
                        connection,
                        audience.as_ref(),
                        &host,
                        &holding_slug,
                        &headers,
                        &room_id,
                        &set_ids,
                        message_id.as_deref(),
                        now,
                    )
                    .await
                })
            })
            .await
            .map_err(business)
        })
    }

    fn content<'a>(
        &'a self,
        request: MessagingFilesContentRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingFileContent> {
        Box::pin(async move {
            let host = request.host.to_owned();
            let holding_slug = request.holding_slug.to_owned();
            let headers = request.headers.clone();
            let file_id = request.file_id.to_owned();
            let variant = MessagingFileVariant::parse(request.variant)?;
            let audience = Arc::clone(&self.audience);
            let store = Arc::clone(&self.store);
            let now = self.clock.now().get();
            let unit = self.unit.clone();
            unit.run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    read_content(
                        connection,
                        audience.as_ref(),
                        store.as_ref(),
                        &host,
                        &holding_slug,
                        &headers,
                        &file_id,
                        variant,
                        now,
                    )
                    .await
                })
            })
            .await
            .map_err(business)
        })
    }

    fn upload<'a>(
        &'a self,
        request: MessagingFilesUploadRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingFileUploadReceipt> {
        Box::pin(async move {
            let validated = validate_messaging_upload(
                request.file_id,
                request.name,
                request.media_type,
                request.body,
            )?;
            let host = request.host.to_owned();
            let holding_slug = request.holding_slug.to_owned();
            let headers = request.headers.clone();
            let room_id = request.room_id.to_owned();
            let file_id = request.file_id.to_owned();
            let media_type = request.media_type.to_owned();
            let body = request.body.to_vec();
            let audience = Arc::clone(&self.audience);
            let writer = self.writer.clone();
            let scanner = self.scanner.clone();
            let now = self.clock.now().get();
            let unit = self.unit.clone();
            unit.run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    upload_attachment(
                        connection,
                        audience.as_ref(),
                        writer.as_deref(),
                        scanner.as_deref(),
                        &host,
                        &holding_slug,
                        &headers,
                        &room_id,
                        &file_id,
                        &media_type,
                        &body,
                        &validated,
                        now,
                    )
                    .await
                })
            })
            .await
            .map_err(business)
        })
    }
}

struct ExistingSource {
    checksum_sha256: String,
    source_state: String,
    object_key: String,
    bytes: i64,
    media_type: String,
    scanned_at: Option<i64>,
    scanner_definition_at: Option<i64>,
    revoked_at: Option<i64>,
    destroyed_at: Option<i64>,
}

type TxError = PgTransactionError<BusinessError>;

async fn load_source(
    c: &mut PgConnection,
    company: &str,
    source_id: &str,
) -> Result<Option<ExistingSource>, TxError> {
    let row = sqlx::query(
        "SELECT checksum_sha256,source_state,object_key,bytes,media_type,scanned_at,\
         scanner_definition_at,revoked_at,destroyed_at FROM attachments \
         WHERE id=$1 AND company_id=$2",
    )
    .bind(source_id)
    .bind(company)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.as_ref().map(|row| ExistingSource {
        checksum_sha256: row.get("checksum_sha256"),
        source_state: row.get("source_state"),
        object_key: row.get("object_key"),
        bytes: row.get("bytes"),
        media_type: row.get("media_type"),
        scanned_at: row.get("scanned_at"),
        scanner_definition_at: row.get("scanner_definition_at"),
        revoked_at: row.get("revoked_at"),
        destroyed_at: row.get("destroyed_at"),
    }))
}

struct ExistingIntent {
    attachment_set_id: Option<String>,
    attachment_link_id: Option<String>,
    status: String,
    original_name: String,
    media_type: String,
    declared_bytes: i64,
    owner_type: String,
    owner_id: String,
    purpose: String,
    revision: i64,
}

fn upload_intent_matches(
    intent: &ExistingIntent,
    set_id: &str,
    link_id: &str,
    room_id: &str,
    name: &str,
    media_type: &str,
    bytes: i64,
) -> bool {
    intent.attachment_set_id.as_deref() == Some(set_id)
        && intent.attachment_link_id.as_deref() == Some(link_id)
        && intent.owner_type == "messaging_room"
        && intent.owner_id == room_id
        && intent.purpose == "message_attachment"
        && intent.original_name == name
        && intent.media_type == media_type
        && intent.declared_bytes == bytes
}

async fn load_intent(
    c: &mut PgConnection,
    company: &str,
    user: &str,
    upload_id: &str,
) -> Result<Option<ExistingIntent>, TxError> {
    let row = sqlx::query(
        "SELECT attachment_set_id,attachment_link_id,status,original_name,media_type,\
         declared_bytes,owner_type,owner_id,purpose,revision FROM upload_intents \
         WHERE id=$1 AND company_id=$2 AND created_by=$3",
    )
    .bind(upload_id)
    .bind(company)
    .bind(user)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.as_ref().map(|row| ExistingIntent {
        attachment_set_id: row.get("attachment_set_id"),
        attachment_link_id: row.get("attachment_link_id"),
        status: row.get("status"),
        original_name: row.get("original_name"),
        media_type: row.get("media_type"),
        declared_bytes: row.get("declared_bytes"),
        owner_type: row.get("owner_type"),
        owner_id: row.get("owner_id"),
        purpose: row.get("purpose"),
        revision: row.get("revision"),
    }))
}

struct ExistingSet {
    target_type: String,
    target_id: String,
    component_kind: String,
    component_ref: Option<String>,
    purpose_key: String,
    expected_target_version: i64,
    policy_version: i64,
    state: String,
    created_by: String,
    max_files: i64,
}

async fn load_set(
    c: &mut PgConnection,
    company: &str,
    set_id: &str,
) -> Result<Option<ExistingSet>, TxError> {
    let row = sqlx::query(
        "SELECT target_type,target_id,component_kind,component_ref,purpose_key,\
         expected_target_version,policy_version,state,created_by,max_files \
         FROM attachment_sets WHERE id=$1 AND company_id=$2",
    )
    .bind(set_id)
    .bind(company)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.as_ref().map(|row| ExistingSet {
        target_type: row.get("target_type"),
        target_id: row.get("target_id"),
        component_kind: row.get("component_kind"),
        component_ref: row.get("component_ref"),
        purpose_key: row.get("purpose_key"),
        expected_target_version: row.get("expected_target_version"),
        policy_version: row.get("policy_version"),
        state: row.get("state"),
        created_by: row.get("created_by"),
        max_files: row.get("max_files"),
    }))
}

async fn recorded_set_id(
    c: &mut PgConnection,
    company: &str,
    user: &str,
    requested: &str,
) -> Result<Option<String>, TxError> {
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT s.id FROM attachment_sets s WHERE s.company_id=$1 \
         AND (s.id=$2 OR s.id=(SELECT e.set_id FROM attachment_events e \
           WHERE e.id=$3 AND e.company_id=$1 AND e.actor_id=$4 AND e.action='set.reused' \
             AND (e.details_json::jsonb->>'requestedSetId')=$2)) LIMIT 1",
    )
    .bind(company)
    .bind(requested)
    .bind(format!("set-alias-{requested}"))
    .bind(user)
    .fetch_optional(&mut *c)
    .await?)
}

fn upload_receipt(
    file_id: &str,
    set_id: &str,
    link_id: &str,
    source_id: &str,
    state: &str,
) -> MessagingFileUploadReceipt {
    MessagingFileUploadReceipt {
        id: file_id.to_owned(),
        attachment_set_id: set_id.to_owned(),
        attachment_link_id: link_id.to_owned(),
        source_id: source_id.to_owned(),
        state: state.to_owned(),
    }
}

#[allow(clippy::too_many_arguments)]
async fn insert_messaging_file(
    c: &mut PgConnection,
    actor: &MessagingFilesActor,
    room_id: &str,
    file_id: &str,
    validated: &ValidatedMessagingUpload,
    media_type: &str,
    byte_length: i64,
    object_key: &str,
    checksum_sha256: &str,
    set_id: &str,
    link_id: &str,
    source_id: &str,
    now: i64,
) -> Result<(), TxError> {
    let written = sqlx::query(
        "INSERT INTO messaging_files(id,room_id,created_by,original_name,media_type,bytes,\
         object_key,checksum,created_at,attachment_set_id,attachment_link_id,attachment_source_id) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    )
    .bind(file_id)
    .bind(room_id)
    .bind(actor.user_id.as_str())
    .bind(&validated.name)
    .bind(media_type)
    .bind(byte_length)
    .bind(object_key)
    .bind(checksum_sha256)
    .bind(now)
    .bind(set_id)
    .bind(link_id)
    .bind(source_id)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if written != 1 {
        return Err(changed().into());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn upload_attachment<A: MessagingFilesAudience>(
    c: &mut PgConnection,
    audience: &A,
    writer: Option<&dyn MessagingQuarantineWriter>,
    scanner: Option<&dyn MessagingMalwareScanner>,
    host: &str,
    holding_slug: &str,
    headers: &HeaderMap,
    room_id: &str,
    file_id: &str,
    media_type: &str,
    body: &[u8],
    validated: &ValidatedMessagingUpload,
    now: i64,
) -> Result<MessagingFileUploadReceipt, TxError> {
    if !(0..=9_007_199_254_740_991).contains(&now) || now.checked_add(UPLOAD_DRAFT_MS).is_none() {
        return Err(BusinessError::invalid(
            "MESSAGING_INPUT_INVALID",
            "Choose a valid file upload.",
        )
        .into());
    }
    lock_write_sources(c).await?;
    let actor = audience.current(c, host, holding_slug, headers).await?;
    let room = audience.room_authority(c, &actor, room_id, true).await?;
    if !room_matches(&room, actor.company_id.as_str(), room_id) {
        return Err(not_found().into());
    }
    let room_version = room.version;
    audience.require_room(c, &actor, room_id).await?;
    let company = actor.company_id.as_str();
    let ids = messaging_upload_ids(company, &actor.user_id, file_id);
    let byte_length = body.len() as i64;
    let intent = load_intent(c, company, &actor.user_id, &ids.upload_intent_id).await?;
    // Resolve the recorded set (stable id or its `set.reused` alias) before
    // replay checks; a reused draft keeps its actual id in the receipt.
    let mut set_id = ids.attachment_set_id.clone();
    if let Some(intent_set) = intent
        .as_ref()
        .and_then(|intent| intent.attachment_set_id.clone())
    {
        set_id = intent_set;
    } else if let Some(actual) = recorded_set_id(c, company, &actor.user_id, &set_id).await? {
        set_id = actual;
    }
    let file_row = sqlx::query(
        "SELECT room_id,created_by,original_name,media_type,bytes,checksum,object_key,\
         attachment_set_id,attachment_link_id,attachment_source_id \
         FROM messaging_files WHERE id=$1",
    )
    .bind(file_id)
    .fetch_optional(&mut *c)
    .await?;
    if let Some(file) = &file_row {
        let stored_set: Option<String> = file.get("attachment_set_id");
        let matches = file.get::<String, _>("room_id") == room_id
            && file.get::<String, _>("created_by") == actor.user_id
            && file.get::<String, _>("original_name") == validated.name
            && file.get::<String, _>("media_type") == media_type
            && file.get::<i64, _>("bytes") == byte_length
            && file.get::<String, _>("checksum") == validated.checksum_sha256
            && file
                .get::<Option<String>, _>("attachment_link_id")
                .as_deref()
                == Some(ids.attachment_link_id.as_str())
            && file
                .get::<Option<String>, _>("attachment_source_id")
                .as_deref()
                == Some(ids.source_id.as_str())
            && (stored_set.is_none() || stored_set.as_deref() == Some(set_id.as_str()));
        if !matches {
            return Err(idempotency_conflict().into());
        }
        if let Some(stored) = stored_set {
            set_id = stored;
        }
        let source = load_source(c, company, &ids.source_id)
            .await?
            .ok_or_else(changed)?;
        if source.object_key != file.get::<String, _>("object_key")
            || !valid_messaging_attachment_source(
                MessagingSource {
                    source_state: Some(&source.source_state),
                    scanned_at: source.scanned_at,
                    scanner_definition_at: source.scanner_definition_at,
                    revoked_at: source.revoked_at,
                    destroyed_at: source.destroyed_at,
                    bytes: Some(source.bytes),
                    checksum_sha256: Some(&source.checksum_sha256),
                    media_type: Some(&source.media_type),
                },
            )
        {
            return Err(changed().into());
        }
        return Ok(upload_receipt(
            file_id,
            &set_id,
            &ids.attachment_link_id,
            &ids.source_id,
            &source.source_state,
        ));
    }
    let existing_source = load_source(c, company, &ids.source_id).await?;
    let mut settle_existing = false;
    if let Some(source) = &existing_source {
        if source.checksum_sha256 != validated.checksum_sha256
            || source.bytes != byte_length
            || source.media_type != media_type
        {
            return Err(upload_conflict().into());
        }
        match source.source_state.as_str() {
            "available" => {
                let intent_matches = intent.as_ref().is_some_and(|intent| {
                    upload_intent_matches(
                        intent,
                        &set_id,
                        &ids.attachment_link_id,
                        room_id,
                        &validated.name,
                        media_type,
                        byte_length,
                    )
                });
                if !intent_matches
                    || !valid_messaging_attachment_source(
                        MessagingSource {
                            source_state: Some(&source.source_state),
                            scanned_at: source.scanned_at,
                            scanner_definition_at: source.scanner_definition_at,
                            revoked_at: source.revoked_at,
                            destroyed_at: source.destroyed_at,
                            bytes: Some(source.bytes),
                            checksum_sha256: Some(&source.checksum_sha256),
                            media_type: Some(&source.media_type),
                        },
                    )
                {
                    return Err(changed().into());
                }
                insert_messaging_file(
                    c,
                    &actor,
                    room_id,
                    file_id,
                    validated,
                    media_type,
                    byte_length,
                    &source.object_key,
                    &source.checksum_sha256,
                    &set_id,
                    &ids.attachment_link_id,
                    &ids.source_id,
                    now,
                )
                .await?;
                return Ok(upload_receipt(
                    file_id,
                    &set_id,
                    &ids.attachment_link_id,
                    &ids.source_id,
                    &source.source_state,
                ));
            }
            "malware_rejected" => return Err(scan_rejected().into()),
            "quarantined" | "scanning" | "scan_error" => settle_existing = true,
            _ => return Err(changed().into()),
        }
    }
    if let Some(intent) = &intent {
        let matches = upload_intent_matches(
            intent,
            &set_id,
            &ids.attachment_link_id,
            room_id,
            &validated.name,
            media_type,
            byte_length,
        );
        if !matches {
            return Err(idempotency_conflict().into());
        }
        if existing_source.is_none() && intent.status != "pending" {
            return Err(changed().into());
        }
    }
    let Some(scanner) = scanner else {
        return Err(scanner_unavailable().into());
    };
    let Some(writer) = writer else {
        return Err(unavailable().into());
    };
    scanner
        .require_ready(now)
        .await
        .map_err(|_| TxError::from(scanner_unavailable()))?;
    let (engine, definition_updated_at) = match scanner
        .scan(body, now)
        .await
        .map_err(|_| TxError::from(scan_unavailable()))?
    {
        MessagingScanOutcome::Clean {
            engine,
            definition_updated_at,
        } => (engine, definition_updated_at),
        MessagingScanOutcome::Infected { .. } => return Err(scan_rejected().into()),
    };
    let object_key = existing_source.as_ref().map_or_else(
        || ids.object_key.clone(),
        |source| source.object_key.clone(),
    );
    writer
        .publish(
            &object_key,
            body,
            media_type,
            &validated.checksum_sha256,
            now,
        )
        .await
        .map_err(|_| TxError::from(unavailable()))?;
    let revision = intent.as_ref().map_or(1, |intent| intent.revision);
    if settle_existing {
        let updated = sqlx::query(
            "UPDATE attachments SET source_state='available',scanned_at=$1,\
             scanner_definition_at=$2,detected_media_type=$3 \
             WHERE id=$4 AND company_id=$5 AND source_state IN ('quarantined','scanning','scan_error')",
        )
        .bind(now)
        .bind(definition_updated_at)
        .bind(media_type)
        .bind(&ids.source_id)
        .bind(company)
        .execute(&mut *c)
        .await?
        .rows_affected();
        if updated != 1 {
            return Err(changed().into());
        }
        let updated = sqlx::query(
            "UPDATE upload_intents SET status='ready',actual_bytes=$1,checksum_sha256=$2,\
             detected_media_type=$3,final_key=$4,updated_at=$5 \
             WHERE id=$6 AND company_id=$7 AND status IN ('pending','uploaded')",
        )
        .bind(byte_length)
        .bind(&validated.checksum_sha256)
        .bind(media_type)
        .bind(&object_key)
        .bind(now)
        .bind(&ids.upload_intent_id)
        .bind(company)
        .execute(&mut *c)
        .await?
        .rows_affected();
        if updated != 1 {
            return Err(changed().into());
        }
        sqlx::query(
            "UPDATE attachment_links SET expires_at=$1 WHERE id=$2 AND set_id=$3 AND state='draft'",
        )
        .bind(now + UPLOAD_DRAFT_MS)
        .bind(&ids.attachment_link_id)
        .bind(&set_id)
        .execute(&mut *c)
        .await?;
        let settled = sqlx::query(
            "UPDATE attachment_scan_attempts SET state='clean',scanner_engine=$1,\
             scanner_definition_at=$2,result_code='OK',completed_at=$3 \
             WHERE attachment_id=$4 AND state='pending'",
        )
        .bind(&engine)
        .bind(definition_updated_at)
        .bind(now)
        .bind(&ids.source_id)
        .execute(&mut *c)
        .await?
        .rows_affected();
        if settled == 0 {
            let inserted = sqlx::query(
                "INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,\
                 scanner_engine,scanner_definition_at,result_code,created_at,completed_at) \
                 SELECT $1,$2,COALESCE((SELECT max(attempt) FROM attachment_scan_attempts \
                 WHERE attachment_id=$2),0)+1,'clean',$3,$4,'OK',$5,$5 \
                 WHERE COALESCE((SELECT max(attempt) FROM attachment_scan_attempts \
                 WHERE attachment_id=$2),0)<12",
            )
            .bind(format!("attachment-scan-{}", uuid::Uuid::new_v4()))
            .bind(&ids.source_id)
            .bind(&engine)
            .bind(definition_updated_at)
            .bind(now)
            .execute(&mut *c)
            .await?
            .rows_affected();
            if inserted != 1 {
                return Err(changed().into());
            }
        }
        let details = serde_json::json!({
            "engine": engine,
            "definitionUpdatedAt": definition_updated_at,
            "preview": false,
        })
        .to_string()
        .replace('<', "\\u003c");
        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,\
             action,details_json,created_at) VALUES($1,$2,$3,$4,$5,'system:jobs','scan.available',$6,$7)",
        )
        .bind(format!("attachment-event-{}", uuid::Uuid::new_v4()))
        .bind(company)
        .bind(&ids.source_id)
        .bind(&ids.attachment_link_id)
        .bind(&set_id)
        .bind(details)
        .bind(now)
        .execute(&mut *c)
        .await?;
    } else {
        complete_fresh_upload(
            c,
            &actor,
            room_id,
            file_id,
            media_type,
            validated,
            byte_length,
            &ids,
            &mut set_id,
            intent.as_ref(),
            room_version,
            &engine,
            definition_updated_at,
            &object_key,
            revision,
            now,
        )
        .await?;
    }
    let source_row = sqlx::query(
        "SELECT object_key,checksum_sha256 FROM attachments WHERE id=$1 AND company_id=$2",
    )
    .bind(&ids.source_id)
    .bind(company)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(source_unavailable)?;
    let source_object_key: String = source_row.get("object_key");
    let source_checksum: String = source_row.get("checksum_sha256");
    if source_checksum != validated.checksum_sha256 || source_object_key != object_key {
        return Err(changed().into());
    }
    insert_messaging_file(
        c,
        &actor,
        room_id,
        file_id,
        validated,
        media_type,
        byte_length,
        &source_object_key,
        &source_checksum,
        &set_id,
        &ids.attachment_link_id,
        &ids.source_id,
        now,
    )
    .await?;
    audience.require_room(c, &actor, room_id).await?;
    Ok(upload_receipt(
        file_id,
        &set_id,
        &ids.attachment_link_id,
        &ids.source_id,
        "available",
    ))
}

#[allow(clippy::too_many_arguments)]
async fn complete_fresh_upload(
    c: &mut PgConnection,
    actor: &MessagingFilesActor,
    room_id: &str,
    file_id: &str,
    media_type: &str,
    validated: &ValidatedMessagingUpload,
    byte_length: i64,
    ids: &MessagingUploadIds,
    set_id: &mut String,
    intent: Option<&ExistingIntent>,
    room_version: i64,
    engine: &str,
    definition_updated_at: i64,
    object_key: &str,
    revision: i64,
    now: i64,
) -> Result<(), TxError> {
    let company = actor.company_id.as_str();
    let user = actor.user_id.as_str();
    let mut max_files = UPLOAD_MAX_FILES;
    let existing_set = load_set(c, company, set_id).await?;
    if let Some(set) = &existing_set {
        let matches = set.target_type == "messaging_room"
            && set.target_id == room_id
            && set.component_kind == "message"
            && set.component_ref.as_deref() == Some(file_id)
            && set.purpose_key == "message_attachment"
            && set.expected_target_version == room_version
            && set.policy_version == 1
            && set.created_by == user;
        if !matches {
            return Err(idempotency_conflict().into());
        }
        if set.state != "draft" {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "ATTACHMENT_SET_LOCKED",
                "This file set is already bound or closed.",
            )
            .into());
        }
        let compatible: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM attachment_events WHERE set_id=$1 AND company_id=$2 \
             AND action='set.created' \
             AND COALESCE((details_json::jsonb->>'compatibilityAdapter')::boolean,false)=true)",
        )
        .bind(set_id.as_str())
        .bind(company)
        .fetch_one(&mut *c)
        .await?;
        if !compatible {
            return Err(idempotency_conflict().into());
        }
        max_files = set.max_files;
    } else if intent.is_some() {
        return Err(changed().into());
    } else {
        let reusable: Option<String> = sqlx::query_scalar(
            "SELECT candidate.id FROM attachment_sets candidate \
             WHERE candidate.company_id=$1 AND candidate.target_type='messaging_room' \
               AND candidate.target_id=$2 AND candidate.component_kind='message' \
               AND candidate.component_ref=$3 AND candidate.purpose_key='message_attachment' \
               AND candidate.expected_target_version=$4 AND candidate.created_by=$5 \
               AND candidate.state='draft' AND candidate.policy_version=1 \
               AND EXISTS(SELECT 1 FROM attachment_events event WHERE event.set_id=candidate.id \
                 AND event.company_id=candidate.company_id AND event.action='set.created' \
                 AND COALESCE((event.details_json::jsonb->>'compatibilityAdapter')::boolean,false)=true) \
             ORDER BY candidate.created_at,candidate.id LIMIT 1",
        )
        .bind(company)
        .bind(room_id)
        .bind(file_id)
        .bind(room_version)
        .bind(user)
        .fetch_optional(&mut *c)
        .await?;
        if let Some(actual) = reusable {
            let aliased = sqlx::query(
                "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) \
                 SELECT $1,company_id,id,$2,'set.reused',$3,$4 FROM attachment_sets \
                 WHERE id=$5 AND company_id=$6 AND created_by=$2 AND state='draft'",
            )
            .bind(format!("set-alias-{}", ids.attachment_set_id))
            .bind(user)
            .bind(serde_json::json!({"requestedSetId": ids.attachment_set_id.as_str()}).to_string())
            .bind(now)
            .bind(&actual)
            .bind(company)
            .execute(&mut *c)
            .await?
            .rows_affected();
            if aliased != 1 {
                return Err(changed().into());
            }
            if let Some(set) = load_set(c, company, &actual).await? {
                max_files = set.max_files;
            }
            *set_id = actual;
        } else {
            let audience =
                serde_json::json!({"classification": "confidential", "policyVersion": 1})
                    .to_string();
            sqlx::query(
                "INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,\
                 target_id,component_kind,component_ref,purpose_key,expected_target_version,\
                 policy_version,classification,audience_json,retention_policy_key,\
                 retention_policy_version,retain_until,destruction_mode,required_count,max_files,\
                 state,created_by,created_at,updated_at) \
                 VALUES($1,$2,NULL,NULL,'messaging_room',$3,'message',$4,'message_attachment',$5,1,\
                 'confidential',$6,NULL,NULL,NULL,NULL,0,$7,'draft',$8,$9,$9)",
            )
            .bind(set_id.as_str())
            .bind(company)
            .bind(room_id)
            .bind(file_id)
            .bind(room_version)
            .bind(audience)
            .bind(UPLOAD_MAX_FILES)
            .bind(user)
            .bind(now)
            .execute(&mut *c)
            .await?;
            let details = serde_json::json!({
                "targetType": "messaging_room",
                "targetId": room_id,
                "purposeKey": "message_attachment",
                "expectedTargetVersion": room_version,
                "compatibilityAdapter": true,
            })
            .to_string()
            .replace('<', "\\u003c");
            sqlx::query(
                "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,\
                 created_at) VALUES($1,$2,$3,$4,'set.created',$5,$6)",
            )
            .bind(format!("attachment-event-{}", uuid::Uuid::new_v4()))
            .bind(company)
            .bind(set_id.as_str())
            .bind(user)
            .bind(details)
            .bind(now)
            .execute(&mut *c)
            .await?;
        }
    }
    if intent.is_none() {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_links WHERE set_id=$1 AND state IN ('draft','bound')",
        )
        .bind(set_id.as_str())
        .fetch_one(&mut *c)
        .await?;
        if count >= max_files {
            return Err(BusinessError::invalid(
                "ATTACHMENT_LIMIT",
                "This file set accepts at most 10 files.",
            )
            .into());
        }
        let used: i64 = sqlx::query_scalar(
            "SELECT COALESCE(sum(bytes),0)::bigint FROM attachment_storage_ledger \
             WHERE company_id=$1 AND state IN ('reserved','stored')",
        )
        .bind(company)
        .fetch_one(&mut *c)
        .await?;
        let pending: i64 = sqlx::query_scalar(
            "SELECT COALESCE(sum(declared_bytes),0)::bigint FROM upload_intents \
             WHERE company_id=$1 AND status='pending' AND expires_at>$2",
        )
        .bind(company)
        .bind(now)
        .fetch_one(&mut *c)
        .await?;
        let limit: i64 =
            sqlx::query_scalar("SELECT storage_bytes FROM beta_policy WHERE company_id=$1")
                .bind(company)
                .fetch_optional(&mut *c)
                .await?
                .unwrap_or(9_007_199_254_740_991);
        if messaging_storage_quota_exceeded(used, pending, byte_length, limit) {
            return Err(
                BusinessError::invalid("STORAGE_QUOTA", "Company file storage is full.").into(),
            );
        }
        sqlx::query(
            "INSERT INTO attachment_links(id,set_id,caption,state,supersedes_link_id,created_by,\
             created_at,expires_at) VALUES($1,$2,NULL,'draft',NULL,$3,$4,$5)",
        )
        .bind(&ids.attachment_link_id)
        .bind(set_id.as_str())
        .bind(user)
        .bind(now)
        .bind(now + UPLOAD_DRAFT_MS)
        .execute(&mut *c)
        .await?;
        sqlx::query(
            "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,\
             declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,revision,status,\
             created_by,expires_at,created_at,updated_at,owner_version,attachment_set_id,\
             attachment_link_id,company_id,detected_media_type,quarantine_key) \
             VALUES($1,'messaging_room',$2,'message_attachment',$3,$4,$5,$5,$6,$7,$7,1,'ready',\
             $8,$9,$10,$10,$11,$12,$13,$14,$4,$7)",
        )
        .bind(&ids.upload_intent_id)
        .bind(room_id)
        .bind(&validated.name)
        .bind(media_type)
        .bind(byte_length)
        .bind(&validated.checksum_sha256)
        .bind(object_key)
        .bind(user)
        .bind(now + UPLOAD_RESERVATION_MS)
        .bind(now)
        .bind(room_version)
        .bind(set_id.as_str())
        .bind(&ids.attachment_link_id)
        .bind(company)
        .execute(&mut *c)
        .await?;
        sqlx::query("UPDATE attachment_links SET upload_intent_id=$1 WHERE id=$2 AND set_id=$3")
            .bind(&ids.upload_intent_id)
            .bind(&ids.attachment_link_id)
            .bind(set_id.as_str())
            .execute(&mut *c)
            .await?;
        let details = serde_json::json!({
            "filename": validated.name.as_str(),
            "mediaType": media_type,
            "bytes": byte_length,
        })
        .to_string()
        .replace('<', "\\u003c");
        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,link_id,set_id,actor_id,action,\
             details_json,created_at) VALUES($1,$2,$3,$4,$5,'file.reserved',$6,$7)",
        )
        .bind(format!("attachment-event-{}", uuid::Uuid::new_v4()))
        .bind(company)
        .bind(&ids.attachment_link_id)
        .bind(set_id.as_str())
        .bind(user)
        .bind(details)
        .bind(now)
        .execute(&mut *c)
        .await?;
    }
    sqlx::query(
        "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,\
         original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,\
         detected_media_type,source_state,scanned_at,scanner_definition_at) \
         VALUES($1,$2,'messaging_room',$3,'message_attachment',$4,$5,$6,$7,$8,$9,$10,$11,$12,$7,\
         'available',$13,$14)",
    )
    .bind(&ids.source_id)
    .bind(&ids.upload_intent_id)
    .bind(room_id)
    .bind(object_key)
    .bind(revision)
    .bind(&validated.name)
    .bind(media_type)
    .bind(byte_length)
    .bind(&validated.checksum_sha256)
    .bind(user)
    .bind(now)
    .bind(company)
    .bind(now)
    .bind(definition_updated_at)
    .execute(&mut *c)
    .await?;
    let linked = sqlx::query(
        "UPDATE attachment_links SET attachment_id=$1 WHERE id=$2 AND set_id=$3 \
         AND state='draft' AND attachment_id IS NULL",
    )
    .bind(&ids.source_id)
    .bind(&ids.attachment_link_id)
    .bind(set_id.as_str())
    .execute(&mut *c)
    .await?
    .rows_affected();
    if linked != 1 {
        return Err(changed().into());
    }
    sqlx::query(
        "INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,scanner_engine,\
         scanner_definition_at,result_code,created_at,completed_at) \
         VALUES($1,$2,1,'clean',$3,$4,'OK',$5,$5)",
    )
    .bind(format!("attachment-scan-{}", uuid::Uuid::new_v4()))
    .bind(&ids.source_id)
    .bind(engine)
    .bind(definition_updated_at)
    .bind(now)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,object_key,\
         bytes,state,created_at) VALUES($1,$2,$3,'original',$4,$5,'stored',$6)",
    )
    .bind(format!("attachment-storage-{}", uuid::Uuid::new_v4()))
    .bind(company)
    .bind(&ids.source_id)
    .bind(object_key)
    .bind(byte_length)
    .bind(now)
    .execute(&mut *c)
    .await?;
    for (action, actor_id, details) in [
        (
            "file.quarantined",
            user,
            serde_json::json!({
                "checksum": validated.checksum_sha256.as_str(),
                "bytes": byte_length,
                "detectedMediaType": media_type,
            })
            .to_string()
            .replace('<', "\\u003c"),
        ),
        (
            "scan.available",
            "system:jobs",
            serde_json::json!({
                "engine": engine,
                "definitionUpdatedAt": definition_updated_at,
                "preview": false,
            })
            .to_string()
            .replace('<', "\\u003c"),
        ),
    ] {
        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,\
             action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(format!("attachment-event-{}", uuid::Uuid::new_v4()))
        .bind(company)
        .bind(&ids.source_id)
        .bind(&ids.attachment_link_id)
        .bind(set_id.as_str())
        .bind(actor_id)
        .bind(action)
        .bind(details)
        .bind(now)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn bind_attachment<A: MessagingFilesAudience>(
    c: &mut PgConnection,
    audience: &A,
    host: &str,
    holding_slug: &str,
    headers: &HeaderMap,
    room_id: &str,
    set_ids: &[String],
    message_id: Option<&str>,
    now: i64,
) -> Result<MessagingFileBinding, PgTransactionError<BusinessError>> {
    if set_ids.is_empty()
        || set_ids.len() > 10
        || set_ids
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != set_ids.len()
        || !(0..=9_007_199_254_740_991).contains(&now)
    {
        return Err(BusinessError::invalid(
            "MESSAGING_INPUT_INVALID",
            "Choose current attachment sets to bind.",
        )
        .into());
    }
    lock_write_sources(c).await?;
    let actor = audience.current(c, host, holding_slug, headers).await?;
    let room = audience.room_authority(c, &actor, room_id, false).await?;
    if !room_matches(&room, actor.company_id.as_str(), room_id) {
        return Err(not_found().into());
    }
    let room_version = room.version;
    audience.require_room(c, &actor, room_id).await?;
    if let Some(message_id) = message_id {
        audience.require_message(c, &actor, room_id, message_id).await?;
    }
    let sets = sqlx::query(
        "SELECT id,component_ref,expected_target_version,policy_version FROM attachment_sets \
         WHERE id=ANY($1) AND company_id=$2 AND target_type='messaging_room' AND target_id=$3 \
         AND component_kind='message' AND purpose_key='message_attachment' \
         AND state='draft' AND policy_version=1",
    )
    .bind(set_ids)
    .bind(actor.company_id.as_str())
    .bind(room_id)
    .fetch_all(&mut *c)
    .await?;
    if sets.len() != set_ids.len() {
        return Err(changed().into());
    }
    let mut files = Vec::with_capacity(sets.len());
    for set in &sets {
        let set_id: String = set.get("id");
        let component_ref: Option<String> = set.get("component_ref");
        let expected_version: i64 = set.get("expected_target_version");
        let component_ref = component_ref.ok_or_else(changed)?;
        if expected_version != room_version {
            return Err(changed().into());
        }
        let links = sqlx::query(
            "SELECT l.id,l.attachment_id,l.state link_state,a.source_state,a.checksum_sha256,\
             a.media_type,a.bytes,a.revoked_at,a.destroyed_at,a.scanned_at,a.scanner_definition_at \
             FROM attachment_links l \
             LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=$2 \
             WHERE l.set_id=$1 ORDER BY l.created_at,l.id",
        )
        .bind(&set_id)
        .bind(actor.company_id.as_str())
        .fetch_all(&mut *c)
        .await?;
        if links.len() != 1 {
            return Err(changed().into());
        }
        let link = &links[0];
        let link_id: String = link.get("id");
        let link_state: String = link.get("link_state");
        let source_id: Option<String> = link.get("attachment_id");
        let source_id = source_id.ok_or_else(changed)?;
        if link_state != "draft"
            || !valid_messaging_attachment_source(
                MessagingSource {
                    source_state: link.get::<Option<String>, _>("source_state").as_deref(),
                    scanned_at: link.get("scanned_at"),
                    scanner_definition_at: link.get("scanner_definition_at"),
                    revoked_at: link.get("revoked_at"),
                    destroyed_at: link.get("destroyed_at"),
                    bytes: link.get("bytes"),
                    checksum_sha256: link.get::<Option<String>, _>("checksum_sha256").as_deref(),
                    media_type: link.get::<Option<String>, _>("media_type").as_deref(),
                },
            )
        {
            return Err(scan_pending().into());
        }
        let file: Option<String> = sqlx::query_scalar(
            "SELECT id FROM messaging_files WHERE id=$1 AND room_id=$2 AND created_by=$3 \
             AND attachment_set_id=$4 AND attachment_link_id=$5 AND attachment_source_id=$6 \
             AND ($7::text IS NULL OR message_id IS NULL OR message_id=$7)",
        )
        .bind(&component_ref)
        .bind(room_id)
        .bind(&actor.user_id)
        .bind(&set_id)
        .bind(&link_id)
        .bind(&source_id)
        .bind(message_id)
        .fetch_optional(&mut *c)
        .await?;
        if file.is_none() {
            return Err(changed().into());
        }
        files.push((set_id, component_ref, link_id));
    }
    let command = command_key(headers, host, holding_slug, room_id, message_id, set_ids);
    let binding_id = message_id.unwrap_or(room_id);
    for (set_id, component_ref, link_id) in &files {
        let updated = sqlx::query(
            "UPDATE attachment_links SET state='bound',bound_at=$1,binding_type='message_attachment',\
             binding_id=$2 WHERE id=$3 AND set_id=$4 AND state='draft'",
        )
        .bind(now)
        .bind(binding_id)
        .bind(link_id)
        .bind(set_id)
        .execute(&mut *c)
        .await?
        .rows_affected();
        if updated != 1 {
            return Err(changed().into());
        }
        let updated = sqlx::query(
            "UPDATE attachment_sets SET state='bound',bound_at=$1,bound_command_id=$2,\
             updated_at=$1 WHERE id=$3 AND company_id=$4 AND state='draft'",
        )
        .bind(now)
        .bind(&command)
        .bind(set_id)
        .bind(actor.company_id.as_str())
        .execute(&mut *c)
        .await?
        .rows_affected();
        if updated != 1 {
            return Err(changed().into());
        }
        if let Some(message_id) = message_id {
            let updated = sqlx::query(
                "UPDATE messaging_files SET message_id=$1 WHERE id=$2 AND room_id=$3 \
                 AND attachment_set_id=$4 AND (message_id IS NULL OR message_id=$1)",
            )
            .bind(message_id)
            .bind(component_ref)
            .bind(room_id)
            .bind(set_id)
            .execute(&mut *c)
            .await?
            .rows_affected();
            if updated != 1 {
                return Err(changed().into());
            }
        }
        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) \
             VALUES($1,$2,$3,$4,'set.bound',$5,$6)",
        )
        .bind(event_id(&command, set_id))
        .bind(actor.company_id.as_str())
        .bind(set_id)
        .bind(&actor.user_id)
        .bind(
            serde_json::json!({
                "bindingType": "message_attachment",
                "bindingId": binding_id,
                "roomId": room_id,
                "messageId": message_id,
                "fileId": component_ref,
                "linkId": link_id,
            })
            .to_string(),
        )
        .bind(now)
        .execute(&mut *c)
        .await?;
    }
    audience.require_room(c, &actor, room_id).await?;
    Ok(MessagingFileBinding {
        id: binding_id.to_owned(),
        version: room_version,
        status: "bound",
    })
}

#[allow(clippy::too_many_arguments)]
async fn read_content<A: MessagingFilesAudience, S: OriginalByteStore>(
    c: &mut PgConnection,
    audience: &A,
    store: &S,
    host: &str,
    holding_slug: &str,
    headers: &HeaderMap,
    file_id: &str,
    variant: MessagingFileVariant,
    now: i64,
) -> Result<MessagingFileContent, PgTransactionError<BusinessError>> {
    if file_id.is_empty()
        || file_id.chars().count() > 200
        || file_id.chars().any(char::is_control)
        || !(0..=9_007_199_254_740_991).contains(&now)
    {
        return Err(not_found().into());
    }
    lock_read_sources(c).await?;
    let actor = audience
        .current_read(c, host, holding_slug, headers)
        .await?;
    let row = sqlx::query(
        "SELECT f.room_id,f.created_by,f.original_name file_name,f.media_type file_type,\
         f.bytes file_bytes,f.checksum file_checksum,f.message_id,l.id link_id,l.state link_state,\
         s.id set_id,s.state set_state,s.company_id,s.target_type,s.target_id,s.purpose_key,\
         s.component_kind,l.binding_type,l.binding_id,a.id source_id,a.source_state,\
         a.original_name,a.media_type,a.bytes,a.checksum_sha256,a.revoked_at,a.destroyed_at,\
         a.scanned_at,a.scanner_definition_at,a.object_key,a.preview_object_key,\
         a.preview_bytes,a.preview_checksum_sha256,a.preview_media_type \
         FROM messaging_files f \
         JOIN attachment_links l ON l.id=f.attachment_link_id \
         JOIN attachment_sets s ON s.id=l.set_id AND s.id=f.attachment_set_id \
         LEFT JOIN attachments a ON a.id=l.attachment_id AND a.id=f.attachment_source_id \
           AND a.company_id=s.company_id \
         WHERE f.id=$1 AND l.attachment_id=f.attachment_source_id",
    )
    .bind(file_id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(not_found)?;
    let company: String = row.get("company_id");
    let room_id: String = row.get("room_id");
    let target_id: String = row.get("target_id");
    let target_type: String = row.get("target_type");
    let purpose_key: String = row.get("purpose_key");
    let component_kind: String = row.get("component_kind");
    let set_state: String = row.get("set_state");
    let link_state: String = row.get("link_state");
    let binding_type: Option<String> = row.get("binding_type");
    let binding_id: Option<String> = row.get("binding_id");
    let created_by: String = row.get("created_by");
    let message_id: Option<String> = row.get("message_id");
    let source_state: Option<String> = row.get("source_state");
    let scanned_at: Option<i64> = row.get("scanned_at");
    let scanner_definition_at: Option<i64> = row.get("scanner_definition_at");
    let revoked_at: Option<i64> = row.get("revoked_at");
    let destroyed_at: Option<i64> = row.get("destroyed_at");
    let source_bytes: Option<i64> = row.get("bytes");
    let source_checksum: Option<String> = row.get("checksum_sha256");
    let source_media_type: Option<String> = row.get("media_type");
    if company != actor.company_id.as_str()
        || target_type != "messaging_room"
        || target_id != room_id
        || purpose_key != "message_attachment"
        || component_kind != "message"
        || set_state != "bound"
        || link_state != "bound"
        || binding_type.as_deref() != Some("message_attachment")
        || binding_id.is_none()
        || message_id.is_none() && created_by != actor.user_id
        || !valid_messaging_attachment_source(
            MessagingSource {
                source_state: source_state.as_deref(),
                scanned_at,
                scanner_definition_at,
                revoked_at,
                destroyed_at,
                bytes: source_bytes,
                checksum_sha256: source_checksum.as_deref(),
                media_type: source_media_type.as_deref(),
            },
        )
    {
        return Err(not_found().into());
    }
    audience.require_read_room(c, &actor, &room_id).await?;
    if let Some(message_id) = message_id.as_deref() {
        audience
            .require_message(c, &actor, &room_id, message_id)
            .await?;
    }
    let (object_key, bytes, checksum, media_type, filename) = match variant {
        MessagingFileVariant::Original => {
            let object_key: Option<String> = row.get("object_key");
            let checksum: Option<String> = row.get("checksum_sha256");
            let media_type: Option<String> = row.get("media_type");
            let filename: Option<String> = row.get("original_name");
            (
                object_key.ok_or_else(not_found)?,
                source_bytes.ok_or_else(not_found)?,
                checksum.ok_or_else(not_found)?,
                media_type.ok_or_else(not_found)?,
                filename
                    .or_else(|| row.get::<Option<String>, _>("file_name"))
                    .unwrap_or_else(|| "file".into()),
            )
        }
        MessagingFileVariant::Preview => {
            let object_key: Option<String> = row.get("preview_object_key");
            let bytes: Option<i64> = row.get("preview_bytes");
            let checksum: Option<String> = row.get("preview_checksum_sha256");
            let media_type: Option<String> = row.get("preview_media_type");
            (
                object_key.ok_or_else(not_found)?,
                bytes.ok_or_else(not_found)?,
                checksum.ok_or_else(not_found)?,
                media_type.ok_or_else(not_found)?,
                row.get::<Option<String>, _>("file_name")
                    .unwrap_or_else(|| "preview".into()),
            )
        }
    };
    if !(1..=MAX_MESSAGING_FILE_BYTES as i64).contains(&bytes) {
        return Err(not_found().into());
    }
    let body = store
        .read_verified(
            &object_key,
            bytes as usize,
            &checksum,
            MAX_MESSAGING_FILE_BYTES,
        )
        .await
        .map_err(|error: BusinessError| PgTransactionError::from(error))?;
    if body.len() != bytes as usize {
        return Err(changed().into());
    }
    audience.require_read_room(c, &actor, &room_id).await?;
    sqlx::query(
        "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,\
         variant,outcome,created_at) VALUES($1,$2,$3,$4,$5,$6,'allowed',$7)",
    )
    .bind(format!("attachment-access-{}", uuid::Uuid::new_v4()))
    .bind(actor.company_id.as_str())
    .bind(
        row.get::<Option<String>, _>("source_id")
            .ok_or_else(not_found)?,
    )
    .bind(row.get::<String, _>("link_id"))
    .bind(&actor.user_id)
    .bind(variant.as_str())
    .bind(now)
    .execute(&mut *c)
    .await?;
    Ok(MessagingFileContent {
        media_type,
        filename,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE_ID: &str = "10000000-0000-4000-8000-000000000001";

    #[test]
    fn upload_validation_accepts_signed_csv_and_returns_checksum() {
        let validated =
            validate_messaging_upload(FILE_ID, "  notes.csv  ", "text/csv", b"a,b\n1,2").unwrap();
        assert_eq!(validated.name, "notes.csv");
        assert_eq!(
            validated.checksum_sha256,
            hex::encode(Sha256::digest(b"a,b\n1,2"))
        );
    }

    #[test]
    fn upload_validation_rejects_metadata_size_and_signature_before_storage() {
        let long_name = "n".repeat(256);
        let cases: Vec<(&str, &str, &str, &[u8], &str)> = vec![
            (
                "file-1",
                "notes.csv",
                "text/csv",
                b"a,b",
                "MESSAGING_INPUT_INVALID",
            ),
            (
                FILE_ID,
                "   ",
                "text/csv",
                b"a,b",
                "MESSAGING_INPUT_INVALID",
            ),
            (
                FILE_ID,
                &long_name,
                "text/csv",
                b"a,b",
                "MESSAGING_INPUT_INVALID",
            ),
            (
                FILE_ID,
                "notes.csv",
                "application/json",
                b"a,b",
                "MESSAGING_INPUT_INVALID",
            ),
            (FILE_ID, "notes.csv", "text/csv", b"", "FILE_TYPE"),
            (
                FILE_ID,
                "notes.pdf",
                "application/pdf",
                b"a,b\n1,2",
                "FILE_TYPE",
            ),
        ];
        for (id, name, media, body, code) in cases {
            assert_eq!(
                validate_messaging_upload(id, name, media, body)
                    .unwrap_err()
                    .code,
                code,
                "{id} {media}"
            );
        }
        let oversized = vec![b'a'; MAX_MESSAGING_FILE_BYTES + 1];
        assert_eq!(
            validate_messaging_upload(FILE_ID, "notes.csv", "text/csv", &oversized)
                .unwrap_err()
                .code,
            "FILE_SIZE"
        );
    }

    #[test]
    fn upload_ids_are_deterministic_and_link_to_the_intent() {
        let ids = messaging_upload_ids("company", "owner", FILE_ID);
        assert_eq!(ids, messaging_upload_ids("company", "owner", FILE_ID));
        assert_eq!(ids.command_key, format!("chat-upload-{FILE_ID}"));
        assert!(ids.attachment_set_id.starts_with("attachment-set-"));
        assert!(ids.upload_intent_id.starts_with("attachment-upload-"));
        assert_eq!(ids.attachment_set_id.len(), "attachment-set-".len() + 32);
        assert_eq!(ids.upload_intent_id.len(), "attachment-upload-".len() + 32);
        assert_eq!(
            ids.attachment_link_id,
            format!(
                "attachment-link-{}",
                &ids.upload_intent_id[ids.upload_intent_id.len() - 32..]
            )
        );
        assert_eq!(
            ids.source_id,
            format!("attachment-{}", ids.upload_intent_id)
        );
        assert_eq!(
            ids.object_key,
            format!("quarantine/{}/original", ids.upload_intent_id)
        );
        assert_ne!(ids, messaging_upload_ids("company", "other", FILE_ID));
        assert_ne!(ids, messaging_upload_ids("other", "owner", FILE_ID));
    }

    #[test]
    fn storage_quota_counts_stored_and_pending_bytes() {
        assert!(!messaging_storage_quota_exceeded(10, 5, 5, 20));
        assert!(messaging_storage_quota_exceeded(10, 5, 6, 20));
        assert!(messaging_storage_quota_exceeded(i64::MAX, 1, 1, i64::MAX));
    }

    #[test]
    fn room_authority_requires_exact_company_and_room() {
        let authority = MessagingRoomAuthority {
            company_id: CompanyId::new("company").unwrap(),
            room_id: "room-1".into(),
            version: 5,
        };
        assert!(room_matches(&authority, "company", "room-1"));
        assert!(!room_matches(&authority, "other", "room-1"));
        assert!(!room_matches(&authority, "company", "room-2"));
        assert!(!room_matches(&authority, "other", "room-2"));
    }

    #[test]
    fn upload_intent_match_rejects_changed_room_owner_or_purpose() {
        let make = |owner_type: &str, purpose: &str| ExistingIntent {
            attachment_set_id: Some("set-1".into()),
            attachment_link_id: Some("link-1".into()),
            status: "ready".into(),
            original_name: "notes.csv".into(),
            media_type: "text/csv".into(),
            declared_bytes: 7,
            owner_type: owner_type.into(),
            owner_id: "room-1".into(),
            purpose: purpose.into(),
            revision: 1,
        };
        let intent = make("messaging_room", "message_attachment");
        assert!(upload_intent_matches(
            &intent, "set-1", "link-1", "room-1", "notes.csv", "text/csv", 7
        ));
        assert!(!upload_intent_matches(
            &intent, "set-1", "link-1", "room-2", "notes.csv", "text/csv", 7
        ));
        assert!(!upload_intent_matches(
            &make("other", "message_attachment"),
            "set-1",
            "link-1",
            "room-1",
            "notes.csv",
            "text/csv",
            7
        ));
        assert!(!upload_intent_matches(
            &make("messaging_room", "other"),
            "set-1",
            "link-1",
            "room-1",
            "notes.csv",
            "text/csv",
            7
        ));
        assert!(!upload_intent_matches(
            &intent, "set-2", "link-1", "room-1", "notes.csv", "text/csv", 7
        ));
    }

    #[test]
    fn scan_failures_keep_the_retained_upload_codes() {
        assert_eq!(scan_rejected().code, "MESSAGE_FILE_REJECTED");
        assert_eq!(scan_rejected().kind, FailureKind::InvalidInput);
        assert_eq!(scan_unavailable().code, "MESSAGE_FILE_SCAN_UNAVAILABLE");
        assert_eq!(scanner_unavailable().code, "ATTACHMENT_SCANNER_UNAVAILABLE");
        assert_eq!(source_unavailable().code, "ATTACHMENT_SOURCE_UNAVAILABLE");
    }
}
