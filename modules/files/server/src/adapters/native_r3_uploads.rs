//! Native bare legacy uploads:
//! `POST /api/v1/holdings/{holding_slug}/uploads` and
//! `PUT /api/v1/holdings/{holding_slug}/uploads/{upload_id}/content`.
//!
//! Owner-local successor of the two retained TS handlers
//! (`platform/workplace/.../uploads/route.ts` POST and
//! `.../uploads/[id]/content/route.ts` PUT). The router owns transport
//! only (per-Holding host/slug targets, Origin, bounded bodies, schema);
//! [`PgUploads`] executes the retained order on one serializable Holding
//! unit: read-only refusal → command key → legacy policy → write
//! authorization → staff-task state → create-set + reserve (POST), and
//! read-only refusal → owner peel-off → universal reservation → media
//! match → compatibility-context recheck → intake → generic complete +
//! scan-now → compatibility bind (PUT), delegating every write to the
//! landed use cases and executor. Session/context resolution, owning-
//! record authority, intake readiness probes, the quarantine writer, the
//! scan drain, the compatibility bind and the peeled native legs stay
//! composition ports (see the lane report); nothing here mints authority
//! and a peeled or unwired leg fails closed, never falls through to TS.
//!
//! Standalone on purpose: the lead mounts it by adding the `pub mod`
//! lines in the lane report. It does not replace the retained
//! `attachment_http` bare routers, which stay unmounted fixtures.

use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc, time::SystemTime};

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{PgConnection, Row};

use crate::adapters::attachment_create_set_postgres::PostgresAttachmentCreateSet;
use crate::adapters::attachment_create_set_use_cases::{
    AttachmentCreateSetEnvironment, CreateSetCall, create_attachment_set,
};
use crate::adapters::attachment_reserve_postgres::{
    PostgresAttachmentReserve, StoragePolicySnapshot,
};
use crate::adapters::attachment_reserve_use_cases::{
    AttachmentReserveEnvironment, reserve_attachment_file,
};
use crate::adapters::generic_attachment_upload::{
    CompleteGenericUploadOutcome, complete_generic_upload_in_unit,
};
use crate::adapters::upload_peel_off::{UploadPeelOff, classify_upload_peel_off};
use crate::application::attachment_bare_upload::plan_bare_upload_create;
use crate::application::attachment_upload::{
    GenericUploadActor, GenericUploadAuthority, GenericUploadEnvironment,
    GenericUploadQuarantineWriter, GenericUploadReservation, GenericUploadScanner,
    require_upload_intake,
};
use crate::domain::attachment_create_set::CreateAttachmentSetInput;
use crate::domain::attachment_legacy_policy::legacy_attachment_policy;
use crate::domain::attachment_read::{AttachmentReader, AttachmentTarget, AttachmentTargetScope};
use crate::domain::attachment_reserve::ReserveFileInput;
use crate::domain::files_wave1b::{RD_FILES_APP_UNIVERSAL_RESERVATION, sql};
use crate::domain::native_r3_uploads as contract;

pub type UploadsFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

const COMMAND_BODY_LIMIT: usize = 8 * 1024;
const CONTENT_BODY_LIMIT: usize = 10 * 1024 * 1024;

/// Exact registered Holding target. The gateway pin owns host routing;
/// the router still proves the exact `(host, slug)` pair and the public
/// Origin per target, mirroring the retained attachment transports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

/// Composition-resolved Work context for one request. The authority port
/// below proves the session and selection; this struct only carries the
/// resolved facts across the owner boundary.
///
/// `sealed` optionally retains the composition resolver's sealed
/// `AuthorizedWorkContext` for this request only (r16w61 §1.6 seam):
/// the actor resolver may build the sealed-context dispatcher
/// actor from it, and the compat-bind factory receives the whole
/// context (flat facts plus this handle) and decides how its
/// minted Workflow authority revalidates actor currentness on the
/// caller's unit. It carries no authority by itself and must never
/// outlive the request (or unit) that resolved it; `None` means the
/// resolver proved flat facts only. Equality compares the flat
/// facts only; the sealed handle is an identity, not a comparable
/// value.
#[derive(Clone, Debug)]
pub struct UploadsContext {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub holding_id: String,
    pub expires_at: i64,
    pub sealed: Option<Arc<AuthorizedWorkContext>>,
}

impl UploadsContext {
    /// The sealed work context retained by the resolver, if any.
    pub fn sealed(&self) -> Option<&AuthorizedWorkContext> {
        self.sealed.as_deref()
    }
}

impl PartialEq for UploadsContext {
    fn eq(&self, other: &Self) -> bool {
        self.user_id == other.user_id
            && self.company_id == other.company_id
            && self.branch_id == other.branch_id
            && self.department_id == other.department_id
            && self.holding_id == other.holding_id
            && self.expires_at == other.expires_at
    }
}

/// Session/context resolution port (composition). Mirrors the retained
/// `requireWorkContext(holdingSlug)` step on both routes.
pub trait UploadsAuthority: Send + Sync {
    fn context<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> UploadsFuture<'a, UploadsContext>;
}

pub const TASK_STATE_SQL: &str = "SELECT state FROM staff_tasks WHERE id=$1 AND company_id=$2";

async fn migration_task_state(
    connection: &mut PgConnection,
    owner_id: &str,
    company_id: &str,
) -> Result<Option<String>, BusinessError> {
    let row = sqlx::query(TASK_STATE_SQL)
        .bind(owner_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| task_state_unavailable())?;
    match row {
        Some(row) => row
            .try_get::<Option<String>, _>("state")
            .map_err(|_| task_state_unavailable()),
        None => Ok(None),
    }
}

async fn resolve_task_state(
    connection: &mut PgConnection,
    port: Option<&(dyn UploadsTaskAuthorization + 'static)>,
    independent: bool,
    context: &UploadsContext,
    scope: &AttachmentTargetScope,
    owner_id: &str,
) -> Result<Option<String>, BusinessError> {
    require_sealed_context_match(context)?;
    match port {
        Some(port) => {
            port.authorized_task_state(connection, context, scope, owner_id)
                .await
        }
        None if !independent => {
            migration_task_state(connection, owner_id, scope.company_id.as_str()).await
        }
        None => {
            UnboundTaskAuthorization
                .authorized_task_state(connection, context, scope, owner_id)
                .await
        }
    }
}

fn work_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Review the current workspace and role.",
    )
}

fn sealed_facts_match(
    context: &UploadsContext,
    user_id: &str,
    holding_id: &str,
    expires_at: i64,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> bool {
    context.user_id == user_id
        && context.holding_id == holding_id
        && context.expires_at == expires_at
        && context.company_id == company_id
        && context.branch_id.as_deref() == branch_id
        && context.department_id.as_deref() == department_id
}

fn require_sealed_context_match(context: &UploadsContext) -> Result<(), BusinessError> {
    let Some(sealed) = context.sealed() else {
        return Ok(());
    };
    let workspace = sealed.selection().workspace();
    let matches = sealed_facts_match(
        context,
        sealed.user_id().as_str(),
        sealed.holding_id().as_str(),
        sealed.expires_at(),
        workspace.company_id.as_str(),
        workspace.branch_id.as_ref().map(|value| value.as_str()),
        workspace.department_id.as_ref().map(|value| value.as_str()),
    );
    if matches {
        Ok(())
    } else {
        Err(work_context_changed())
    }
}

fn task_state_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_TASK_STATE_UNAVAILABLE",
        "The staff task context is temporarily unavailable.",
    )
}

pub trait UploadsTaskAuthorization: Send + Sync {
    fn authorized_task_state<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        context: &'a UploadsContext,
        scope: &'a AttachmentTargetScope,
        owner_id: &'a str,
    ) -> UploadsFuture<'a, Option<String>>;
}

pub struct UnboundTaskAuthorization;

impl UploadsTaskAuthorization for UnboundTaskAuthorization {
    fn authorized_task_state<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _context: &'a UploadsContext,
        _scope: &'a AttachmentTargetScope,
        _owner_id: &'a str,
    ) -> UploadsFuture<'a, Option<String>> {
        Box::pin(async move { Err(task_state_unavailable()) })
    }
}

/// Scanner/preview readiness comes from the create-set authority port
/// (`AttachmentCreateSetAuthority::intake_readiness`, composition probes:
/// ClamAV ping + signature age, preview executables). The same triple
/// feeds the reserve gate and the generic-upload environment.
/// Compatibility-bind execution port (composition). Receives the exact
/// facts the generic executor diverted (`set_id`, `expected_version`)
/// plus the retained deterministic key `legacy-upload-bind-{upload_id}`,
/// and returns the bind result `data` for the 201 reply.
pub trait UploadsCompatBind: Send + Sync {
    fn bind_compat<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        context: &'a UploadsContext,
        set_id: &'a str,
        expected_version: i64,
        key: &'a str,
        now: i64,
    ) -> UploadsFuture<'a, serde_json::Value>;
}

/// Peeled native legs (finance journal, finance payment, field writer).
/// The retained PUT dispatches these ids to their native services before
/// the generic leg; composition binds that dispatch here. An unbound
/// dispatch must refuse every peeled leg — never complete it generically.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PeelLeg {
    FinanceJournal,
    FinancePayment,
    FieldWriter,
}

pub trait UploadsPeelDispatch: Send + Sync {
    fn peeled<'a>(
        &'a self,
        context: &'a UploadsContext,
        leg: PeelLeg,
        upload_id: &'a str,
        content_type: Option<&'a str>,
        bytes: &'a [u8],
    ) -> UploadsFuture<'a, (u16, serde_json::Value)>;
}

/// Fail-closed peel dispatch used until composition binds the native
/// legs: field-owned uploads keep the retained generic-service refusal;
/// finance legs refuse as unavailable. No peeled id ever falls through.
pub struct UnboundPeelDispatch;

pub struct CompleteUpload {
    pub upload_id: String,
    pub content_type: Option<String>,
    pub content_length: Option<String>,
    pub bytes: Vec<u8>,
}

/// Backend seam under the router. Returns the wire status and the full
/// `{data: …}` body; business errors keep their retained codes (the PUT
/// router maps `ATTACHMENT_NOT_AVAILABLE` → 423 and
/// `UPLOAD_STORAGE_FULL` → 507, exactly as the retained transport does).
pub trait UploadsBackend: Send + Sync {
    fn create_bare<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        input: contract::BareUploadInput,
    ) -> UploadsFuture<'a, (u16, serde_json::Value)>;

    fn complete_upload<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        call: CompleteUpload,
    ) -> UploadsFuture<'a, (u16, serde_json::Value)>;
}

/// Composition-supplied ports for [`PgUploads`]. `A` is the create-set
/// authority type behind `PostgresAttachmentCreateSet` /
/// `PostgresAttachmentReserve` (both delegate to it).
pub struct UploadsPorts<A> {
    pub authority: Arc<dyn UploadsAuthority>,
    pub create_authority: A,
    pub task_authorization: Option<Arc<dyn UploadsTaskAuthorization>>,
    pub independent_storage: bool,
    pub storage_policy_snapshot: Option<StoragePolicySnapshot>,
    pub generic_authority: Arc<dyn GenericUploadAuthority>,
    pub quarantine: Arc<dyn GenericUploadQuarantineWriter>,
    pub scanner: Arc<dyn GenericUploadScanner>,
    pub compat_bind: Arc<dyn UploadsCompatBind>,
    pub peel: Arc<dyn UploadsPeelDispatch>,
    /// Workspace-scoped uploads base the retained `uploadUrl` port
    /// appends `/{token}/content` to (composition workspace URL).
    pub upload_url_prefix: String,
    pub now: fn() -> i64,
}

pub fn system_now_millis() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// PostgreSQL executor over one Holding pool. Every request runs on one
/// serializable unit (`PgUnitOfWork` always begins serializable), which
/// is the transaction the retained use cases and executor require.
pub struct PgUploads<A> {
    pool: DatabasePool,
    ports: UploadsPorts<A>,
}

impl<A> PgUploads<A> {
    pub fn new(pool: DatabasePool, ports: UploadsPorts<A>) -> Self {
        Self { pool, ports }
    }
}

fn storage_reserve_ports<A>(
    authority: A,
    independent: bool,
    snapshot: Option<StoragePolicySnapshot>,
) -> PostgresAttachmentReserve<A> {
    if !independent {
        return PostgresAttachmentReserve::new(authority);
    }
    PostgresAttachmentReserve::with_storage_policy_snapshot(
        authority,
        snapshot.unwrap_or_default(),
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_UPLOADS_UNAVAILABLE",
        "File uploads are temporarily unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn reader(context: &UploadsContext) -> Result<AttachmentReader, BusinessError> {
    let company = CompanyId::new(context.company_id.as_str()).map_err(|_| {
        BusinessError::invalid(
            "ATTACHMENT_READ_INVALID",
            "Use a current selected Company reader.",
        )
    })?;
    AttachmentReader::new(
        context.user_id.clone(),
        company,
        context.branch_id.clone(),
        context.department_id.clone(),
        context.expires_at,
    )
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}

fn malformed() -> BusinessError {
    BusinessError::invalid("ATTACHMENT_REQUEST_INVALID", "Review the file request.")
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let key = unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .ok_or_else(contract::command_key_required)?;
    if !contract::valid_command_key(key) {
        return Err(contract::command_key_required());
    }
    Ok(key.to_owned())
}

fn create_environment() -> AttachmentCreateSetEnvironment {
    AttachmentCreateSetEnvironment {
        v2_enabled: crate::adapters::attachment_features::attachments_v2_enabled(),
        v2_read_only: crate::adapters::attachment_features::attachments_v2_read_only(),
        uploads_frozen: crate::adapters::attachment_features::attachment_uploads_frozen(),
    }
}

fn reserve_environment() -> AttachmentReserveEnvironment {
    AttachmentReserveEnvironment {
        v2_enabled: crate::adapters::attachment_features::attachments_v2_enabled(),
        uploads_frozen: crate::adapters::attachment_features::attachment_uploads_frozen(),
    }
}

impl<A> UploadsBackend for PgUploads<A>
where
    A: crate::adapters::attachment_create_set_postgres::AttachmentCreateSetAuthority
        + Clone
        + 'static,
{
    fn create_bare<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        input: contract::BareUploadInput,
    ) -> UploadsFuture<'a, (u16, serde_json::Value)> {
        Box::pin(async move {
            let context = self
                .ports
                .authority
                .context(host, holding_slug, headers)
                .await?;
            require_sealed_context_match(&context)?;
            // Retained order: the read-only branch precedes the key,
            // policy mapping and authorization on POST.
            contract::require_intake_open(
                crate::adapters::attachment_features::attachments_v2_read_only(),
            )?;
            let key = command_key(headers)?;
            let mapped = legacy_attachment_policy(&input.owner_type, &input.purpose)
                .ok_or_else(contract::purpose_unsupported)?;
            let reader = reader(&context)?;
            let unit = PgUnitOfWork::new(self.pool.clone());
            let create_ports =
                PostgresAttachmentCreateSet::new(self.ports.create_authority.clone());
            let reserve_ports = storage_reserve_ports(
                self.ports.create_authority.clone(),
                self.ports.independent_storage,
                self.ports.storage_policy_snapshot.clone(),
            );
            let task_authorization = self.ports.task_authorization.clone();
            let independent_storage = self.ports.independent_storage;
            let context = context.clone();
            let upload_url_prefix = self.ports.upload_url_prefix.clone();
            let now = (self.ports.now)();
            let holding_id = context.holding_id.clone();
            unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let create_ports = create_ports.clone();
                    let reserve_ports = reserve_ports.clone();
                    let task_authorization = task_authorization.clone();
                    let independent_storage = independent_storage;
                    let context = context.clone();
                    let upload_url_prefix = upload_url_prefix.clone();
                    let holding_id = holding_id.clone();
                    let input = input.clone();
                    let key = key.clone();
                    let reader = reader.clone();
                    Box::pin(async move {
                        use crate::adapters::attachment_create_set_use_cases::AttachmentSetCreatePorts as _;
                        let target = AttachmentTarget {
                            target_type: input.owner_type.as_str(),
                            target_id: input.owner_id.as_str(),
                            purpose_key: mapped.purpose_key,
                            component_kind: mapped.component_kind,
                        };
                        let scope = create_ports
                            .authorize_write(&mut *connection, &reader, &target)
                            .await?;
                        let task_state = if mapped.component_ref.is_none() {
                            resolve_task_state(
                                &mut *connection,
                                task_authorization.as_deref(),
                                independent_storage,
                                &context,
                                &scope,
                                input.owner_id.as_str(),
                            )
                            .await
                            .map_err(PgTransactionError::Business)?
                        } else {
                            None
                        };
                        let plan = plan_bare_upload_create(
                            &input.owner_type,
                            &input.purpose,
                            task_state.as_deref(),
                        )
                        .map_err(PgTransactionError::Business)?;
                        let expected_target_version =
                            input.expected_version.unwrap_or(scope.version);
                        let set_input = CreateAttachmentSetInput {
                            target_type: input.owner_type.clone(),
                            target_id: input.owner_id.clone(),
                            component_kind: plan.component_kind.to_owned(),
                            component_ref: Some(plan.component_ref.clone()),
                            purpose_key: plan.purpose_key.to_owned(),
                            expected_target_version,
                        };
                        let set = create_attachment_set(
                            &mut *connection,
                            &create_ports,
                            &reader,
                            &set_input,
                            CreateSetCall {
                                idempotency_key: &format!("{key}:set"),
                                environment: &create_environment(),
                                compatibility_adapter: true,
                                now,
                            },
                        )
                        .await?;
                        let reserve_input = ReserveFileInput {
                            filename: input.filename.clone(),
                            media_type: input.media_type.clone(),
                            bytes: input.bytes,
                            caption: None,
                            supersedes_link_id: None,
                        };
                        let reserved = reserve_attachment_file(
                            &mut *connection,
                            &reserve_ports,
                            &reader,
                            &holding_id,
                            &set.id,
                            &reserve_input,
                            &format!("{key}:file"),
                            &upload_url_prefix,
                            &reserve_environment(),
                            now,
                        )
                        .await?;
                        Ok(serde_json::json!({"data": {
                            "id": reserved.upload_intent_id,
                            "uploadIntentId": reserved.upload_intent_id,
                            "attachmentLinkId": reserved.attachment_link_id,
                            "uploadUrl": reserved.upload_url,
                            "expiresAt": reserved.expires_at,
                            "attachmentSetId": set.id,
                            "expectedTargetVersion": expected_target_version,
                        }}))
                    })
                })
                .await
                .map(|body| (201, body))
                .map_err(business)
        })
    }

    fn complete_upload<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        call: CompleteUpload,
    ) -> UploadsFuture<'a, (u16, serde_json::Value)> {
        let CompleteUpload {
            upload_id,
            content_type,
            content_length,
            bytes,
        } = call;
        Box::pin(async move {
            let context = self
                .ports
                .authority
                .context(host, holding_slug, headers)
                .await?;
            require_sealed_context_match(&context)?;
            // Retained order: read-only refusal precedes the owner
            // peel-off and every reservation fact on PUT.
            contract::require_intake_open(
                crate::adapters::attachment_features::attachments_v2_read_only(),
            )?;
            let unit = PgUnitOfWork::new(self.pool.clone());
            let generic_authority = self.ports.generic_authority.clone();
            let quarantine = self.ports.quarantine.clone();
            let scanner = self.ports.scanner.clone();
            let compat_bind = self.ports.compat_bind.clone();
            let create_authority = self.ports.create_authority.clone();
            let now = (self.ports.now)();
            let peel_context = context.clone();
            let peel_upload_id = upload_id.clone();
            let peel_content_type = content_type.clone();
            let peel_bytes = bytes.clone();
            let step = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let generic_authority = generic_authority.clone();
                    let quarantine = quarantine.clone();
                    let scanner = scanner.clone();
                    let compat_bind = compat_bind.clone();
                    let create_authority = create_authority.clone();
                    let context = context.clone();
                    let upload_id = upload_id.clone();
                    let content_type = content_type.clone();
                    let content_length = content_length.clone();
                    let bytes = bytes.clone();
                    Box::pin(async move {
                        complete_in_unit(
                            connection,
                            &generic_authority,
                            &quarantine,
                            &scanner,
                            &compat_bind,
                            &create_authority,
                            &context,
                            &upload_id,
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
            match step {
                CompleteStep::Done(status, body) => Ok((status, body)),
                CompleteStep::Peeled(leg) => {
                    self.ports
                        .peel
                        .peeled(
                            &peel_context,
                            leg,
                            &peel_upload_id,
                            peel_content_type.as_deref(),
                            &peel_bytes,
                        )
                        .await
                }
            }
        })
    }
}

enum CompleteStep {
    Done(u16, serde_json::Value),
    Peeled(PeelLeg),
}

/// One PUT inside the caller's serializable unit, in retained route
/// order. A peeled classification commits no writes (the unit holds only
/// probe reads) and is dispatched by the caller after the unit closes.
#[allow(clippy::too_many_arguments)]
async fn complete_in_unit<A>(
    connection: &mut PgConnection,
    generic_authority: &Arc<dyn GenericUploadAuthority>,
    quarantine: &Arc<dyn GenericUploadQuarantineWriter>,
    scanner: &Arc<dyn GenericUploadScanner>,
    compat_bind: &Arc<dyn UploadsCompatBind>,
    create_authority: &A,
    context: &UploadsContext,
    upload_id: &str,
    content_type: Option<&str>,
    content_length: Option<&str>,
    bytes: &[u8],
    now: i64,
) -> Result<CompleteStep, PgTransactionError<BusinessError>>
where
    A: crate::adapters::attachment_create_set_postgres::AttachmentCreateSetAuthority + 'static,
{
    let peel = classify_upload_peel_off(connection, upload_id, &context.company_id).await?;
    let leg = match peel {
        UploadPeelOff::Generic => None,
        UploadPeelOff::FinanceJournal => Some(PeelLeg::FinanceJournal),
        UploadPeelOff::FinancePayment => Some(PeelLeg::FinancePayment),
        UploadPeelOff::FieldWriter => Some(PeelLeg::FieldWriter),
    };
    if let Some(leg) = leg {
        return Ok(CompleteStep::Peeled(leg));
    }
    let text = sql(RD_FILES_APP_UNIVERSAL_RESERVATION).ok_or_else(|| {
        PgTransactionError::Business(BusinessError::new(
            FailureKind::Unavailable,
            "ATTACHMENT_OWNER_UNAVAILABLE",
            "File evidence ownership is unavailable.",
        ))
    })?;
    let row = sqlx::query(text)
        .bind(upload_id)
        .bind(context.user_id.as_str())
        .bind(context.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(contract::upload_not_found().into());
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
    contract::require_media_match(&media_type, content_type)
        .map_err(PgTransactionError::Business)?;
    if compatibility_adapter {
        contract::require_compat_context_ok(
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
    let readiness = create_authority
        .intake_readiness(crate::adapters::attachment_features::attachments_v2_enabled())
        .await?;
    let environment = GenericUploadEnvironment {
        v2_enabled: crate::adapters::attachment_features::attachments_v2_enabled(),
        v2_read_only: crate::adapters::attachment_features::attachments_v2_read_only(),
        uploads_frozen: crate::adapters::attachment_features::attachment_uploads_frozen(),
        scanner_enabled: readiness.enabled,
        scanner_ready: readiness.ready,
        preview_ready: readiness.preview_ready,
    };
    // Retained precedence: intake refusals land after the media and
    // compatibility-context checks (inside completeAttachmentUpload);
    // the executor re-runs the same gate first on this unit.
    require_upload_intake(&environment, compatibility_adapter)
        .map_err(PgTransactionError::Business)?;
    let actor = GenericUploadActor {
        user_id: context.user_id.clone(),
        company_id: context.company_id.clone(),
        branch_id: context.branch_id.clone(),
        department_id: context.department_id.clone(),
    };
    let outcome = complete_generic_upload_in_unit(
        connection,
        generic_authority.as_ref(),
        quarantine.as_ref(),
        scanner.as_ref(),
        &actor,
        upload_id,
        &reservation,
        content_type,
        content_length,
        bytes,
        &environment,
        now,
    )
    .await?;
    Ok(match outcome {
        CompleteGenericUploadOutcome::NonCompatibility(data)
        | CompleteGenericUploadOutcome::CompatibilityStage(data) => {
            CompleteStep::Done(202, serde_json::json!({"data": data}))
        }
        CompleteGenericUploadOutcome::CompatibilityBind {
            set_id,
            expected_version,
            ..
        } => {
            let key = format!("legacy-upload-bind-{upload_id}");
            let data = compat_bind
                .bind_compat(connection, context, &set_id, expected_version, &key, now)
                .await
                .map_err(PgTransactionError::Business)?;
            CompleteStep::Done(201, serde_json::json!({"data": data}))
        }
    })
}

// adapters: axum transport -----------------------------------------------------

struct UploadsState {
    targets: BTreeMap<(String, String), (Target, Arc<dyn UploadsBackend>)>,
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

/// PUT error map: the scan gate is 423 Locked and storage-full is 507,
/// exactly as the retained bare route answers (codes ride the
/// Conflict/Unavailable kinds in-process).
fn upload_error_response(error: BusinessError) -> Response {
    if error.code == "ATTACHMENT_NOT_AVAILABLE" || error.code == "UPLOAD_STORAGE_FULL" {
        let code = if error.code == "ATTACHMENT_NOT_AVAILABLE" {
            StatusCode::LOCKED
        } else {
            StatusCode::INSUFFICIENT_STORAGE
        };
        return (
            code,
            Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response();
    }
    error_response(error)
}

fn reply(status_code: u16, body: serde_json::Value) -> Response {
    let status = StatusCode::from_u16(status_code).unwrap_or(StatusCode::OK);
    let mut response = (status, Json(body)).into_response();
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

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid upload.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ATTACHMENT_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}

fn json_content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
    let value = unique_header(headers, header::CONTENT_TYPE)?.ok_or_else(malformed)?;
    let mut parts = value.split(';');
    let media_type = parts.next().unwrap_or_default().trim();
    if !media_type.eq_ignore_ascii_case("application/json")
        || parts.any(|part| !part.trim().eq_ignore_ascii_case("charset=utf-8"))
    {
        return Err(malformed());
    }
    Ok(())
}

fn resolve_target<'a>(
    state: &'a UploadsState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a (Target, Arc<dyn UploadsBackend>), BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn check_origin(target: &Target, headers: &HeaderMap) -> Result<(), BusinessError> {
    // Retained bare routes: a present Origin must equal the public
    // origin; an absent Origin is not rejected at the router.
    if unique_header(headers, header::ORIGIN)?.is_some_and(|origin| origin != target.origin) {
        return Err(contract::origin_forbidden());
    }
    Ok(())
}

fn reject_query(request: &Request) -> Result<(), BusinessError> {
    if request.uri().query().is_some_and(|value| !value.is_empty()) {
        return Err(malformed());
    }
    Ok(())
}

/// Consolidated bare-uploads router (POST create + PUT content).
/// Never merge per-Holding copies (identical paths panic in Axum).
pub fn uploads_router(
    targets: Vec<(Target, Arc<dyn UploadsBackend>)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, backend) in targets {
        if target.host.is_empty()
            || !contract::valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
        {
            return Err(configuration_invalid());
        }
        if configured
            .insert(
                (target.host.clone(), target.holding_slug.clone()),
                (target, backend),
            )
            .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(contract::CREATE_PATH, routing::post(create_bare_upload))
        .route(contract::CONTENT_PATH, routing::put(upload_content))
        .with_state(Arc::new(UploadsState {
            targets: configured,
        })))
}

async fn create_bare_upload(
    State(state): State<Arc<UploadsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let (target, backend) = resolve_target(&state, &headers, &slug)?;
        reject_query(&request)?;
        check_origin(target, &headers)?;
        json_content_type(&headers)?;
        let bytes = to_bytes(request.into_body(), COMMAND_BODY_LIMIT)
            .await
            .map_err(|_| validation_failed())?;
        let body: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| validation_failed())?;
        let input = contract::parse_bare_upload(&body)?;
        backend
            .create_bare(&target.host, &target.holding_slug, &headers, input)
            .await
    }
    .await;
    match result {
        Ok((status, body)) => reply(status, body),
        Err(error) => error_response(error),
    }
}

async fn upload_content(
    State(state): State<Arc<UploadsState>>,
    Path((slug, upload_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let (target, backend) = resolve_target(&state, &headers, &slug)?;
        reject_query(&request)?;
        check_origin(target, &headers)?;
        if !contract::valid_upload_id(&upload_id) {
            return Err(contract::upload_not_found());
        }
        let content_type = unique_header(&headers, header::CONTENT_TYPE)?.map(str::to_owned);
        let content_length = unique_header(&headers, header::CONTENT_LENGTH)?.map(str::to_owned);
        // The retained bound is the reservation's declared bytes; the
        // router enforces only the outer 10 MiB transport bound and the
        // executor preflight enforces the exact declared match.
        let bytes = to_bytes(request.into_body(), CONTENT_BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid(
                    "UPLOAD_SIZE",
                    "Content-Length must exactly match the bounded file reservation.",
                )
            })?;
        backend
            .complete_upload(
                &target.host,
                &target.holding_slug,
                &headers,
                CompleteUpload {
                    upload_id,
                    content_type,
                    content_length,
                    bytes: bytes.to_vec(),
                },
            )
            .await
    }
    .await;
    match result {
        Ok((status, body)) => reply(status, body),
        Err(error) => upload_error_response(error),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct FakeBackend {
        create: Result<(u16, serde_json::Value), BusinessError>,
        complete: Result<(u16, serde_json::Value), BusinessError>,
        calls: Arc<Mutex<u32>>,
    }

    impl UploadsBackend for FakeBackend {
        fn create_bare<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
            _input: contract::BareUploadInput,
        ) -> UploadsFuture<'a, (u16, serde_json::Value)> {
            *self.calls.lock().unwrap() += 1;
            let result = self.create.clone();
            Box::pin(async move { result })
        }

        fn complete_upload<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
            _call: CompleteUpload,
        ) -> UploadsFuture<'a, (u16, serde_json::Value)> {
            *self.calls.lock().unwrap() += 1;
            let result = self.complete.clone();
            Box::pin(async move { result })
        }
    }

    fn target() -> Target {
        Target {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
        }
    }

    fn err(code: &'static str, kind: FailureKind) -> BusinessError {
        BusinessError::new(kind, code, "boom")
    }

    async fn serve(backend: Arc<dyn UploadsBackend>) -> std::net::SocketAddr {
        let router = uploads_router(vec![(target(), backend)]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn send(addr: std::net::SocketAddr, raw: String) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn post_raw(body: &str, extra_headers: &str) -> String {
        let extra = extra_headers.trim_end_matches("\r\n");
        let extra_line = if extra.is_empty() {
            String::new()
        } else {
            format!("{extra}\r\n")
        };
        format!(
            "POST /api/v1/holdings/acme/uploads HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n{}",
            body.len(),
            extra_line,
            body
        )
    }

    const VALID_BODY: &str = r#"{"ownerType":"expense_claim","ownerId":"expense-1","purpose":"receipt","filename":"receipt.pdf","mediaType":"application/pdf","bytes":42}"#;

    #[tokio::test]
    async fn post_dispatches_201_and_gates_transport() {
        let calls = Arc::new(Mutex::new(0));
        let backend = Arc::new(FakeBackend {
            create: Ok((201, serde_json::json!({"data":{"id":"intent-1"}}))),
            complete: Ok((202, serde_json::json!({"data":{}}))),
            calls: calls.clone(),
        });
        let addr = serve(backend).await;
        let ok = send(
            addr,
            post_raw(VALID_BODY, "Origin: https://acme.jesadakorn.com\r\n"),
        )
        .await;
        assert!(ok.contains(" 201 "), "{ok}");
        assert!(ok.contains("cache-control: private, no-store"), "{ok}");
        assert!(ok.contains("\"id\":\"intent-1\""), "{ok}");
        assert_eq!(*calls.lock().unwrap(), 1);

        let bad_origin = send(
            addr,
            post_raw(VALID_BODY, "Origin: https://evil.example.test\r\n"),
        )
        .await;
        assert!(bad_origin.contains(" 403 "), "{bad_origin}");
        assert!(bad_origin.contains("ORIGIN_FORBIDDEN"), "{bad_origin}");

        let bad_body = send(addr, post_raw(r#"{"ownerType":"project"}"#, "")).await;
        assert!(bad_body.contains(" 422 "), "{bad_body}");
        assert!(bad_body.contains("VALIDATION_FAILED"), "{bad_body}");

        let wrong_host = send(
            addr,
            post_raw(VALID_BODY, "").replace("acme.jesadakorn.com", "northstar.jesadakorn.com"),
        )
        .await;
        assert!(wrong_host.contains(" 404 "), "{wrong_host}");
        assert_eq!(*calls.lock().unwrap(), 1);
    }

    fn put_raw(upload_id: &str, body: &[u8]) -> String {
        format!(
            "PUT /api/v1/holdings/acme/uploads/{upload_id}/content HTTP/1.1\r\nHost: acme.jesadakorn.com\r\nContent-Type: application/pdf\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            String::from_utf8_lossy(body)
        )
    }

    #[tokio::test]
    async fn put_dispatches_statuses_and_error_map() {
        let backend = Arc::new(FakeBackend {
            create: Ok((201, serde_json::json!({"data":{}}))),
            complete: Ok((202, serde_json::json!({"data":{"state":"scan_pending"}}))),
            calls: Arc::new(Mutex::new(0)),
        });
        let addr = serve(backend).await;
        let ok = send(addr, put_raw("intent-1", b"pdf-bytes")).await;
        assert!(ok.contains(" 202 "), "{ok}");
        assert!(ok.contains("scan_pending"), "{ok}");

        let locked = Arc::new(FakeBackend {
            create: Ok((201, serde_json::json!({"data":{}}))),
            complete: Err(err("ATTACHMENT_NOT_AVAILABLE", FailureKind::Conflict)),
            calls: Arc::new(Mutex::new(0)),
        });
        let addr = serve(locked).await;
        let refused = send(addr, put_raw("intent-1", b"pdf-bytes")).await;
        assert!(refused.contains(" 423 "), "{refused}");
        assert!(refused.contains("ATTACHMENT_NOT_AVAILABLE"), "{refused}");

        let full = Arc::new(FakeBackend {
            create: Ok((201, serde_json::json!({"data":{}}))),
            complete: Err(err("UPLOAD_STORAGE_FULL", FailureKind::Unavailable)),
            calls: Arc::new(Mutex::new(0)),
        });
        let addr = serve(full).await;
        let refused = send(addr, put_raw("intent-1", b"pdf-bytes")).await;
        assert!(refused.contains(" 507 "), "{refused}");
        assert!(refused.contains("UPLOAD_STORAGE_FULL"), "{refused}");

        let bound = Arc::new(FakeBackend {
            create: Ok((201, serde_json::json!({"data":{}}))),
            complete: Ok((201, serde_json::json!({"data":{"bound":true}}))),
            calls: Arc::new(Mutex::new(0)),
        });
        let addr = serve(bound).await;
        let ok = send(addr, put_raw("intent-1", b"pdf-bytes")).await;
        assert!(ok.contains(" 201 "), "{ok}");
    }

    #[test]
    fn contract_enums_match_application_schema() {
        assert_eq!(
            contract::OWNER_TYPES,
            crate::application::attachment_bare_upload::BARE_UPLOAD_OWNER_TYPES
        );
        assert_eq!(
            contract::MEDIA_TYPES,
            crate::application::attachment_bare_upload::BARE_UPLOAD_MEDIA_TYPES
        );
    }

    struct StubTaskAuthorization;

    impl UploadsTaskAuthorization for StubTaskAuthorization {
        fn authorized_task_state<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            context: &'a UploadsContext,
            scope: &'a AttachmentTargetScope,
            owner_id: &'a str,
        ) -> UploadsFuture<'a, Option<String>> {
            Box::pin(async move {
                assert_eq!(context.user_id, "user-1");
                assert_eq!(scope.company_id.as_str(), "company-1");
                assert_eq!(owner_id, "task-1");
                Ok(Some("open".into()))
            })
        }
    }

    #[tokio::test]
    async fn task_authorization_unbound_fails_closed_and_bound_returns_state() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let context = UploadsContext {
                user_id: "user-1".into(),
                company_id: "company-1".into(),
                branch_id: None,
                department_id: None,
                holding_id: "holding-1".into(),
                expires_at: 1,
                sealed: None,
            };
            let scope =
                AttachmentTargetScope::new(CompanyId::new("company-1").unwrap(), None, None, 3)
                    .unwrap();
            let error = UnboundTaskAuthorization
                .authorized_task_state(&mut *connection, &context, &scope, "task-1")
                .await
                .unwrap_err();
            assert_eq!(error.code, "ATTACHMENT_TASK_STATE_UNAVAILABLE");
            let state = StubTaskAuthorization
                .authorized_task_state(&mut *connection, &context, &scope, "task-1")
                .await
                .unwrap();
            assert_eq!(state.as_deref(), Some("open"));
        })
        .await;
    }

    #[tokio::test]
    async fn resolve_task_state_without_authorization_fails_closed_without_sql_fallback() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let context = UploadsContext {
                user_id: "user-1".into(),
                company_id: "company-1".into(),
                branch_id: None,
                department_id: None,
                holding_id: "holding-1".into(),
                expires_at: 1,
                sealed: None,
            };
            let scope =
                AttachmentTargetScope::new(CompanyId::new("company-1").unwrap(), None, None, 3)
                    .unwrap();
            let error = resolve_task_state(&mut *connection, None, true, &context, &scope, "task-1")
                .await
                .unwrap_err();
            assert_eq!(error.code, "ATTACHMENT_TASK_STATE_UNAVAILABLE");
            let stub: Arc<dyn UploadsTaskAuthorization> = Arc::new(StubTaskAuthorization);
            let state = resolve_task_state(
                &mut *connection,
                Some(stub.as_ref()),
                true,
                &context,
                &scope,
                "task-1",
            )
            .await
            .unwrap();
            assert_eq!(state.as_deref(), Some("open"));
        })
        .await;
    }

    fn forged_context() -> UploadsContext {
        UploadsContext {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            holding_id: "holding-1".into(),
            expires_at: 99,
            sealed: None,
        }
    }

    #[test]
    fn sealed_facts_match_rejects_forged_actor_context_mismatch() {
        let context = forged_context();
        assert!(sealed_facts_match(
            &context,
            "user-1",
            "holding-1",
            99,
            "company-1",
            Some("branch-1"),
            None,
        ));
        assert!(!sealed_facts_match(
            &context,
            "user-2",
            "holding-1",
            99,
            "company-1",
            Some("branch-1"),
            None,
        ));
        assert!(!sealed_facts_match(
            &context,
            "user-1",
            "holding-2",
            99,
            "company-1",
            Some("branch-1"),
            None,
        ));
        assert!(!sealed_facts_match(
            &context,
            "user-1",
            "holding-1",
            100,
            "company-1",
            Some("branch-1"),
            None,
        ));
        assert!(!sealed_facts_match(
            &context,
            "user-1",
            "holding-1",
            99,
            "company-2",
            Some("branch-1"),
            None,
        ));
        assert!(!sealed_facts_match(
            &context,
            "user-1",
            "holding-1",
            99,
            "company-1",
            None,
            None,
        ));
        assert!(!sealed_facts_match(
            &context,
            "user-1",
            "holding-1",
            99,
            "company-1",
            Some("branch-1"),
            Some("department-1"),
        ));
    }

    #[test]
    fn sealed_gate_passes_flat_only_and_mismatch_error_is_stable() {
        assert!(require_sealed_context_match(&forged_context()).is_ok());
        let error = work_context_changed();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn migration_task_state_sql_is_the_registered_statement() {
        assert_eq!(
            TASK_STATE_SQL,
            "SELECT state FROM staff_tasks WHERE id=$1 AND company_id=$2"
        );
    }

    #[tokio::test]
    async fn resolve_task_state_migration_reads_staff_tasks_only_when_not_independent() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            sqlx::query(
                "CREATE TABLE staff_tasks (id text PRIMARY KEY, company_id text NOT NULL, state text)",
            )
            .execute(&mut *connection)
            .await
            .unwrap();
            sqlx::query("INSERT INTO staff_tasks (id, company_id, state) VALUES ($1, $2, $3)")
                .bind("task-1")
                .bind("company-1")
                .bind("open")
                .execute(&mut *connection)
                .await
                .unwrap();
            let context = UploadsContext {
                user_id: "user-1".into(),
                company_id: "company-1".into(),
                branch_id: None,
                department_id: None,
                holding_id: "holding-1".into(),
                expires_at: 1,
                sealed: None,
            };
            let scope =
                AttachmentTargetScope::new(CompanyId::new("company-1").unwrap(), None, None, 3)
                    .unwrap();
            let state =
                resolve_task_state(&mut *connection, None, false, &context, &scope, "task-1")
                    .await
                    .unwrap();
            assert_eq!(state.as_deref(), Some("open"));
            let missing =
                resolve_task_state(&mut *connection, None, false, &context, &scope, "task-x")
                    .await
                    .unwrap();
            assert_eq!(missing, None);
            let error =
                resolve_task_state(&mut *connection, None, true, &context, &scope, "task-1")
                    .await
                    .unwrap_err();
            assert_eq!(error.code, "ATTACHMENT_TASK_STATE_UNAVAILABLE");
        })
        .await;
    }

    #[test]
    fn independent_storage_missing_snapshot_defers_to_reserve_port() {
        let _ = storage_reserve_ports::<()>((), true, None);
        let empty = StoragePolicySnapshot::new(vec![]).unwrap();
        let _ = storage_reserve_ports::<()>((), true, Some(empty));
    }

    #[test]
    fn independent_storage_unrelated_snapshot_defers_to_reserve_port() {
        let unrelated =
            StoragePolicySnapshot::new(vec![("other-co".to_owned(), Some(42))]).unwrap();
        let _ = storage_reserve_ports::<()>((), true, Some(unrelated));
        let unrelated_unlimited =
            StoragePolicySnapshot::new(vec![("other-co".to_owned(), None)]).unwrap();
        let _ = storage_reserve_ports::<()>((), true, Some(unrelated_unlimited));
    }

    #[test]
    fn independent_storage_with_snapshot_builds_reserve_adapter() {
        let zero = StoragePolicySnapshot::new(vec![("co-1".to_owned(), Some(0))]).unwrap();
        let _ = storage_reserve_ports::<()>((), true, Some(zero));
        let unlimited = StoragePolicySnapshot::new(vec![("co-1".to_owned(), None)]).unwrap();
        let _ = storage_reserve_ports::<()>((), true, Some(unlimited));
        let _ = storage_reserve_ports::<()>((), false, None);
    }

    #[test]
    fn router_rejects_invalid_or_duplicate_targets() {
        let backend: Arc<dyn UploadsBackend> = Arc::new(FakeBackend {
            create: Ok((201, serde_json::json!({"data":{}}))),
            complete: Ok((202, serde_json::json!({"data":{}}))),
            calls: Arc::new(Mutex::new(0)),
        });
        assert!(uploads_router(vec![]).is_err());
        let bad_slug = Target {
            holding_slug: "Acme".into(),
            ..target()
        };
        assert!(uploads_router(vec![(bad_slug, backend.clone())]).is_err());
        let bad_origin = Target {
            origin: "http://acme.jesadakorn.com".into(),
            ..target()
        };
        assert!(uploads_router(vec![(bad_origin, backend.clone())]).is_err());
        assert!(uploads_router(vec![(target(), backend.clone()), (target(), backend)]).is_err());
    }
}

impl UploadsPeelDispatch for UnboundPeelDispatch {
    fn peeled<'a>(
        &'a self,
        _context: &'a UploadsContext,
        leg: PeelLeg,
        _upload_id: &'a str,
        _content_type: Option<&'a str>,
        _bytes: &'a [u8],
    ) -> UploadsFuture<'a, (u16, serde_json::Value)> {
        Box::pin(async move {
            Err(match leg {
                PeelLeg::FieldWriter => {
                    crate::adapters::upload_peel_off::field_files_native_required()
                }
                PeelLeg::FinanceJournal | PeelLeg::FinancePayment => BusinessError::new(
                    FailureKind::Unavailable,
                    "FINANCE_UPLOADS_NATIVE_REQUIRED",
                    "Finance uploads are served by the native finance upload service.",
                ),
            })
        })
    }
}
