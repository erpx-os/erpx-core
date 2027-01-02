//! Serializable generic bare-upload completion on the caller's
//! Holding unit (Stage 2, OC86 §2.1): intake gates, plan, byte
//! preflight, advisory lock, intent/set/link reload under
//! `FOR UPDATE`, in-unit write/read authorization, conditional
//! quarantine put, and the atomic attachment/intent/link/scan
//! attempt/storage ledger/`file.quarantined` batch — mirroring the
//! retained TypeScript `completeAttachmentUploadInternal` for the
//! starter owners the Stage-1 plan admits (non-compatibility and
//! compatibility stage-for-domain; compatibility bind-immediately
//! completes and scans here and is diverted to the caller as the
//! [`CompleteGenericUploadOutcome::CompatibilityBind`] outcome —
//! bind execution itself is OC86 §2.3 and stays with composition).
//!
//! The caller owns the transaction and commit; this module never
//! opens a pool. The authority and scanner ports receive the
//! caller's `&mut PgConnection` so authorization and the scan drain
//! recheck inside this same serializable unit (OC86 §6.1 port
//! defect fix). Object bytes are published through the quarantine
//! writer port while the unit is open, exactly as the retained
//! Support/Project executors publish theirs; if a later step fails
//! the unit rolls back and composition owns cleanup of the now
//! unreferenced object (§2.2, no delete port exists here).
use crate::adapters::attachment_http::{
    AttachmentCommandHttpWithdrawRequest, AttachmentReadHttpBackend, AttachmentReadHttpFuture,
    AttachmentReadHttpListRequest, AttachmentReadHttpReply, AttachmentReadHttpStatusRequest,
    AttachmentSetUploadHttpRequest, AttachmentUploadHttpRequest,
};
use crate::adapters::upload_peel_off::{UploadPeelOff, classify_upload_peel_off};
use crate::application::attachment_upload::{
    GenericUploadActor, GenericUploadAuthority, GenericUploadEnvironment, GenericUploadFuture,
    GenericUploadPlan, GenericUploadQuarantineWriter, GenericUploadReservation,
    GenericUploadScanner, GenericUploadTarget, compatibility_stage_reply, generic_upload_reply,
    plan_generic_upload, require_replay_checksum, require_scanned_available, require_stage1_plan,
    require_upload_intake, upload_preflight,
};
use crate::domain::files_wave1b::{RD_FILES_APP_UNIVERSAL_RESERVATION, sql};
use crate::domain::native_r3_uploads as upload_contract;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
fn upload_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "UPLOAD_NOT_FOUND",
        "Upload intent not found or expired.",
    )
}
fn set_upload_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_UPLOAD_NOT_FOUND",
        "Upload intent not found.",
    )
}
fn reservation_changed() -> BusinessError {
    conflict(
        "UPLOAD_CONFLICT",
        "The upload reservation changed. Reload before retrying.",
    )
}
fn upload_conflict() -> BusinessError {
    conflict(
        "UPLOAD_CONFLICT",
        "This upload already contains different bytes.",
    )
}
fn intent_unwritable() -> BusinessError {
    conflict(
        "UPLOAD_CONFLICT",
        "This upload intent is no longer writable.",
    )
}
fn target_changed() -> BusinessError {
    conflict(
        "ATTACHMENT_TARGET_CHANGED",
        "The record changed after this file reservation. Create a file set for its current version.",
    )
}

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    use sqlx::Connection;
    if !connection.is_in_transaction() {
        return Err(unavailable(
            "FILES_GENERIC_UPLOAD_TRANSACTION_REQUIRED",
            "A retained serializable transaction is required to complete a generic upload.",
        )
        .into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?;
    if isolation != "serializable" {
        return Err(unavailable(
            "FILES_GENERIC_UPLOAD_TRANSACTION_REQUIRED",
            "A retained serializable transaction is required to complete a generic upload.",
        )
        .into());
    }
    Ok(())
}

/// What one completed generic upload leaves for the caller to shape
/// onto the wire. Compatibility bind execution (the §2.3 owner
/// version step and 201 mapping) is never performed here: the bind
/// outcome carries exactly the facts composition needs to run it
/// under the deterministic `legacy-upload-bind-{upload_id}` key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CompleteGenericUploadOutcome {
    /// Non-compatibility 202 payload (`generic_upload_reply`).
    NonCompatibility(serde_json::Value),
    /// Compatibility stage-for-domain 202 payload, post scan-now.
    CompatibilityStage(serde_json::Value),
    /// Compatibility bind-immediately: completed and scanned
    /// available; composition still owes the bind itself.
    CompatibilityBind {
        source_id: String,
        link_id: String,
        set_id: String,
        expected_version: i64,
    },
}

struct FinishUpload<'a, 'b> {
    upload_id: &'a str,
    link: &'a str,
    set: &'a str,
    source: &'a str,
    state: &'a str,
    reservation: &'a GenericUploadReservation<'b>,
}

async fn finish(
    connection: &mut PgConnection,
    scanner: &dyn GenericUploadScanner,
    plan: GenericUploadPlan,
    call: FinishUpload<'_, '_>,
) -> Result<CompleteGenericUploadOutcome, Error> {
    let FinishUpload {
        upload_id,
        link,
        set,
        source,
        state,
        reservation,
    } = call;
    Ok(match plan {
        GenericUploadPlan::NonCompatibility => CompleteGenericUploadOutcome::NonCompatibility(
            generic_upload_reply(upload_id, link, source, state),
        ),
        GenericUploadPlan::CompatibilityStage { .. } => {
            let scanned = scanner.scan_now(connection, source).await?;
            CompleteGenericUploadOutcome::CompatibilityStage(compatibility_stage_reply(
                upload_id, link, source, &scanned, set,
            )?)
        }
        GenericUploadPlan::CompatibilityBind { .. } => {
            let scanned = scanner.scan_now(connection, source).await?;
            require_scanned_available(&scanned)?;
            CompleteGenericUploadOutcome::CompatibilityBind {
                source_id: source.to_owned(),
                link_id: link.to_owned(),
                set_id: set.to_owned(),
                expected_version: reservation.expected_target_version,
            }
        }
    })
}

/// Complete one generic bare upload inside the caller's serializable
/// unit. `reservation` is the outer universal-reservation load
/// composition performed before the call; every fact it carries is
/// rechecked against the locked rows here, and any drift is a
/// `UPLOAD_CONFLICT` reservation-changed refusal. Propagate every
/// error: the caller must roll the unit back.
#[allow(clippy::too_many_arguments)]
pub async fn complete_generic_upload_in_unit(
    connection: &mut PgConnection,
    authority: &dyn GenericUploadAuthority,
    writer: &dyn GenericUploadQuarantineWriter,
    scanner: &dyn GenericUploadScanner,
    actor: &GenericUploadActor,
    upload_id: &str,
    reservation: &GenericUploadReservation<'_>,
    content_type: Option<&str>,
    content_length: Option<&str>,
    bytes: &[u8],
    environment: &GenericUploadEnvironment,
    now: i64,
) -> Result<CompleteGenericUploadOutcome, Error> {
    serializable(connection).await?;
    // Intake precedes any load that could 404 (retained read-only
    // precedence), then the plan, then the fused byte preflight.
    require_upload_intake(environment, reservation.compatibility_adapter)?;
    let plan = plan_generic_upload(reservation)?;
    let checksum = upload_preflight(reservation, content_type, content_length, bytes)?;

    let company = actor.company_id.as_str();
    let user = actor.user_id.as_str();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("attachment-upload:{company}:{upload_id}"))
        .execute(&mut *connection)
        .await?;
    let row = sqlx::query(
        "SELECT u.attachment_set_id,u.attachment_link_id,u.owner_type,u.owner_id,u.purpose,\
         u.original_name,u.media_type,u.declared_bytes,u.quarantine_key,u.staging_key,u.status,\
         u.expires_at,u.owner_version,u.revision,s.target_type,s.target_id,s.component_kind,\
         s.component_ref set_component_ref,s.purpose_key,s.expected_target_version,\
         s.state set_state,l.state link_state,\
         l.created_by link_creator,l.attachment_id linked_source \
         FROM upload_intents u JOIN attachment_sets s ON s.id=u.attachment_set_id \
           AND s.company_id=u.company_id \
         JOIN attachment_links l ON l.id=u.attachment_link_id AND l.set_id=s.id \
         WHERE u.id=$1 AND u.company_id=$2 AND u.created_by=$3 FOR UPDATE OF u,s,l",
    )
    .bind(upload_id)
    .bind(company)
    .bind(user)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(upload_missing)?;
    let set: String = row.get("attachment_set_id");
    let link: String = row.get("attachment_link_id");
    let intent_owner: String = row.get("owner_type");
    let intent_owner_id: String = row.get("owner_id");
    let intent_purpose: String = row.get("purpose");
    let media: String = row.get("media_type");
    let declared: i64 = row.get("declared_bytes");
    let status: String = row.get("status");
    let expires: i64 = row.get("expires_at");
    let owner_version: i64 = row.get("owner_version");
    let set_target_type: String = row.get("target_type");
    let set_target_id: String = row.get("target_id");
    let set_purpose_key: String = row.get("purpose_key");
    let set_expected: i64 = row.get("expected_target_version");
    // The locked rows must still be the reservation composition
    // loaded: set/target/purpose/media/size/version drift is the
    // retained reservation-changed conflict, never a guessed match.
    if set != reservation.attachment_set_id
        || intent_owner != reservation.owner_type
        || intent_purpose != reservation.purpose
        || media != reservation.media_type
        || declared != reservation.declared_bytes
        || row.get::<String, _>("component_kind") != reservation.component_kind
        || row.get::<Option<String>, _>("set_component_ref").as_deref() != reservation.component_ref
        || set_purpose_key != reservation.purpose_key
        || set_expected != reservation.expected_target_version
        || intent_owner != set_target_type
        || intent_owner_id != set_target_id
        || intent_purpose != set_purpose_key
    {
        return Err(reservation_changed().into());
    }

    let replay = matches!(status.as_str(), "uploaded" | "ready");
    let target = GenericUploadTarget {
        target_type: &set_target_type,
        target_id: &set_target_id,
    };
    let scope = if replay {
        authority
            .authorize_read(connection, actor, reservation, &target)
            .await?
    } else {
        authority
            .authorize_write(connection, actor, reservation, &target)
            .await?
    };
    if scope.company_id.as_str() != company {
        return Err(target_changed().into());
    }

    let source = format!("attachment-{upload_id}");
    if replay {
        let stored: Option<(String, String)> = sqlx::query_as(
            "SELECT checksum_sha256,source_state FROM attachments WHERE id=$1 AND company_id=$2",
        )
        .bind(&source)
        .bind(company)
        .fetch_optional(&mut *connection)
        .await?;
        let (stored_checksum, stored_state) = stored.ok_or_else(upload_conflict)?;
        require_replay_checksum(&stored_checksum, &checksum)?;
        return finish(
            connection,
            scanner,
            plan,
            FinishUpload {
                upload_id,
                link: &link,
                set: &set,
                source: &source,
                state: &stored_state,
                reservation,
            },
        )
        .await;
    }

    if status == "pending" && expires <= now {
        return Err(upload_missing().into());
    }
    if status != "pending" {
        return Err(intent_unwritable().into());
    }
    if row.get::<String, _>("set_state") != "draft"
        || row.get::<String, _>("link_state") != "draft"
        || row.get::<Option<String>, _>("linked_source").is_some()
        || owner_version != scope.version
        || set_expected != scope.version
        || row.get::<String, _>("link_creator") != user
    {
        return Err(target_changed().into());
    }

    let object_key: String = row
        .get::<Option<String>, _>("quarantine_key")
        .or_else(|| row.get::<Option<String>, _>("staging_key"))
        .ok_or_else(upload_conflict)?;
    if object_key.is_empty()
        || object_key.contains('\0')
        || object_key
            .split(['/', '\\'])
            .any(|part| matches!(part, "." | ".."))
    {
        return Err(upload_conflict().into());
    }
    let filename: String = row.get("original_name");
    let revision: i64 = row.get("revision");

    // Exclusive quarantine put (port contract: AlreadyStored only
    // for identical bytes, storage-full surfaces as UPLOAD_STORAGE_FULL).
    writer
        .put_once(&object_key, bytes, &media, &checksum)
        .await?;

    let byte_length = declared;
    sqlx::query(
        "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,\
         original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,\
         detected_media_type,source_state) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$9,'quarantined')",
    )
    .bind(&source)
    .bind(upload_id)
    .bind(&set_target_type)
    .bind(&set_target_id)
    .bind(&intent_purpose)
    .bind(&object_key)
    .bind(revision)
    .bind(&filename)
    .bind(&media)
    .bind(byte_length)
    .bind(&checksum)
    .bind(user)
    .bind(now)
    .bind(company)
    .execute(&mut *connection)
    .await?;
    let updated = sqlx::query(
        "UPDATE upload_intents SET status='uploaded',actual_bytes=$1,checksum_sha256=$2,\
         detected_media_type=$3,final_key=$4,updated_at=$5 \
         WHERE id=$6 AND company_id=$7 AND status='pending'",
    )
    .bind(byte_length)
    .bind(&checksum)
    .bind(&media)
    .bind(&object_key)
    .bind(now)
    .bind(upload_id)
    .bind(company)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if updated != 1 {
        return Err(upload_conflict().into());
    }
    let linked = sqlx::query(
        "UPDATE attachment_links SET attachment_id=$1 WHERE id=$2 AND set_id=$3 \
         AND state='draft' AND attachment_id IS NULL",
    )
    .bind(&source)
    .bind(&link)
    .bind(&set)
    .execute(&mut *connection)
    .await?
    .rows_affected();
    if linked != 1 {
        return Err(upload_conflict().into());
    }
    let scan_id = format!("attachment-scan-{}", uuid::Uuid::new_v4());
    let ledger_id = format!("attachment-storage-{}", uuid::Uuid::new_v4());
    let event_id = format!("attachment-event-{}", uuid::Uuid::new_v4());
    sqlx::query(
        "INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,created_at) \
         VALUES($1,$2,1,'pending',$3)",
    )
    .bind(&scan_id)
    .bind(&source)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,object_key,\
         bytes,state,created_at) VALUES($1,$2,$3,'original',$4,$5,'stored',$6)",
    )
    .bind(&ledger_id)
    .bind(company)
    .bind(&source)
    .bind(&object_key)
    .bind(byte_length)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    let details = serde_json::json!({
        "checksum": checksum,
        "bytes": byte_length,
        "detectedMediaType": media,
    })
    .to_string()
    .replace('<', "\\u003c");
    sqlx::query(
        "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,\
         action,details_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,'file.quarantined',$7,$8)",
    )
    .bind(&event_id)
    .bind(company)
    .bind(&source)
    .bind(&link)
    .bind(&set)
    .bind(user)
    .bind(details)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    let exact: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM upload_intents u \
         JOIN attachment_links l ON l.id=u.attachment_link_id \
         JOIN attachment_sets s ON s.id=l.set_id \
         JOIN attachments a ON a.id=l.attachment_id \
         WHERE u.id=$1 AND u.company_id=$2 AND u.status='uploaded' \
           AND u.actual_bytes=$3 AND u.checksum_sha256=$4 AND u.detected_media_type=$5 \
           AND u.final_key=$6 AND l.id=$7 AND l.state='draft' AND l.set_id=$8 \
           AND l.upload_intent_id=u.id AND a.id=$9 AND a.upload_id=u.id \
           AND a.company_id=$2 AND a.owner_type=$16 AND a.owner_id=$10 AND a.purpose=$17 \
           AND a.object_key=$6 AND a.bytes=$3 \
           AND a.checksum_sha256=$4 AND a.detected_media_type=$5 \
           AND a.source_state='quarantined' AND s.state='draft' AND s.target_id=$10 \
           AND s.expected_target_version=$11) \
         AND (SELECT count(*) FROM attachment_scan_attempts WHERE attachment_id=$9)=1 \
         AND EXISTS(SELECT 1 FROM attachment_scan_attempts WHERE id=$12 AND attachment_id=$9 \
           AND attempt=1 AND state='pending') \
         AND (SELECT count(*) FROM attachment_storage_ledger WHERE attachment_id=$9 \
           AND variant='original')=1 \
         AND EXISTS(SELECT 1 FROM attachment_storage_ledger WHERE id=$13 AND company_id=$2 \
           AND attachment_id=$9 AND variant='original' AND object_key=$6 AND bytes=$3 \
           AND state='stored') \
         AND EXISTS(SELECT 1 FROM attachment_events WHERE id=$14 AND company_id=$2 \
           AND attachment_id=$9 AND link_id=$7 AND set_id=$8 AND actor_id=$15 \
           AND action='file.quarantined')",
    )
    .bind(upload_id)
    .bind(company)
    .bind(byte_length)
    .bind(&checksum)
    .bind(&media)
    .bind(&object_key)
    .bind(&link)
    .bind(&set)
    .bind(&source)
    .bind(&set_target_id)
    .bind(set_expected)
    .bind(&scan_id)
    .bind(&ledger_id)
    .bind(&event_id)
    .bind(user)
    .bind(&set_target_type)
    .bind(&intent_purpose)
    .fetch_one(&mut *connection)
    .await?;
    if !exact {
        return Err(upload_conflict().into());
    }

    finish(
        connection,
        scanner,
        plan,
        FinishUpload {
            upload_id,
            link: &link,
            set: &set,
            source: &source,
            state: "quarantined",
            reservation,
        },
    )
    .await
}

pub struct GenericUploadHttpContextFacts {
    pub actor: GenericUploadActor,
    pub environment: GenericUploadEnvironment,
}

pub trait GenericUploadHttpContext: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> GenericUploadFuture<'a, GenericUploadHttpContextFacts>;
}

pub struct GenericUploadHttpBackend {
    pub context: Arc<dyn GenericUploadHttpContext>,
    pub pool: DatabasePool,
    pub authority: Arc<dyn GenericUploadAuthority>,
    pub writer: Arc<dyn GenericUploadQuarantineWriter>,
    pub scanner: Arc<dyn GenericUploadScanner>,
    pub now: fn() -> i64,
}

impl GenericUploadHttpBackend {
    pub fn new(
        context: Arc<dyn GenericUploadHttpContext>,
        pool: DatabasePool,
        authority: Arc<dyn GenericUploadAuthority>,
        writer: Arc<dyn GenericUploadQuarantineWriter>,
        scanner: Arc<dyn GenericUploadScanner>,
        now: fn() -> i64,
    ) -> Self {
        Self {
            context,
            pool,
            authority,
            writer,
            scanner,
            now,
        }
    }
}

fn stage_pending() -> BusinessError {
    unavailable(
        "ATTACHMENT_UPLOAD_UNAVAILABLE",
        "This upload owner is not yet served by the native generic upload.",
    )
}

fn uploads_unavailable() -> BusinessError {
    unavailable(
        "FILES_UPLOADS_UNAVAILABLE",
        "File uploads are temporarily unavailable.",
    )
}

fn owner_unavailable() -> BusinessError {
    unavailable(
        "ATTACHMENT_OWNER_UNAVAILABLE",
        "File evidence ownership is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => uploads_unavailable(),
    }
}

async fn complete_bare_in_unit(
    connection: &mut PgConnection,
    authority: &dyn GenericUploadAuthority,
    writer: &dyn GenericUploadQuarantineWriter,
    scanner: &dyn GenericUploadScanner,
    actor: &GenericUploadActor,
    environment: &GenericUploadEnvironment,
    upload_id: &str,
    expected_set_id: Option<&str>,
    content_type: Option<&str>,
    content_length: Option<&str>,
    bytes: &[u8],
    now: i64,
) -> Result<CompleteGenericUploadOutcome, Error> {
    let peel = classify_upload_peel_off(connection, upload_id, actor.company_id.as_str()).await?;
    if peel != UploadPeelOff::Generic {
        return Err(stage_pending().into());
    }
    let text = sql(RD_FILES_APP_UNIVERSAL_RESERVATION)
        .ok_or_else(|| PgTransactionError::Business(owner_unavailable()))?;
    let row = sqlx::query(text)
        .bind(upload_id)
        .bind(actor.user_id.as_str())
        .bind(actor.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(upload_contract::upload_not_found().into());
    };
    let declared_bytes: i64 = row.try_get("declared_bytes")?;
    let media_type: String = row.try_get("media_type")?;
    let attachment_set_id: String = row.try_get("attachment_set_id")?;
    let owner_type: String = row.try_get("owner_type")?;
    let purpose: String = row.try_get("purpose")?;
    let component_kind: String = row.try_get("component_kind")?;
    let component_ref: Option<String> = row.try_get("component_ref")?;
    let purpose_key: String = row.try_get("purpose_key")?;
    let expected_target_version: i64 = row.try_get("expected_target_version")?;
    let compatibility_adapter: bool = row.try_get("compatibility_adapter")?;
    if expected_set_id.is_some_and(|expected| expected != attachment_set_id) {
        return Err(set_upload_not_found().into());
    }
    upload_contract::require_media_match(&media_type, content_type)
        .map_err(PgTransactionError::Business)?;
    if compatibility_adapter {
        upload_contract::require_compat_context_ok(
            &owner_type,
            &purpose,
            &purpose_key,
            &component_kind,
            component_ref.as_deref(),
        )
        .map_err(PgTransactionError::Business)?;
    }
    let reservation = GenericUploadReservation {
        declared_bytes,
        media_type: &media_type,
        attachment_set_id: &attachment_set_id,
        owner_type: &owner_type,
        purpose: &purpose,
        component_kind: &component_kind,
        component_ref: component_ref.as_deref(),
        purpose_key: &purpose_key,
        expected_target_version,
        compatibility_adapter,
    };
    let plan = plan_generic_upload(&reservation).map_err(PgTransactionError::Business)?;
    require_stage1_plan(plan).map_err(PgTransactionError::Business)?;
    require_upload_intake(environment, compatibility_adapter)
        .map_err(PgTransactionError::Business)?;
    let outcome = complete_generic_upload_in_unit(
        connection,
        authority,
        writer,
        scanner,
        actor,
        upload_id,
        &reservation,
        content_type,
        content_length,
        bytes,
        environment,
        now,
    )
    .await?;
    if matches!(outcome, CompleteGenericUploadOutcome::CompatibilityBind { .. }) {
        return Err(stage_pending().into());
    }
    Ok(outcome)
}

impl AttachmentReadHttpBackend for GenericUploadHttpBackend {
    fn list<'a>(
        &'a self,
        _: AttachmentReadHttpListRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async { Err(owner_unavailable()) })
    }
    fn status<'a>(
        &'a self,
        _: AttachmentReadHttpStatusRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async { Err(owner_unavailable()) })
    }
    fn withdraw<'a>(
        &'a self,
        _: AttachmentCommandHttpWithdrawRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async { Err(owner_unavailable()) })
    }
    fn complete_generic_upload<'a>(
        &'a self,
        request: AttachmentUploadHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        let host = request.host;
        let headers = request.headers;
        let holding_slug_ref = request.holding_slug;
        let holding_slug = request.holding_slug.to_owned();
        let upload_id = request.upload_id.to_owned();
        let content_type = request.content_type.map(str::to_owned);
        let content_length = request.content_length.map(str::to_owned);
        let bytes = request.bytes.to_vec();
        Box::pin(async move {
            let facts = self.context.resolve(host, holding_slug_ref, headers).await?;
            upload_contract::require_intake_open(facts.environment.v2_read_only)?;
            let actor = facts.actor;
            let environment = facts.environment;
            let authority = self.authority.clone();
            let writer = self.writer.clone();
            let scanner = self.scanner.clone();
            let now = (self.now)();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let outcome = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let authority = authority.clone();
                    let writer = writer.clone();
                    let scanner = scanner.clone();
                    let actor = actor.clone();
                    let environment = environment;
                    let upload_id = upload_id.clone();
                    let content_type = content_type.clone();
                    let content_length = content_length.clone();
                    let bytes = bytes.clone();
                    Box::pin(async move {
                        complete_bare_in_unit(
                            connection,
                            authority.as_ref(),
                            writer.as_ref(),
                            scanner.as_ref(),
                            &actor,
                            &environment,
                            &upload_id,
                            None,
                            content_type.as_deref(),
                            content_length.as_deref(),
                            &bytes,
                            now,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)?;
            match outcome {
                CompleteGenericUploadOutcome::NonCompatibility(data)
                | CompleteGenericUploadOutcome::CompatibilityStage(data) => {
                    Ok(AttachmentReadHttpReply {
                        data,
                        context: serde_json::json!({"holdingSlug": holding_slug}),
                    })
                }
                CompleteGenericUploadOutcome::CompatibilityBind { .. } => Err(stage_pending()),
            }
        })
    }
    fn complete_set_upload<'a>(
        &'a self,
        request: AttachmentSetUploadHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        let host = request.host;
        let headers = request.headers;
        let holding_slug_ref = request.holding_slug;
        let holding_slug = request.holding_slug.to_owned();
        let set_id = request.set_id.to_owned();
        let upload_id = request.upload_id.to_owned();
        let content_type = request.content_type.map(str::to_owned);
        let content_length = request.content_length.map(str::to_owned);
        let bytes = request.bytes.to_vec();
        Box::pin(async move {
            let facts = self.context.resolve(host, holding_slug_ref, headers).await?;
            upload_contract::require_intake_open(facts.environment.v2_read_only)?;
            let actor = facts.actor;
            let environment = facts.environment;
            let authority = self.authority.clone();
            let writer = self.writer.clone();
            let scanner = self.scanner.clone();
            let now = (self.now)();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let outcome = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let authority = authority.clone();
                    let writer = writer.clone();
                    let scanner = scanner.clone();
                    let actor = actor.clone();
                    let environment = environment;
                    let upload_id = upload_id.clone();
                    let set_id = set_id.clone();
                    let content_type = content_type.clone();
                    let content_length = content_length.clone();
                    let bytes = bytes.clone();
                    Box::pin(async move {
                        complete_bare_in_unit(
                            connection,
                            authority.as_ref(),
                            writer.as_ref(),
                            scanner.as_ref(),
                            &actor,
                            &environment,
                            &upload_id,
                            Some(&set_id),
                            content_type.as_deref(),
                            content_length.as_deref(),
                            &bytes,
                            now,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)?;
            match outcome {
                CompleteGenericUploadOutcome::NonCompatibility(data)
                | CompleteGenericUploadOutcome::CompatibilityStage(data) => {
                    Ok(AttachmentReadHttpReply {
                        data,
                        context: serde_json::json!({"holdingSlug": holding_slug}),
                    })
                }
                CompleteGenericUploadOutcome::CompatibilityBind { .. } => Err(stage_pending()),
            }
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::attachment_upload::{
        GenericUploadFuture, GenericUploadPutOutcome, storage_full,
    };
    use crate::domain::attachment_read::AttachmentTargetScope;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PgUnitOfWork, PgWorkFuture, TransactionOptions,
        load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::{CompanyId, FailureKind as Fk};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    const NOW: i64 = 2_000;
    const BYTES: &[u8] = b"a,b\n1,2\n";

    #[derive(Clone, Default)]
    struct StubAuthority {
        calls: Arc<Mutex<Vec<&'static str>>>,
        version: i64,
    }

    impl StubAuthority {
        fn scope(&self) -> Result<AttachmentTargetScope, BusinessError> {
            AttachmentTargetScope::new(
                CompanyId::new("company").unwrap(),
                Some("branch".into()),
                None,
                if self.version == 0 { 3 } else { self.version },
            )
        }
    }

    impl GenericUploadAuthority for StubAuthority {
        fn authorize_write<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a GenericUploadActor,
            _: &'a GenericUploadReservation<'a>,
            _: &'a GenericUploadTarget<'a>,
        ) -> GenericUploadFuture<'a, AttachmentTargetScope> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("write");
                self.scope()
            })
        }
        fn authorize_read<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a GenericUploadActor,
            _: &'a GenericUploadReservation<'a>,
            _: &'a GenericUploadTarget<'a>,
        ) -> GenericUploadFuture<'a, AttachmentTargetScope> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("read");
                self.scope()
            })
        }
    }

    #[derive(Clone, Default)]
    struct StubWriter {
        store: Arc<Mutex<HashMap<String, (Vec<u8>, String)>>>,
        puts: Arc<Mutex<Vec<String>>>,
        full: bool,
    }

    impl GenericUploadQuarantineWriter for StubWriter {
        fn put_once<'a>(
            &'a self,
            key: &'a str,
            bytes: &'a [u8],
            _: &'a str,
            checksum_sha256: &'a str,
        ) -> GenericUploadFuture<'a, GenericUploadPutOutcome> {
            Box::pin(async move {
                if self.full {
                    return Err(storage_full());
                }
                self.puts.lock().unwrap().push(key.to_owned());
                let mut store = self.store.lock().unwrap();
                match store.get(key) {
                    None => {
                        store.insert(key.to_owned(), (bytes.to_vec(), checksum_sha256.to_owned()));
                        Ok(GenericUploadPutOutcome::Stored)
                    }
                    Some((_, existing)) if existing == checksum_sha256 => {
                        Ok(GenericUploadPutOutcome::AlreadyStored)
                    }
                    Some(_) => Err(BusinessError::new(
                        Fk::Conflict,
                        "UPLOAD_CONFLICT",
                        "This upload key already contains different bytes.",
                    )),
                }
            })
        }
    }

    #[derive(Clone)]
    struct StubScanner {
        calls: Arc<Mutex<Vec<String>>>,
        state: String,
    }

    impl GenericUploadScanner for StubScanner {
        fn scan_now<'a>(
            &'a self,
            _: &'a mut PgConnection,
            source_id: &'a str,
        ) -> GenericUploadFuture<'a, String> {
            Box::pin(async move {
                if source_id.is_empty() {
                    return Err(BusinessError::invalid(
                        "ATTACHMENT_SOURCE_REQUIRED",
                        "Choose a quarantined file source.",
                    ));
                }
                self.calls.lock().unwrap().push(source_id.to_owned());
                Ok(self.state.clone())
            })
        }
    }

    fn environment() -> GenericUploadEnvironment {
        GenericUploadEnvironment {
            v2_enabled: true,
            v2_read_only: false,
            uploads_frozen: false,
            scanner_enabled: true,
            scanner_ready: true,
            preview_ready: true,
        }
    }

    fn actor() -> GenericUploadActor {
        GenericUploadActor {
            user_id: "actor".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
        }
    }

    #[derive(Clone)]
    struct Spec {
        set: String,
        compatibility: bool,
        owner_type: &'static str,
        purpose: &'static str,
        component_kind: &'static str,
        component_ref: Option<&'static str>,
        purpose_key: &'static str,
    }

    impl Spec {
        fn new(set: String, compatibility: bool) -> Self {
            Self {
                set,
                compatibility,
                owner_type: "expense_claim",
                purpose: "receipt",
                component_kind: "record",
                component_ref: Some("legacy-upload-adapter"),
                purpose_key: "receipt",
            }
        }
        fn reservation(&self) -> GenericUploadReservation<'_> {
            GenericUploadReservation {
                declared_bytes: BYTES.len() as i64,
                media_type: "text/csv",
                attachment_set_id: &self.set,
                owner_type: self.owner_type,
                purpose: self.purpose,
                component_kind: self.component_kind,
                component_ref: self.component_ref,
                purpose_key: self.purpose_key,
                expected_target_version: 3,
                compatibility_adapter: self.compatibility,
            }
        }
    }

    async fn migrate(pool: &DatabasePool) {
        let migrations = load_migrations(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
            MigrationTrack::HoldingWrite,
        )
        .await
        .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
            .await
            .unwrap();
    }

    #[allow(clippy::too_many_arguments)]
    async fn seed(
        c: &mut PgConnection,
        prefix: &str,
        owner_type: &str,
        target_id: &str,
        purpose: &str,
        component: &str,
        expires_at: i64,
    ) -> (String, String, String, String) {
        let set = format!("set-{prefix}");
        let link = format!("link-{prefix}");
        let upload = format!("upload-{prefix}");
        let key = format!("holding/quarantine/{upload}/original");
        sqlx::query("INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,bound_at,bound_command_id,created_by,created_at,updated_at) VALUES($1,'company','branch',NULL,$2,$3,$4,'legacy-upload-adapter',$5,3,1,'internal','{}',1,10,'draft',NULL,NULL,'actor',1000,1000)")
            .bind(&set).bind(owner_type).bind(target_id).bind(component).bind(purpose)
            .execute(&mut *c).await.unwrap();
        sqlx::query(
            "INSERT INTO attachment_links(id,set_id,state,withdrawn_by,withdrawal_reason,withdrawn_at,bound_at,binding_type,binding_id,created_by,created_at,expires_at) VALUES($1,$2,'draft',NULL,NULL,NULL,NULL,NULL,NULL,'actor',1000,10000)",
        )
        .bind(&link).bind(&set)
        .execute(&mut *c).await.unwrap();
        // TS-shaped intent: quarantine and staging keys identical.
        sqlx::query(
            "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,quarantine_key,status,created_by,expires_at,created_at,updated_at,owner_version,attachment_set_id,attachment_link_id,company_id) VALUES($1,$2,$3,$4,'receipt.csv','text/csv',8,$5,$5,'pending','actor',$6,1000,1000,3,$7,$8,'company')",
        )
        .bind(&upload).bind(owner_type).bind(target_id).bind(purpose).bind(&key)
        .bind(expires_at).bind(&set).bind(&link)
        .execute(&mut *c).await.unwrap();
        sqlx::query("UPDATE attachment_links SET upload_intent_id=$1 WHERE id=$2")
            .bind(&upload)
            .bind(&link)
            .execute(&mut *c)
            .await
            .unwrap();
        (set, link, upload, key)
    }

    #[allow(clippy::too_many_arguments)]
    async fn call(
        c: &mut PgConnection,
        authority: &StubAuthority,
        writer: &StubWriter,
        scanner: &StubScanner,
        spec: Spec,
        upload_id: &str,
        user_id: &str,
        bytes: &[u8],
        content_type: Option<&str>,
        content_length: Option<&str>,
    ) -> Result<CompleteGenericUploadOutcome, Error> {
        let mut who = actor();
        who.user_id = user_id.to_owned();
        let res = spec.reservation();
        complete_generic_upload_in_unit(
            c,
            authority,
            writer,
            scanner,
            &who,
            upload_id,
            &res,
            content_type,
            Some(content_length.unwrap_or("8")),
            bytes,
            &environment(),
            NOW,
        )
        .await
    }

    async fn run<T, F>(pool: &DatabasePool, work: F) -> Result<T, Error>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(&'a mut PgConnection) -> PgWorkFuture<'a, T, BusinessError> + Send,
    {
        PgUnitOfWork::new(pool.clone())
            .run_once::<T, BusinessError, _>(TransactionOptions::default(), work)
            .await
    }

    fn error_code(result: &Result<CompleteGenericUploadOutcome, Error>) -> String {
        match result {
            Err(PgTransactionError::Business(error)) => error.code.to_owned(),
            Err(PgTransactionError::Persistence(error)) => format!("persistence:{error:?}"),
            Ok(_) => "ok".to_owned(),
        }
    }

    #[tokio::test]
    async fn generic_upload_completes_replays_and_refuses_with_retained_contracts() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            migrate(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let scanner = StubScanner {
                calls: Arc::new(Mutex::new(Vec::new())),
                state: "available".into(),
            };

            // Happy non-compatibility complete.
            let (set, _link, upload, key) =
                seed(&mut connection, "happy", "expense_claim", "claim-1", "receipt", "record", 10_000)
                    .await;
            let authority = StubAuthority::default();
            let writer = StubWriter::default();
            let spec = Spec::new(set.clone(), false);
            let outcome = {
                let spec = spec.clone();
                let (a, w, s) = (authority.clone(), writer.clone(), scanner.clone());
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, spec.clone(), &upload, "actor", BYTES, Some("text/csv"), Some("8")).await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(
                outcome,
                CompleteGenericUploadOutcome::NonCompatibility(serde_json::json!({
                    "uploadIntentId": upload,
                    "attachmentLinkId": "link-happy",
                    "sourceId": format!("attachment-{upload}"),
                    "state": "quarantined",
                    "status": "scan_pending",
                }))
            );
            assert_eq!(authority.calls.lock().unwrap().as_slice(), ["write"]);
            assert!(scanner.calls.lock().unwrap().is_empty());
            let source = format!("attachment-{upload}");
            let (intent_status, intent_checksum): (String, Option<String>) = sqlx::query_as(
                "SELECT status,checksum_sha256 FROM upload_intents WHERE id=$1",
            )
            .bind(&upload)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(intent_status, "uploaded");
            assert_eq!(intent_checksum.unwrap().len(), 64);
            let attached_link: Option<String> = sqlx::query_scalar(
                "SELECT attachment_id FROM attachment_links WHERE id='link-happy'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(attached_link.as_deref(), Some(source.as_str()));
            for sql in [
                "SELECT count(*) FROM attachments WHERE id=$1 AND source_state='quarantined'",
                "SELECT count(*) FROM attachment_scan_attempts WHERE attachment_id=$1 AND state='pending'",
                "SELECT count(*) FROM attachment_storage_ledger WHERE attachment_id=$1 AND variant='original' AND state='stored'",
                "SELECT count(*) FROM attachment_events WHERE attachment_id=$1 AND action='file.quarantined'",
            ] {
                let rows: i64 = sqlx::query_scalar(sql)
                    .bind(&source)
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
                assert_eq!(rows, 1, "{sql}");
            }
            assert!(writer.store.lock().unwrap().contains_key(&key));

            // Replay same bytes: read authorize, no second put.
            let authority = StubAuthority::default();
            let replay = {
                let spec = spec.clone();
                let (a, w, s) = (authority.clone(), writer.clone(), scanner.clone());
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, spec.clone(), &upload, "actor", BYTES, Some("text/csv"), Some("8")).await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(replay, outcome);
            assert_eq!(authority.calls.lock().unwrap().as_slice(), ["read"]);
            assert_eq!(writer.puts.lock().unwrap().len(), 1);

            // Replay different bytes: 409 UPLOAD_CONFLICT.
            let different = {
                let spec = spec.clone();
                let (a, w, s) = (authority.clone(), writer.clone(), scanner.clone());
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, spec.clone(), &upload, "actor", b"x,y\n3,4\n", Some("text/csv"), Some("8")).await
                    })
                })
                .await
            };
            assert_eq!(error_code(&different), "UPLOAD_CONFLICT");

            // Expired pending intent: 404, writer untouched.
            let (set, _, upload, _) =
                seed(&mut connection, "expired", "expense_claim", "claim-2", "receipt", "record", 1_500)
                    .await;
            let spec = Spec::new(set.clone(), false);
            let writer2 = StubWriter::default();
            let expired = {
                let (a, w, s) = (StubAuthority::default(), writer2.clone(), scanner.clone());
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, spec.clone(), &upload, "actor", BYTES, Some("text/csv"), Some("8")).await
                    })
                })
                .await
            };
            assert_eq!(error_code(&expired), "UPLOAD_NOT_FOUND");
            assert!(writer2.puts.lock().unwrap().is_empty());

            // Cross-user: the user-scoped load misses, 404.
            let (set, _, upload, _) =
                seed(&mut connection, "cross", "expense_claim", "claim-3", "receipt", "record", 10_000)
                    .await;
            let spec = Spec::new(set.clone(), false);
            let cross = {
                let (a, w, s) = (StubAuthority::default(), StubWriter::default(), scanner.clone());
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, spec.clone(), &upload, "other", BYTES, Some("text/csv"), Some("8")).await
                    })
                })
                .await
            };
            assert_eq!(error_code(&cross), "UPLOAD_NOT_FOUND");

            // Version drift: scope version != intent/set version, 409.
            let (set, _, upload, _) =
                seed(&mut connection, "drift", "expense_claim", "claim-4", "receipt", "record", 10_000)
                    .await;
            let spec = Spec::new(set.clone(), false);
            let drifted = {
                let a = StubAuthority { calls: Arc::new(Mutex::new(Vec::new())), version: 4 };
                let (w, s) = (StubWriter::default(), scanner.clone());
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, spec.clone(), &upload, "actor", BYTES, Some("text/csv"), Some("8")).await
                    })
                })
                .await
            };
            assert_eq!(error_code(&drifted), "ATTACHMENT_TARGET_CHANGED");

            // Header/size preflight refusals before any write.
            let (set, _, upload, _) =
                seed(&mut connection, "hdr", "expense_claim", "claim-5", "receipt", "record", 10_000)
                    .await;
            let spec = Spec::new(set.clone(), false);
            for (ct, cl, code) in [
                (Some("text/plain"), Some("8"), "UPLOAD_TYPE"),
                (Some("text/csv"), Some("7"), "UPLOAD_SIZE"),
            ] {
                let result = {
                    let spec = spec.clone();
                    let (a, w, s) = (StubAuthority::default(), StubWriter::default(), scanner.clone());
                    let upload = upload.clone();
                    run(&pool, move |c| {
                        Box::pin(async move {
                            call(c, &a, &w, &s, spec.clone(), &upload, "actor", BYTES, ct, cl).await
                        })
                    })
                    .await
                };
                assert_eq!(error_code(&result), code);
            }

            // Compatibility stage happy: scan-now gate, stage reply.
            let (set, _, upload, _) =
                seed(&mut connection, "stage", "expense_claim", "claim-6", "receipt", "record", 10_000)
                    .await;
            let spec = Spec::new(set.clone(), true);
            let staged = {
                let (a, w, s) = (StubAuthority::default(), StubWriter::default(), scanner.clone());
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, spec.clone(), &upload, "actor", BYTES, Some("text/csv"), Some("8")).await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(
                staged,
                CompleteGenericUploadOutcome::CompatibilityStage(serde_json::json!({
                    "uploadIntentId": upload,
                    "attachmentLinkId": "link-stage",
                    "sourceId": format!("attachment-{upload}"),
                    "state": "available",
                    "status": "scan_pending",
                    "id": format!("attachment-{upload}"),
                    "attachmentSetId": set,
                }))
            );

            // Scan reject: 423 code ATTACHMENT_NOT_AVAILABLE.
            let (set, _, upload, _) =
                seed(&mut connection, "reject", "expense_claim", "claim-7", "receipt", "record", 10_000)
                    .await;
            let spec = Spec::new(set.clone(), true);
            let rejecting = StubScanner {
                calls: Arc::new(Mutex::new(Vec::new())),
                state: "malware_rejected".into(),
            };
            let rejected = {
                let (a, w, s) = (StubAuthority::default(), StubWriter::default(), rejecting);
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, spec.clone(), &upload, "actor", BYTES, Some("text/csv"), Some("8")).await
                    })
                })
                .await
            };
            assert_eq!(error_code(&rejected), "ATTACHMENT_NOT_AVAILABLE");

            // Compat context drift: 409 before any load/write.
            let mut drift = Spec::new(set.clone(), true);
            drift.purpose_key = "merchant_receipt";
            let drifted_ctx = {
                let (a, w, s) = (StubAuthority::default(), StubWriter::default(), scanner.clone());
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, drift.clone(), &upload, "actor", BYTES, Some("text/csv"), Some("8")).await
                    })
                })
                .await
            };
            assert_eq!(error_code(&drifted_ctx), "ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED");

            // Deferred owners fail closed at the plan.
            for (owner, code) in [
                ("leave_request", "ATTACHMENT_UPLOAD_UNAVAILABLE"),
                ("project", "NATIVE_PROJECT_FILES_REQUIRED"),
            ] {
                let mut deferred = Spec::new(set.clone(), false);
                deferred.owner_type = owner;
                let result = {
                    let (a, w, s) = (StubAuthority::default(), StubWriter::default(), scanner.clone());
                    let upload = upload.clone();
                    run(&pool, move |c| {
                        Box::pin(async move {
                            call(c, &a, &w, &s, deferred.clone(), &upload, "actor", BYTES, Some("text/csv"), Some("8")).await
                        })
                    })
                    .await
                };
                assert_eq!(error_code(&result), code, "{owner}");
            }

            // Storage full surfaces the 507 code; unit rolls back.
            let (set, _, upload, _) =
                seed(&mut connection, "full", "expense_claim", "claim-8", "receipt", "record", 10_000)
                    .await;
            let spec = Spec::new(set.clone(), false);
            let full = {
                let w = StubWriter { store: Arc::new(Mutex::new(HashMap::new())), puts: Arc::new(Mutex::new(Vec::new())), full: true };
                let (a, s) = (StubAuthority::default(), scanner.clone());
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, spec.clone(), &upload, "actor", BYTES, Some("text/csv"), Some("8")).await
                    })
                })
                .await
            };
            assert_eq!(error_code(&full), "UPLOAD_STORAGE_FULL");

            // Lost-response retry: bytes already quarantined from a
            // rolled-back unit replay through AlreadyStored.
            let (set, _, upload, key) =
                seed(&mut connection, "lost", "expense_claim", "claim-9", "receipt", "record", 10_000)
                    .await;
            let spec = Spec::new(set.clone(), false);
            let writer = StubWriter::default();
            let checksum = crate::application::attachment_upload::upload_preflight(
                &spec.reservation(),
                Some("text/csv"),
                Some("8"),
                BYTES,
            )
            .unwrap();
            writer
                .put_once(&key, BYTES, "text/csv", &checksum)
                .await
                .unwrap();
            let retried = {
                let (a, w, s) = (StubAuthority::default(), writer.clone(), scanner.clone());
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, spec.clone(), &upload, "actor", BYTES, Some("text/csv"), Some("8")).await
                    })
                })
                .await
            }
            .unwrap();
            assert!(matches!(
                retried,
                CompleteGenericUploadOutcome::NonCompatibility(_)
            ));
            let rows: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM attachments WHERE upload_id=$1",
            )
            .bind(&upload)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(rows, 1);

            // Compatibility bind-immediately diverts to the caller
            // outcome: complete+scan done, no bind writes at all.
            let (set, link, upload, _) = seed(
                &mut connection,
                "bind",
                "employee_request",
                "req-1",
                "request_evidence",
                "action",
                10_000,
            )
            .await;
            let bind_spec = Spec {
                set: set.clone(),
                compatibility: true,
                owner_type: "employee_request",
                purpose: "request_evidence",
                component_kind: "action",
                component_ref: Some("legacy-upload-adapter"),
                purpose_key: "request_evidence",
            };
            let bound = {
                let (a, w, s) = (StubAuthority::default(), StubWriter::default(), scanner.clone());
                let upload = upload.clone();
                run(&pool, move |c| {
                    Box::pin(async move {
                        call(c, &a, &w, &s, bind_spec.clone(), &upload, "actor", BYTES, Some("text/csv"), Some("8")).await
                    })
                })
                .await
            }
            .unwrap();
            assert_eq!(
                bound,
                CompleteGenericUploadOutcome::CompatibilityBind {
                    source_id: format!("attachment-{upload}"),
                    link_id: link.clone(),
                    set_id: set.clone(),
                    expected_version: 3,
                }
            );
            let (set_state, link_state): (String, String) = sqlx::query_as(
                "SELECT s.state,l.state FROM attachment_sets s \
                 JOIN attachment_links l ON l.set_id=s.id WHERE s.id=$1",
            )
            .bind(&set)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!((set_state.as_str(), link_state.as_str()), ("draft", "draft"));
        })
        .await;
    }

    #[test]
    fn stage1_refusals_keep_retained_codes() {
        let pending = stage_pending();
        assert_eq!(pending.code, "ATTACHMENT_UPLOAD_UNAVAILABLE");
        assert_eq!(pending.kind, Fk::Unavailable);
        let unavailable = uploads_unavailable();
        assert_eq!(unavailable.code, "FILES_UPLOADS_UNAVAILABLE");
        assert_eq!(unavailable.kind, Fk::Unavailable);
        let owner = owner_unavailable();
        assert_eq!(owner.code, "ATTACHMENT_OWNER_UNAVAILABLE");
        assert_eq!(owner.kind, Fk::Unavailable);
    }
}
