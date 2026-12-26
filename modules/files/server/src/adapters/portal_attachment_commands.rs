//! PostgreSQL production implementation of the Files-side
//! [`PortalAttachmentCommands`] port.
//!
//! Sets metadata, link status, create-set and withdraw delegate to the
//! landed generic Files use cases (`list_attachment_sets`,
//! `attachment_link_status`, `create_attachment_set`,
//! `withdraw_attachment`) on one serializable unit per command, with the
//! composition authority port bridged into each generic authority seam.
//! Reserve and upload have no generic Rust use case yet, so they are
//! implemented here directly over the Files ledger, mirroring the TS
//! `reserveAttachmentFile` / `completeAttachmentUpload` decisions for the
//! fixed portal policy (`customer_access_binding` /
//! `customer_support_evidence` / `action`) and the landed Rust support
//! intake SQL shapes (advisory locks, exact-row witnesses, re-authorize
//! after the write). The object put goes through the composition-bound
//! quarantine writer port inside the unit, as the TS service put before
//! its metadata transaction; a later transaction failure leaves the
//! quarantined object for the existing cleanup sweep, never a readable
//! source.
//!
//! No method opens a transaction on a caller connection: this adapter
//! owns a Holding `PgPool`, begins one SERIALIZABLE transaction per
//! command, sets the isolation as its first statement, and commits only
//! when the exact witnessed rows and the re-authorization both hold.
use crate::adapters::attachment_command_postgres::withdraw_attachment;
use crate::adapters::attachment_create_set_postgres::{
    AttachmentCreateSetAuthority, PostgresAttachmentCreateSet,
};
use crate::adapters::attachment_create_set_use_cases::{
    AttachmentCreateSetEnvironment, AttachmentIntakeReadiness, CreateSetCall,
    create_attachment_set,
};
use crate::adapters::attachment_read_postgres::PostgresAttachmentRead;
use crate::adapters::attachment_read_use_cases::{
    AttachmentTargetAuthority, attachment_link_status, list_attachment_sets,
};
use crate::adapters::local_field_quarantine_writer::{
    FieldQuarantinePublication, LocalFieldQuarantineWriter,
};
use crate::application::attachment_command::{
    AttachmentWithdrawAuthority, WithdrawAttachmentRequest, WithdrawTarget,
};
use crate::application::portal_attachment_commands::{
    PORTAL_COMPONENT_KIND, PORTAL_PURPOSE_KEY, PORTAL_TARGET_TYPE, PortalAttachmentAuthority,
    PortalAttachmentCommands, PortalAttachmentCommandsFuture, PortalAttachmentPutOutcome,
    PortalAttachmentQuarantineWriter, PortalAttachmentTargetFacts, PortalAttachmentWorkActor,
    PortalCreateSetBody, PortalReserveFileBody, PortalWithdrawFacts, reserve_reply,
    upload_preflight, upload_reply, valid_create_set_body, valid_reserve_file_body,
    valid_work_actor,
};
use crate::domain::attachment_command::valid_command_key;
use crate::domain::attachment_create_set::{CreateAttachmentSetInput, stable_id};
use crate::domain::attachment_features::ATTACHMENT_RESERVATION_MS;
use crate::domain::attachment_link::assert_attachment_media;
use crate::domain::attachment_policy::attachment_policy;
use crate::domain::attachment_read::{
    AttachmentListFilter, AttachmentReader, AttachmentTarget, AttachmentTargetScope, js_trim,
};
use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{PgConnection, PgPool, Row, Transaction};

type SerialTx<'c> = Transaction<'c, sqlx::Postgres>;

type TxError = erpx_platform_runtime_server::public::postgres::PgTransactionError<BusinessError>;

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}
fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
fn backend_unavailable() -> BusinessError {
    unavailable(
        "CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE",
        "The customer file backend is unavailable.",
    )
}
fn area_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CUSTOMER_PORTAL_ATTACHMENT_UNAVAILABLE",
        "This customer file area is unavailable.",
    )
}
fn set_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_SET_NOT_FOUND",
        "Attachment set not found.",
    )
}
fn upload_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "UPLOAD_NOT_FOUND",
        "Upload intent not found or expired.",
    )
}
fn upload_conflict() -> BusinessError {
    conflict(
        "UPLOAD_CONFLICT",
        "This upload reservation changed. Reload before retrying.",
    )
}
fn changed() -> BusinessError {
    conflict(
        "ATTACHMENT_TARGET_CHANGED",
        "The record changed. Refresh before retrying.",
    )
}
fn policy_unknown() -> BusinessError {
    invalid(
        "ATTACHMENT_POLICY_UNKNOWN",
        "This file purpose is not registered for the selected record and context.",
    )
}
fn idempotency_conflict() -> BusinessError {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key was already used for another file reservation.",
    )
}
fn cross_company() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ATTACHMENT_CROSS_COMPANY",
        "Files cannot cross Companies.",
    )
}
fn command_key_error() -> BusinessError {
    invalid(
        "COMMAND_KEY_REQUIRED",
        "A valid Idempotency-Key is required.",
    )
}

fn business<E: Into<TxError>>(error: E) -> BusinessError {
    match error.into() {
        TxError::Business(error) => error,
        TxError::Persistence(error) => BusinessError::new(
            FailureKind::Unavailable,
            error.code,
            "The customer file backend is unavailable.",
        ),
    }
}

fn event_id() -> String {
    format!("attachment-event-{}", uuid::Uuid::new_v4())
}

fn safe_details(value: serde_json::Value) -> String {
    value.to_string().replace('<', "\\u003c")
}

fn to_value<T: serde::Serialize>(value: T) -> Result<serde_json::Value, BusinessError> {
    serde_json::to_value(value).map_err(|_| backend_unavailable())
}

/// Local-disk quarantine writer over the landed
/// [`LocalFieldQuarantineWriter`]: an exclusive put that succeeds as
/// already-stored only when the identical bytes are present.
pub struct LocalPortalAttachmentQuarantineWriter {
    inner: LocalFieldQuarantineWriter,
}

impl LocalPortalAttachmentQuarantineWriter {
    pub fn new(inner: LocalFieldQuarantineWriter) -> Self {
        Self { inner }
    }
    pub fn inner(&self) -> &LocalFieldQuarantineWriter {
        &self.inner
    }
}

impl PortalAttachmentQuarantineWriter for LocalPortalAttachmentQuarantineWriter {
    fn put_once<'a>(
        &'a self,
        key: &'a str,
        bytes: &'a [u8],
        media_type: &'a str,
        checksum_sha256: &'a str,
        now: i64,
    ) -> PortalAttachmentCommandsFuture<'a, PortalAttachmentPutOutcome> {
        Box::pin(async move {
            let publication = FieldQuarantinePublication {
                key: key.to_owned(),
                bytes: bytes.to_vec(),
                media_type: media_type.to_owned(),
                checksum_sha256: checksum_sha256.to_owned(),
                uploaded_at: now,
            };
            let lock = self.inner.lock_object(key).await?;
            let receipt = self.inner.publish_locked(publication, lock).await?;
            Ok(if receipt.created() {
                PortalAttachmentPutOutcome::Stored
            } else {
                PortalAttachmentPutOutcome::AlreadyStored
            })
        })
    }
}

struct ReadAuthorityBridge<'a, A> {
    authority: &'a A,
    work: &'a PortalAttachmentWorkActor,
}

impl<A: PortalAttachmentAuthority> AttachmentTargetAuthority for ReadAuthorityBridge<'_, A> {
    fn authorize_read<'a>(
        &'a self,
        c: &'a mut PgConnection,
        _reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        let work = self.work;
        let target_type = target.target_type;
        let target_id = target.target_id;
        let purpose_key = target.purpose_key;
        let component_kind = target.component_kind;
        Box::pin(async move {
            let facts = target_facts(work, target_type, target_id, purpose_key, component_kind);
            self.authority.authorize_read(c, &facts).await
        })
    }
}

struct CreateAuthorityBridge<'a, A> {
    authority: &'a A,
    work: &'a PortalAttachmentWorkActor,
}

impl<A: PortalAttachmentAuthority> AttachmentCreateSetAuthority for CreateAuthorityBridge<'_, A> {
    fn authorize_read<'a>(
        &'a self,
        c: &'a mut PgConnection,
        _reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        let work = self.work;
        let target_type = target.target_type;
        let target_id = target.target_id;
        let purpose_key = target.purpose_key;
        let component_kind = target.component_kind;
        Box::pin(async move {
            let facts = target_facts(work, target_type, target_id, purpose_key, component_kind);
            self.authority.authorize_read(c, &facts).await
        })
    }

    fn authorize_write<'a>(
        &'a self,
        c: &'a mut PgConnection,
        _reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        let work = self.work;
        let target_type = target.target_type;
        let target_id = target.target_id;
        let purpose_key = target.purpose_key;
        let component_kind = target.component_kind;
        Box::pin(async move {
            let facts = target_facts(work, target_type, target_id, purpose_key, component_kind);
            self.authority.authorize_write(c, &facts).await
        })
    }

    fn lock_leave_mutation<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _reader: &'a AttachmentReader,
        _target: &'a AttachmentTarget<'a>,
        _expected_target_version: i64,
    ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError> {
        // Portal sets are never leave_request targets, so the generic
        // create use case never calls this; stay fail-closed if it does.
        Box::pin(async move {
            Err(
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                    BusinessError::new(
                        FailureKind::Unavailable,
                        "LEAVE_ATTACHMENT_ADAPTER_UNAVAILABLE",
                        "Leave evidence access is not ready.",
                    ),
                ),
            )
        })
    }

    fn intake_readiness<'a>(
        &'a self,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
        self.authority.intake_readiness(v2_enabled_effective)
    }
}

struct WithdrawAuthorityBridge<'a, A> {
    authority: &'a A,
    work: &'a PortalAttachmentWorkActor,
}

fn withdraw_facts<'a>(
    work: &'a PortalAttachmentWorkActor,
    target: &'a WithdrawTarget<'a>,
) -> PortalWithdrawFacts<'a> {
    PortalWithdrawFacts {
        user_id: &work.user_id,
        email: &work.email,
        company_id: target.company_id,
        branch_id: target.branch_id,
        department_id: target.department_id,
        binding_id: &work.binding_id,
        assignment_id: &work.assignment_id,
        role: &work.role,
        link_id: target.link_id,
        set_id: target.set_id,
        target_type: target.target_type,
        target_id: target.target_id,
        purpose_key: target.purpose_key,
        component_kind: target.component_kind,
        expected_target_version: target.expected_target_version,
        created_by: target.created_by,
    }
}

impl<A: PortalAttachmentAuthority> AttachmentWithdrawAuthority for WithdrawAuthorityBridge<'_, A> {
    fn authorize_withdraw<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target: &'a WithdrawTarget<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let facts = withdraw_facts(self.work, target);
        Box::pin(async move { self.authority.authorize_withdraw(c, &facts).await })
    }

    fn revalidate_withdraw<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target: &'a WithdrawTarget<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let facts = withdraw_facts(self.work, target);
        Box::pin(async move { self.authority.authorize_withdraw(c, &facts).await })
    }
}

fn target_facts<'a>(
    work: &'a PortalAttachmentWorkActor,
    target_type: &'a str,
    target_id: &'a str,
    purpose_key: &'a str,
    component_kind: &'a str,
) -> PortalAttachmentTargetFacts<'a> {
    PortalAttachmentTargetFacts {
        user_id: &work.user_id,
        email: &work.email,
        company_id: &work.company_id,
        binding_id: &work.binding_id,
        assignment_id: &work.assignment_id,
        role: &work.role,
        target_type,
        target_id,
        purpose_key,
        component_kind,
    }
}

fn portal_facts<'a>(
    work: &'a PortalAttachmentWorkActor,
    target_id: &'a str,
) -> PortalAttachmentTargetFacts<'a> {
    target_facts(
        work,
        PORTAL_TARGET_TYPE,
        target_id,
        PORTAL_PURPOSE_KEY,
        PORTAL_COMPONENT_KIND,
    )
}

fn reader(work: &PortalAttachmentWorkActor, now: i64) -> Result<AttachmentReader, BusinessError> {
    valid_work_actor(work)?;
    let company_id = CompanyId::new(work.company_id.clone()).map_err(|_| {
        BusinessError::invalid(
            "ATTACHMENT_ACTOR_INVALID",
            "Use the verified customer file actor.",
        )
    })?;
    AttachmentReader::new(
        work.user_id.clone(),
        company_id,
        None,
        None,
        now.saturating_add(60_000),
    )
}

fn valid_holding_id(holding_id: &str) -> bool {
    !holding_id.is_empty()
        && holding_id.chars().count() <= 200
        && !holding_id.contains('\0')
        && !holding_id
            .split(['/', '\\'])
            .any(|part| matches!(part, "." | ".."))
}

/// Production [`PortalAttachmentCommands`] over one Holding pool.
/// Composition constructs one per Holding with that Holding's pool,
/// authority port, quarantine writer, holding id (the object-key prefix
/// the retired TS service derived from the work context) and feature
/// environment snapshot, then binds it behind the customer-360 router
/// backend's `with_commands`.
pub struct PgPortalAttachmentCommands<A, W> {
    pool: PgPool,
    authority: A,
    writer: W,
    holding_id: String,
    environment: AttachmentCreateSetEnvironment,
    clock: std::sync::Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl<A: PortalAttachmentAuthority, W> PgPortalAttachmentCommands<A, W> {
    pub fn new(
        pool: PgPool,
        authority: A,
        writer: W,
        holding_id: impl Into<String>,
        environment: AttachmentCreateSetEnvironment,
    ) -> Self {
        Self {
            pool,
            authority,
            writer,
            holding_id: holding_id.into(),
            environment,
            clock: std::sync::Arc::new(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_millis().min(i64::MAX as u128) as i64)
                    .unwrap_or(0)
            }),
        }
    }

    pub fn with_clock(mut self, clock: std::sync::Arc<dyn Fn() -> i64 + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    fn now(&self) -> Result<i64, BusinessError> {
        let now = (self.clock)();
        if now <= 0 {
            return Err(backend_unavailable());
        }
        Ok(now)
    }

    async fn begin(&self) -> Result<SerialTx<'_>, BusinessError> {
        let mut tx = self.pool.begin().await.map_err(business)?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .map_err(business)?;
        Ok(tx)
    }

    async fn require_writable(&self) -> Result<(), BusinessError> {
        if !self.environment.v2_enabled {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENTS_DISABLED",
                "The attachment platform is not enabled for this release.",
            ));
        }
        let readiness = self
            .authority
            .intake_readiness(true)
            .await
            .map_err(business)?;
        if !readiness.ready || !readiness.enabled || !readiness.preview_ready {
            return Err(unavailable(
                "ATTACHMENT_SCANNER_UNAVAILABLE",
                "File intake is unavailable until the malware scanner and current signatures are ready.",
            ));
        }
        if self.environment.uploads_frozen {
            return Err(unavailable(
                "ATTACHMENT_UPLOAD_FREEZE",
                "File intake is briefly paused for storage reconciliation.",
            ));
        }
        Ok(())
    }
}

impl<A: PortalAttachmentAuthority, W: PortalAttachmentQuarantineWriter>
    PgPortalAttachmentCommands<A, W>
{
    async fn sets_metadata_inner(
        &self,
        work: &PortalAttachmentWorkActor,
        target_id: &str,
        expected_target_version: Option<i64>,
    ) -> Result<serde_json::Value, BusinessError> {
        let reader = reader(work, self.now()?)?;
        if target_id != work.binding_id {
            return Err(area_unavailable());
        }
        let filter = AttachmentListFilter::new(
            PORTAL_TARGET_TYPE,
            target_id,
            Some(PORTAL_PURPOSE_KEY.to_owned()),
            Some(PORTAL_COMPONENT_KIND.to_owned()),
            expected_target_version,
        )?;
        let now = self.now()?;
        let mut tx = self.begin().await?;
        let bridge = ReadAuthorityBridge {
            authority: &self.authority,
            work,
        };
        let ports = PostgresAttachmentRead::new(bridge);
        let views = list_attachment_sets(&mut tx, &ports, &reader, &filter, false, now)
            .await
            .map_err(business)?;
        tx.commit().await.map_err(business)?;
        to_value(views)
    }

    async fn link_status_inner(
        &self,
        work: &PortalAttachmentWorkActor,
        link_id: &str,
    ) -> Result<serde_json::Value, BusinessError> {
        let now = self.now()?;
        let reader = reader(work, now)?;
        let mut tx = self.begin().await?;
        let bridge = ReadAuthorityBridge {
            authority: &self.authority,
            work,
        };
        let ports = PostgresAttachmentRead::new(bridge);
        let view = attachment_link_status(&mut tx, &ports, &reader, link_id, false, now)
            .await
            .map_err(business)?;
        tx.commit().await.map_err(business)?;
        to_value(view)
    }

    async fn create_set_inner(
        &self,
        work: &PortalAttachmentWorkActor,
        body: &PortalCreateSetBody,
        key: &str,
    ) -> Result<serde_json::Value, BusinessError> {
        if !valid_command_key(key) {
            return Err(command_key_error());
        }
        if !valid_create_set_body(body) || body.target_id != work.binding_id {
            return Err(invalid(
                "ATTACHMENT_REQUEST_INVALID",
                "Review the file request.",
            ));
        }
        let now = self.now()?;
        let reader = reader(work, now)?;
        let input = CreateAttachmentSetInput {
            target_type: body.target_type.clone(),
            target_id: body.target_id.clone(),
            component_kind: body.component_kind.clone(),
            component_ref: body.component_ref.clone(),
            purpose_key: body.purpose_key.clone(),
            expected_target_version: body.expected_target_version,
        };
        let mut tx = self.begin().await?;
        let bridge = CreateAuthorityBridge {
            authority: &self.authority,
            work,
        };
        let ports = PostgresAttachmentCreateSet::new(bridge);
        let view = create_attachment_set(
            &mut *tx,
            &ports,
            &reader,
            &input,
            CreateSetCall {
                idempotency_key: key,
                environment: &self.environment,
                compatibility_adapter: false,
                now,
            },
        )
        .await
        .map_err(business)?;
        tx.commit().await.map_err(business)?;
        to_value(view)
    }

    async fn withdraw_inner(
        &self,
        work: &PortalAttachmentWorkActor,
        link_id: &str,
        reason: &str,
        key: &str,
    ) -> Result<serde_json::Value, BusinessError> {
        valid_work_actor(work)?;
        let now = self.now()?;
        let reader = reader(work, now)?;
        let mut tx = self.begin().await?;
        let bridge = WithdrawAuthorityBridge {
            authority: &self.authority,
            work,
        };
        withdraw_attachment(
            &mut tx,
            &bridge,
            WithdrawAttachmentRequest {
                actor_id: &work.user_id,
                company_id: &work.company_id,
                link_id,
                reason,
                command_key: key,
                now,
            },
        )
        .await
        .map_err(business)?;
        // The portal withdraw reply is the canonical link status, exactly
        // as the retained native portal client validated it: withdrawn
        // state with a withdrawn-at fact, read back in the same unit.
        let read_bridge = ReadAuthorityBridge {
            authority: &self.authority,
            work,
        };
        let ports = PostgresAttachmentRead::new(read_bridge);
        let view = attachment_link_status(&mut tx, &ports, &reader, link_id, false, now)
            .await
            .map_err(business)?;
        tx.commit().await.map_err(business)?;
        to_value(view)
    }
}

impl<A: PortalAttachmentAuthority, W: PortalAttachmentQuarantineWriter>
    PgPortalAttachmentCommands<A, W>
{
    #[allow(clippy::too_many_arguments)]
    async fn reserve_file_inner(
        &self,
        work: &PortalAttachmentWorkActor,
        set_id: &str,
        body: &PortalReserveFileBody,
        key: &str,
    ) -> Result<serde_json::Value, BusinessError> {
        valid_work_actor(work)?;
        if !valid_command_key(key) {
            return Err(command_key_error());
        }
        if !valid_reserve_file_body(body) {
            return Err(invalid(
                "ATTACHMENT_REQUEST_INVALID",
                "Review the file request.",
            ));
        }
        if !valid_holding_id(&self.holding_id) {
            return Err(changed());
        }
        self.require_writable().await?;
        let now = self.now()?;
        let company = work.company_id.as_str();
        let user = work.user_id.as_str();
        let mut tx = self.begin().await?;
        let c = &mut *tx;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("attachment-reserve:{company}"))
            .execute(&mut *c)
            .await
            .map_err(business)?;
        let set: Option<(String, String, String, String, i64, String, i64)> = sqlx::query_as(
            "SELECT target_type,target_id,purpose_key,component_kind,expected_target_version,\
             state,max_files FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE",
        )
        .bind(set_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(business)?;
        let (target_type, target_id, purpose, component, expected, state, max_files) =
            set.ok_or_else(set_missing)?;
        if target_type != PORTAL_TARGET_TYPE
            || purpose != PORTAL_PURPOSE_KEY
            || component != PORTAL_COMPONENT_KIND
        {
            return Err(policy_unknown());
        }
        if target_id != work.binding_id {
            return Err(area_unavailable());
        }
        let policy = attachment_policy(&target_type, &purpose, &component)?;
        let token = stable_id("attachment-upload", company, user, key);
        let link = format!(
            "attachment-link-{}",
            &token[token.len().saturating_sub(32)..]
        );
        let filename = js_trim(&body.filename);
        let caption = body
            .caption
            .as_deref()
            .map(js_trim)
            .filter(|value| !value.is_empty());
        type RecordedRow = (
            String,
            String,
            String,
            String,
            i64,
            Option<String>,
            Option<String>,
            i64,
        );
        let recorded: Option<RecordedRow> = sqlx::query_as(
            "SELECT u.attachment_set_id,u.attachment_link_id,u.original_name,u.media_type,\
             u.declared_bytes,l.caption,l.supersedes_link_id,u.expires_at \
             FROM upload_intents u JOIN attachment_links l ON l.id=u.attachment_link_id \
             WHERE u.id=$1 AND u.company_id=$2 AND u.created_by=$3",
        )
        .bind(&token)
        .bind(company)
        .bind(user)
        .fetch_optional(&mut *c)
        .await
        .map_err(business)?;
        if state != "draft" && recorded.is_none() {
            return Err(conflict(
                "ATTACHMENT_SET_LOCKED",
                "This file set is already bound or closed.",
            ));
        }
        if let Some((
            recorded_set,
            recorded_link,
            recorded_filename,
            recorded_media,
            recorded_bytes,
            recorded_caption,
            recorded_supersedes,
            expires_at,
        )) = recorded
        {
            if recorded_set != set_id
                || recorded_link != link
                || recorded_filename != filename
                || recorded_media != body.media_type
                || recorded_bytes != body.bytes
                || recorded_caption.as_deref() != caption
                || recorded_supersedes.is_some()
            {
                return Err(idempotency_conflict());
            }
            let facts = portal_facts(work, &target_id);
            let scope = self
                .authority
                .authorize_read(c, &facts)
                .await
                .map_err(business)?;
            if scope.company_id.as_str() != company {
                return Err(cross_company());
            }
            tx.commit().await.map_err(business)?;
            return Ok(reserve_reply(&token, &link, expires_at));
        }
        let facts = portal_facts(work, &target_id);
        let scope = self
            .authority
            .authorize_write(c, &facts)
            .await
            .map_err(business)?;
        if scope.company_id.as_str() != company {
            return Err(cross_company());
        }
        if state != "draft" {
            return Err(conflict(
                "ATTACHMENT_SET_LOCKED",
                "This file set is already bound or closed.",
            ));
        }
        if scope.version != expected {
            return Err(conflict(
                "ATTACHMENT_TARGET_CHANGED",
                "The record changed. Create a new file set for its current version.",
            ));
        }
        assert_attachment_media(policy, &body.media_type, body.bytes)?;
        if filename.is_empty()
            || filename.chars().count() > 255
            || caption.is_some_and(|value| value.chars().count() > 1000)
        {
            return Err(invalid(
                "ATTACHMENT_METADATA",
                "Check the filename and caption.",
            ));
        }
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_links WHERE set_id=$1 AND state IN ('draft','bound')",
        )
        .bind(set_id)
        .fetch_one(&mut *c)
        .await
        .map_err(business)?;
        if count >= max_files {
            return Err(invalid(
                "ATTACHMENT_LIMIT",
                "This file set accepts at most its configured number of files.",
            ));
        }
        let used: i64 = sqlx::query_scalar(
            "SELECT COALESCE(sum(bytes),0)::bigint FROM attachment_storage_ledger \
             WHERE company_id=$1 AND state IN ('reserved','stored')",
        )
        .bind(company)
        .fetch_one(&mut *c)
        .await
        .map_err(business)?;
        let pending: i64 = sqlx::query_scalar(
            "SELECT COALESCE(sum(declared_bytes),0)::bigint FROM upload_intents \
             WHERE company_id=$1 AND status='pending' AND expires_at>$2",
        )
        .bind(company)
        .bind(now)
        .fetch_one(&mut *c)
        .await
        .map_err(business)?;
        let limit = self
            .authority
            .storage_limit(c, company)
            .await
            .map_err(business)?
            .unwrap_or(9_007_199_254_740_991);
        if used
            .checked_add(pending)
            .and_then(|value| value.checked_add(body.bytes))
            .is_none_or(|value| value > limit)
        {
            return Err(invalid("STORAGE_QUOTA", "Company file storage is full."));
        }
        let expires_at = now
            .checked_add(ATTACHMENT_RESERVATION_MS)
            .ok_or_else(changed)?;
        let object_key = format!("{}/quarantine/{token}/original", self.holding_id);
        sqlx::query(
            "INSERT INTO attachment_links(id,set_id,caption,state,supersedes_link_id,created_by,\
             created_at,expires_at) VALUES($1,$2,$3,'draft',NULL,$4,$5,$6)",
        )
        .bind(&link)
        .bind(set_id)
        .bind(caption)
        .bind(user)
        .bind(now)
        .bind(expires_at)
        .execute(&mut *c)
        .await
        .map_err(business)?;
        sqlx::query(
            "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,\
             declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at,\
             owner_version,attachment_set_id,attachment_link_id,company_id,quarantine_key) \
             VALUES($1,'customer_access_binding',$2,$3,$4,$5,$6,$7,'pending',$8,$9,$10,$10,$11,$12,$13,$14,$7)",
        )
        .bind(&token)
        .bind(&target_id)
        .bind(&purpose)
        .bind(filename)
        .bind(&body.media_type)
        .bind(body.bytes)
        .bind(&object_key)
        .bind(user)
        .bind(expires_at)
        .bind(now)
        .bind(expected)
        .bind(set_id)
        .bind(&link)
        .bind(company)
        .execute(&mut *c)
        .await
        .map_err(business)?;
        sqlx::query("UPDATE attachment_links SET upload_intent_id=$1 WHERE id=$2 AND set_id=$3")
            .bind(&token)
            .bind(&link)
            .bind(set_id)
            .execute(&mut *c)
            .await
            .map_err(business)?;
        let details = safe_details(serde_json::json!({
            "filename": filename,
            "mediaType": body.media_type,
            "bytes": body.bytes,
        }));
        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,link_id,set_id,actor_id,action,\
             details_json,created_at) VALUES($1,$2,$3,$4,$5,'file.reserved',$6,$7)",
        )
        .bind(event_id())
        .bind(company)
        .bind(&link)
        .bind(set_id)
        .bind(user)
        .bind(details)
        .bind(now)
        .execute(&mut *c)
        .await
        .map_err(business)?;
        let exact: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM upload_intents u JOIN attachment_links l \
             ON l.id=u.attachment_link_id JOIN attachment_sets s ON s.id=l.set_id \
             WHERE u.id=$1 AND u.company_id=$2 AND u.created_by=$3 AND u.status='pending' \
               AND u.attachment_set_id=$4 AND u.attachment_link_id=$5 AND u.owner_type='customer_access_binding' \
               AND u.owner_id=$6 AND u.purpose=$7 AND u.owner_version=$8 \
               AND u.original_name=$9 AND u.media_type=$10 AND u.declared_bytes=$11 \
               AND u.quarantine_key=$12 AND u.staging_key=$12 AND u.expires_at=$13 \
               AND l.upload_intent_id=u.id AND l.attachment_id IS NULL AND l.created_by=$3 \
               AND l.state='draft' AND l.caption IS NOT DISTINCT FROM $14 \
               AND l.supersedes_link_id IS NULL \
               AND s.company_id=$2 AND s.state='draft' AND s.expected_target_version=$8 \
               AND s.target_type='customer_access_binding')",
        )
        .bind(&token)
        .bind(company)
        .bind(user)
        .bind(set_id)
        .bind(&link)
        .bind(&target_id)
        .bind(&purpose)
        .bind(expected)
        .bind(filename)
        .bind(&body.media_type)
        .bind(body.bytes)
        .bind(&object_key)
        .bind(expires_at)
        .bind(caption)
        .fetch_one(&mut *c)
        .await
        .map_err(business)?;
        if !exact {
            return Err(changed());
        }
        let after = self
            .authority
            .authorize_write(c, &facts)
            .await
            .map_err(business)?;
        if after != scope {
            return Err(changed());
        }
        tx.commit().await.map_err(business)?;
        Ok(reserve_reply(&token, &link, expires_at))
    }

    async fn upload_inner(
        &self,
        work: &PortalAttachmentWorkActor,
        upload_id: &str,
        content_type: Option<&str>,
        bytes: &[u8],
    ) -> Result<serde_json::Value, BusinessError> {
        valid_work_actor(work)?;
        self.require_writable().await?;
        let now = self.now()?;
        let company = work.company_id.as_str();
        let user = work.user_id.as_str();
        let mut tx = self.begin().await?;
        let c = &mut *tx;
        let row = sqlx::query(
            "SELECT u.attachment_set_id,u.attachment_link_id,u.owner_type,u.owner_id,u.purpose,\
             u.original_name,u.media_type,u.declared_bytes,u.quarantine_key,u.staging_key,u.status,\
             u.expires_at,u.owner_version,u.revision,s.target_type,s.target_id,s.component_kind,\
             s.purpose_key,s.expected_target_version,s.state set_state,l.state link_state,\
             l.created_by link_creator,l.attachment_id linked_source \
             FROM upload_intents u JOIN attachment_sets s ON s.id=u.attachment_set_id \
               AND s.company_id=u.company_id \
             JOIN attachment_links l ON l.id=u.attachment_link_id AND l.set_id=s.id \
             WHERE u.id=$1 AND u.company_id=$2 AND u.created_by=$3 FOR UPDATE OF u,s,l",
        )
        .bind(upload_id)
        .bind(company)
        .bind(user)
        .fetch_optional(&mut *c)
        .await
        .map_err(business)?
        .ok_or_else(upload_missing)?;
        let owner_type: String = row.get("owner_type");
        let target: String = row.get("owner_id");
        let purpose: String = row.get("purpose");
        if owner_type != PORTAL_TARGET_TYPE
            || row.get::<String, _>("target_type") != PORTAL_TARGET_TYPE
            || row.get::<String, _>("component_kind") != PORTAL_COMPONENT_KIND
            || row.get::<String, _>("target_id") != target
            || row.get::<String, _>("purpose_key") != purpose
            || purpose != PORTAL_PURPOSE_KEY
        {
            return Err(policy_unknown());
        }
        if target != work.binding_id {
            return Err(area_unavailable());
        }
        let set: String = row.get("attachment_set_id");
        let link: String = row.get("attachment_link_id");
        let media: String = row.get("media_type");
        let declared: i64 = row.get("declared_bytes");
        let expiry: i64 = row.get("expires_at");
        let status: String = row.get("status");
        let replay = matches!(status.as_str(), "uploaded" | "ready");
        let expected = row.get::<i64, _>("expected_target_version");
        let facts = portal_facts(work, &target);
        let before = if replay {
            self.authority
                .authorize_read(c, &facts)
                .await
                .map_err(business)?
        } else {
            self.authority
                .authorize_write(c, &facts)
                .await
                .map_err(business)?
        };
        if before.company_id.as_str() != company {
            return Err(cross_company());
        }
        let checksum = upload_preflight(&media, declared, content_type, bytes)?;
        let source = format!("attachment-{upload_id}");
        if replay {
            let stored: Option<(String, String)> = sqlx::query_as(
                "SELECT checksum_sha256,source_state FROM attachments WHERE id=$1 AND company_id=$2",
            )
            .bind(&source)
            .bind(company)
            .fetch_optional(&mut *c)
            .await
            .map_err(business)?;
            let (stored_checksum, state) = stored.ok_or_else(upload_conflict)?;
            if stored_checksum != checksum {
                return Err(upload_conflict());
            }
            tx.commit().await.map_err(business)?;
            return Ok(upload_reply(upload_id, &link, &source, &state));
        }
        if status != "pending" || expiry <= now {
            return Err(upload_missing());
        }
        if row.get::<String, _>("set_state") != "draft"
            || row.get::<String, _>("link_state") != "draft"
            || row.get::<Option<String>, _>("linked_source").is_some()
            || row.get::<i64, _>("owner_version") != expected
            || before.version != expected
            || row.get::<String, _>("link_creator") != user
        {
            return Err(conflict(
                "ATTACHMENT_TARGET_CHANGED",
                "The record changed after this file reservation. Create a file set for its current version.",
            ));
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
            return Err(upload_conflict());
        }
        let filename: String = row.get("original_name");
        let revision: i64 = row.get("revision");
        // Exclusive put before the metadata writes, as the TS service did:
        // Stored and verified AlreadyStored both proceed to the guarded
        // metadata phase below, which re-reads the intent under lock.
        let _outcome = self
            .writer
            .put_once(&object_key, bytes, &media, &checksum, now)
            .await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("attachment-upload:{company}:{upload_id}"))
            .execute(&mut *c)
            .await
            .map_err(business)?;
        let current = sqlx::query(
            "SELECT status,expires_at FROM upload_intents WHERE id=$1 AND company_id=$2 \
             AND created_by=$3 FOR UPDATE",
        )
        .bind(upload_id)
        .bind(company)
        .bind(user)
        .fetch_optional(&mut *c)
        .await
        .map_err(business)?
        .ok_or_else(upload_missing)?;
        let current_status: String = current.get("status");
        if matches!(current_status.as_str(), "uploaded" | "ready") {
            let stored: Option<(String, String)> = sqlx::query_as(
                "SELECT checksum_sha256,source_state FROM attachments WHERE id=$1 AND company_id=$2",
            )
            .bind(&source)
            .bind(company)
            .fetch_optional(&mut *c)
            .await
            .map_err(business)?;
            let (stored_checksum, state) = stored.ok_or_else(upload_conflict)?;
            if stored_checksum != checksum {
                return Err(upload_conflict());
            }
            tx.commit().await.map_err(business)?;
            return Ok(upload_reply(upload_id, &link, &source, &state));
        }
        if current_status != "pending" || current.get::<i64, _>("expires_at") <= now {
            return Err(upload_missing());
        }
        let byte_length = bytes.len() as i64;
        sqlx::query(
            "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,\
             original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,\
             detected_media_type,source_state) \
             VALUES($1,$2,'customer_access_binding',$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$8,'quarantined')",
        )
        .bind(&source)
        .bind(upload_id)
        .bind(&target)
        .bind(&purpose)
        .bind(&object_key)
        .bind(revision)
        .bind(&filename)
        .bind(&media)
        .bind(byte_length)
        .bind(&checksum)
        .bind(user)
        .bind(now)
        .bind(company)
        .execute(&mut *c)
        .await
        .map_err(business)?;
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
        .execute(&mut *c)
        .await
        .map_err(business)?
        .rows_affected();
        if updated != 1 {
            return Err(upload_conflict());
        }
        let linked = sqlx::query(
            "UPDATE attachment_links SET attachment_id=$1 WHERE id=$2 AND set_id=$3 \
             AND state='draft' AND attachment_id IS NULL",
        )
        .bind(&source)
        .bind(&link)
        .bind(&set)
        .execute(&mut *c)
        .await
        .map_err(business)?
        .rows_affected();
        if linked != 1 {
            return Err(upload_conflict());
        }
        let scan_id = format!("attachment-scan-{}", uuid::Uuid::new_v4());
        let ledger_id = format!("attachment-storage-{}", uuid::Uuid::new_v4());
        sqlx::query(
            "INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,created_at) \
             VALUES($1,$2,1,'pending',$3)",
        )
        .bind(&scan_id)
        .bind(&source)
        .bind(now)
        .execute(&mut *c)
        .await
        .map_err(business)?;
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
        .execute(&mut *c)
        .await
        .map_err(business)?;
        let details = safe_details(serde_json::json!({
            "checksum": checksum,
            "bytes": byte_length,
            "detectedMediaType": media,
        }));
        let event = event_id();
        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,\
             action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,'file.quarantined',$7,$8)",
        )
        .bind(&event)
        .bind(company)
        .bind(&source)
        .bind(&link)
        .bind(&set)
        .bind(user)
        .bind(details)
        .bind(now)
        .execute(&mut *c)
        .await
        .map_err(business)?;
        let exact: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM upload_intents u \
             JOIN attachment_links l ON l.id=u.attachment_link_id \
             JOIN attachment_sets s ON s.id=l.set_id \
             JOIN attachments a ON a.id=l.attachment_id \
             WHERE u.id=$1 AND u.company_id=$2 AND u.status='uploaded' \
               AND u.actual_bytes=$3 AND u.checksum_sha256=$4 AND u.detected_media_type=$5 \
               AND u.final_key=$6 AND l.id=$7 AND l.state='draft' AND l.set_id=$8 \
               AND l.upload_intent_id=u.id AND a.id=$9 AND a.upload_id=u.id \
               AND a.company_id=$2 AND a.object_key=$6 AND a.bytes=$3 \
               AND a.checksum_sha256=$4 AND a.detected_media_type=$5 \
               AND a.source_state='quarantined' AND s.state='draft' AND s.target_id=$10 \
               AND s.expected_target_version=$11 AND s.target_type='customer_access_binding') \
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
        .bind(&target)
        .bind(expected)
        .bind(&scan_id)
        .bind(&ledger_id)
        .bind(&event)
        .bind(user)
        .fetch_one(&mut *c)
        .await
        .map_err(business)?;
        if !exact {
            return Err(upload_conflict());
        }
        let after = self
            .authority
            .authorize_write(c, &facts)
            .await
            .map_err(business)?;
        if after != before {
            return Err(changed());
        }
        tx.commit().await.map_err(business)?;
        Ok(upload_reply(upload_id, &link, &source, "quarantined"))
    }
}

impl<A: PortalAttachmentAuthority, W: PortalAttachmentQuarantineWriter> PortalAttachmentCommands
    for PgPortalAttachmentCommands<A, W>
{
    fn sets_metadata<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        target_id: &'a str,
        expected_target_version: Option<i64>,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.sets_metadata_inner(work, target_id, expected_target_version)
                .await
        })
    }
    fn link_status<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        link_id: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move { self.link_status_inner(work, link_id).await })
    }
    fn create_set<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        body: &'a PortalCreateSetBody,
        key: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move { self.create_set_inner(work, body, key).await })
    }
    fn reserve_file<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        set_id: &'a str,
        body: &'a PortalReserveFileBody,
        key: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move { self.reserve_file_inner(work, set_id, body, key).await })
    }
    fn withdraw<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        link_id: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move { self.withdraw_inner(work, link_id, reason, key).await })
    }
    fn upload<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        upload_id: &'a str,
        content_type: Option<&'a str>,
        bytes: &'a [u8],
    ) -> PortalAttachmentCommandsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.upload_inner(work, upload_id, content_type, bytes)
                .await
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sha2::{Digest, Sha256};
    use std::sync::{Arc, Mutex};

    fn work() -> PortalAttachmentWorkActor {
        PortalAttachmentWorkActor {
            user_id: "customer-1".into(),
            email: "customer@example.test".into(),
            company_id: "company-1".into(),
            binding_id: "binding-1".into(),
            assignment_id: "customer-portal:binding-1".into(),
            role: "external_customer".into(),
        }
    }

    #[test]
    fn reader_and_holding_validation_fail_closed() {
        let selected = reader(&work(), 1_000).expect("valid work actor");
        assert_eq!(selected.user_id(), "customer-1");
        assert_eq!(selected.company_id().as_str(), "company-1");
        assert!(valid_holding_id("holding-1"));
        assert!(!valid_holding_id(""));
        assert!(!valid_holding_id("../outside"));
        assert!(!valid_holding_id("a/../b"));
        let mut staff = work();
        staff.role = "staff".into();
        assert_eq!(
            reader(&staff, 1_000).unwrap_err().code,
            "ATTACHMENT_ACTOR_INVALID"
        );
    }

    #[tokio::test]
    async fn local_writer_stores_once_then_recognizes_identical_bytes() {
        let root = tempfile::tempdir().expect("tempdir");
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))
                .expect("private tempdir");
        }
        let writer = LocalPortalAttachmentQuarantineWriter::new(
            LocalFieldQuarantineWriter::open(root.path(), 2).expect("writer"),
        );
        let bytes = b"a,b\n1,2\n";
        let checksum = hex::encode(Sha256::digest(bytes));
        let first = writer
            .put_once(
                "holding-1/quarantine/up-1/original",
                bytes,
                "text/csv",
                &checksum,
                1_000,
            )
            .await
            .expect("first put");
        assert_eq!(first, PortalAttachmentPutOutcome::Stored);
        let second = writer
            .put_once(
                "holding-1/quarantine/up-1/original",
                bytes,
                "text/csv",
                &checksum,
                1_001,
            )
            .await
            .expect("identical replay put");
        assert_eq!(second, PortalAttachmentPutOutcome::AlreadyStored);
        // Different bytes under the same key are an error, never an overwrite.
        let other = b"x,y\n9,9\n";
        let other_checksum = hex::encode(Sha256::digest(other));
        assert!(
            writer
                .put_once(
                    "holding-1/quarantine/up-1/original",
                    other,
                    "text/csv",
                    &other_checksum,
                    1_002,
                )
                .await
                .is_err()
        );
    }

    struct DriftAuthority;

    impl PortalAttachmentAuthority for DriftAuthority {
        fn authorize_read<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a PortalAttachmentTargetFacts<'a>,
        ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
            Box::pin(async move {
                AttachmentTargetScope::new(
                    CompanyId::new("company-1").unwrap(),
                    None,
                    None,
                    4,
                )
                .map_err(
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business,
                )
            })
        }

        fn authorize_write<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a PortalAttachmentTargetFacts<'a>,
        ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
            Box::pin(async move {
                AttachmentTargetScope::new(
                    CompanyId::new("company-1").unwrap(),
                    None,
                    None,
                    4,
                )
                .map_err(
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business,
                )
            })
        }

        fn authorize_withdraw<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a PortalWithdrawFacts<'a>,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { Ok(()) })
        }

        fn intake_readiness<'a>(
            &'a self,
            _: bool,
        ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
            Box::pin(async move {
                Ok(AttachmentIntakeReadiness {
                    enabled: true,
                    ready: true,
                    preview_ready: true,
                })
            })
        }
    }

    #[derive(Clone, Default)]
    struct RecordingWriter {
        puts: Arc<Mutex<Vec<String>>>,
    }

    impl PortalAttachmentQuarantineWriter for RecordingWriter {
        fn put_once<'a>(
            &'a self,
            key: &'a str,
            _: &'a [u8],
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> PortalAttachmentCommandsFuture<'a, PortalAttachmentPutOutcome> {
            Box::pin(async move {
                self.puts.lock().unwrap().push(key.to_owned());
                Ok(PortalAttachmentPutOutcome::Stored)
            })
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

    #[tokio::test]
    async fn upload_refuses_binding_version_drift_before_any_write() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            migrate(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            sqlx::query("INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,bound_at,bound_command_id,created_by,created_at,updated_at) VALUES('set-drift','company-1','branch',NULL,'customer_access_binding','binding-1','action','legacy-upload-adapter','customer_support_evidence',3,1,'internal','{}',1,10,'draft',NULL,NULL,'customer-1',1000,1000)")
                .execute(&mut *connection)
                .await
                .unwrap();
            sqlx::query("INSERT INTO attachment_links(id,set_id,state,withdrawn_by,withdrawal_reason,withdrawn_at,bound_at,binding_type,binding_id,created_by,created_at,expires_at) VALUES('link-drift','set-drift','draft',NULL,NULL,NULL,NULL,NULL,NULL,'customer-1',1000,10000)")
                .execute(&mut *connection)
                .await
                .unwrap();
            sqlx::query("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,quarantine_key,status,created_by,expires_at,created_at,updated_at,owner_version,attachment_set_id,attachment_link_id,company_id) VALUES('upload-drift','customer_access_binding','binding-1','customer_support_evidence','receipt.csv','text/csv',8,'holding-1/quarantine/upload-drift/original','holding-1/quarantine/upload-drift/original','pending','customer-1',10000,1000,1000,3,'set-drift','link-drift','company-1')")
                .execute(&mut *connection)
                .await
                .unwrap();
            sqlx::query("UPDATE attachment_links SET upload_intent_id='upload-drift' WHERE id='link-drift'")
                .execute(&mut *connection)
                .await
                .unwrap();
            drop(connection);
            let writer = RecordingWriter::default();
            let commands = PgPortalAttachmentCommands::new(
                pool.raw().clone(),
                DriftAuthority,
                writer.clone(),
                "holding-1",
                AttachmentCreateSetEnvironment {
                    v2_enabled: true,
                    v2_read_only: false,
                    uploads_frozen: false,
                },
            )
            .with_clock(Arc::new(|| 2_000));
            let error = commands
                .upload(&work(), "upload-drift", Some("text/csv"), b"a,b\n1,2\n")
                .await
                .unwrap_err();
            assert_eq!(error.code, "ATTACHMENT_TARGET_CHANGED");
            assert!(writer.puts.lock().unwrap().is_empty());
            let status: String = sqlx::query_scalar("SELECT status FROM upload_intents WHERE id='upload-drift'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(status, "pending");
            let sources: i64 = sqlx::query_scalar("SELECT count(*) FROM attachments WHERE id='attachment-upload-drift'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(sources, 0);
        })
        .await;
    }
}
