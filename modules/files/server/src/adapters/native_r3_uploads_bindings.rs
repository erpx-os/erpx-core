//! Owner-side bindings for the bare-uploads ports
//! ([`super::native_r3_uploads`]): the session/context authority, the
//! dispatcher-backed create-set and generic-upload authorities, the
//! local quarantine writer, the scan-now drain, the compatibility-bind
//! wrapper, the delegating peel dispatch and the upload-URL prefix
//! derivation (r15w20 report §f items 1-7).
//!
//! Everything here is Files-owned machinery. Facts only composition
//! owns — the verified session/work-context resolution behind a
//! [`DeviceProof`], the per-family dispatcher fact ports, the Leave
//! row lock, scanner/preview readiness probes, the Workflow command
//! authority and the peeled native leg services — enter through the
//! small resolver/port traits below, supplied by the lead at mount
//! time. Nothing here mints session, actor, scope, version or storage
//! authority beyond those supplied facts, and an unbound leg or lock
//! fails closed exactly like the retained routes.
use super::native_r3_uploads::{
    PeelLeg, UnboundPeelDispatch, UploadsAuthority, UploadsCompatBind, UploadsContext,
    UploadsFuture, UploadsPeelDispatch, system_now_millis,
};
use crate::adapters::attachment_create_set_postgres::AttachmentCreateSetAuthority;
use crate::adapters::attachment_create_set_use_cases::AttachmentIntakeReadiness;
use crate::adapters::field_visit_bind::read_generic_bind_set;
use crate::adapters::generic_attachment_bind::bind_generic_record_in_unit;
use crate::adapters::local_field_quarantine_writer::{
    FieldQuarantinePublication, LocalFieldQuarantineWriter,
};
use crate::adapters::postgres_attachment_scan::{
    claim_attachment_scan, prepare_current_attachment_scan,
};
use crate::adapters::postgres_attachment_scan_settlement::{
    fail_current_attachment_scan, retain_current_attachment_scan,
};
use crate::application::attachment_dispatcher::{
    AttachmentDispatchActor, DispatchedAttachmentScope,
};
use crate::public::attachment_dispatcher::{
    AttachmentDispatcherPorts, authorize_attachment_target,
};
use crate::application::attachment_scan::{
    AttachmentSanitizationProvider, AttachmentScanComputeError, AttachmentScanSettlement,
};
use crate::application::attachment_upload::{
    GenericUploadActor, GenericUploadAuthority, GenericUploadPutOutcome,
    GenericUploadQuarantineWriter, GenericUploadReservation, GenericUploadScanner,
    GenericUploadTarget,
};
use crate::application::finance_attachment_command::FinanceAttachmentVersionPort;
use crate::adapters::generic_attachment_bind::{
    GenericBindAuthorizePort, GenericBindVersionPort,
};
use crate::domain::attachment_read::{AttachmentReader, AttachmentTarget, AttachmentTargetScope};
use crate::domain::attachment_scan::AttachmentScanScope;
use crate::domain::native_r3_uploads as contract;
use crate::domain::quality_hold_policy::Operation;
use erpx_identity_access_server::public::account_inbound_http::{
    CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_identity_access_server::public::{AccountPolicy, DeviceProof, RequestAudience};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, IdentifierSource, RecordId,
};
use erpx_workflow_server::public::commands::PgCommandAuthority;
use sqlx::PgConnection;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_UPLOADS_UNAVAILABLE",
        "File uploads are temporarily unavailable.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Map a dispatcher/unit transaction error onto the business surface,
/// mirroring the retained transport collapse of persistence failures.
fn tx_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn scope_of(scope: DispatchedAttachmentScope) -> Result<AttachmentTargetScope, BusinessError> {
    let company = CompanyId::new(scope.company_id.as_str()).map_err(|_| {
        BusinessError::invalid(
            "ATTACHMENT_READ_INVALID",
            "Use a current selected Company reader.",
        )
    })?;
    AttachmentTargetScope::new(company, scope.branch_id, scope.department_id, scope.version)
}

// ---------------------------------------------------------------------------
// §f.7 Upload URL prefix derivation (workspaceBase mirror)
// ---------------------------------------------------------------------------

/// The workspace-scoped uploads base the reserve use case appends
/// `/{token}/content` to: `/api/v1/holdings/{slug}` plus the branch /
/// department segments when the selected work scope carries slugs
/// (retained TS `workspaceBase(publicScope(actor))`). Slugs must use
/// the retained Holding slug grammar, which percent-encoding leaves
/// unchanged. Composition supplies slugs, never ids.
pub fn derive_upload_url_prefix(
    holding_slug: &str,
    branch_slug: Option<&str>,
    department_slug: Option<&str>,
) -> Result<String, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "ATTACHMENT_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        )
    };
    if !contract::valid_slug(holding_slug)
        || branch_slug.is_some_and(|slug| !contract::valid_slug(slug))
        || department_slug.is_some_and(|slug| !contract::valid_slug(slug))
    {
        return Err(invalid());
    }
    let mut prefix = format!("/api/v1/holdings/{holding_slug}");
    if let Some(branch) = branch_slug {
        prefix.push_str(&format!("/branches/{branch}"));
    }
    if let Some(department) = department_slug {
        prefix.push_str(&format!("/departments/{department}"));
    }
    Ok(prefix)
}

// ---------------------------------------------------------------------------
// §f.2 Session/context authority: header capture + composition resolver
// ---------------------------------------------------------------------------

/// Composition-owned session resolution behind a verified
/// [`DeviceProof`] (the retained `FilesService` current-actor step):
/// resolves the proof and the captured selection to the exact
/// [`UploadsContext`] facts. Files never resolves a session itself.
/// A resolver that holds the sealed `AuthorizedWorkContext` for
/// this unit may retain it in [`UploadsContext::sealed`]
/// (r16w61 §1.6 seam) for the sealed-context bind actor and the
/// compat factory; a resolver without one leaves it `None` and
/// composition decides from the flat facts (see the lane report).
pub trait UploadsSessionResolver: Send + Sync {
    fn resolve<'a>(
        &'a self,
        proof: DeviceProof,
        selection: &'a HoldingWorkspaceRequest,
        host: &'a str,
        holding_slug: &'a str,
        now: i64,
    ) -> UploadsFuture<'a, UploadsContext>;
}

/// [`UploadsAuthority`] over the retained inbound-account headers:
/// parses the Holding audience proof, captures the complete minted
/// selection (`x-erpx-context-*` + workspace branch/department slugs)
/// exactly as `FilesBackend::mutation_context` does, then delegates
/// session resolution to the composition resolver. A non-Holding
/// audience or host mismatch is the retained generic 404.
pub struct HeaderUploadsAuthority<R> {
    policy: Arc<AccountPolicy>,
    resolver: R,
    now: fn() -> i64,
}

impl<R: UploadsSessionResolver> HeaderUploadsAuthority<R> {
    pub fn new(policy: Arc<AccountPolicy>, resolver: R) -> Self {
        Self {
            policy,
            resolver,
            now: system_now_millis,
        }
    }

    pub fn with_now(policy: Arc<AccountPolicy>, resolver: R, now: fn() -> i64) -> Self {
        Self {
            policy,
            resolver,
            now,
        }
    }
}

fn workspace_slug<'a>(
    headers: &'a HeaderMap,
    name: &'static str,
) -> Result<Option<&'a str>, BusinessError> {
    let slug = unique_request_header(headers, name)?;
    match slug {
        Some(value) if !contract::valid_slug(value) => Err(not_found()),
        other => Ok(other),
    }
}

impl<R: UploadsSessionResolver> UploadsAuthority for HeaderUploadsAuthority<R> {
    fn context<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> UploadsFuture<'a, UploadsContext> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. })
                || inbound.host() != host
            {
                return Err(not_found());
            }
            let branch_slug =
                workspace_slug(headers, "x-erpx-workspace-branch")?.map(str::to_owned);
            let department_slug =
                workspace_slug(headers, "x-erpx-workspace-department")?.map(str::to_owned);
            let selection = CapturedHoldingMutation::capture(headers, branch_slug, department_slug)
                .resolve()?;
            self.resolver
                .resolve(
                    inbound.into_proof(),
                    &selection,
                    host,
                    holding_slug,
                    (self.now)(),
                )
                .await
        })
    }
}

// ---------------------------------------------------------------------------
// §f.1/§f.3 Dispatcher actor resolution (composition-supplied)
// ---------------------------------------------------------------------------

/// A resolved dispatcher actor plus its identity-catalogue inputs.
#[derive(Clone, Debug)]
pub struct UploadsDispatchActor {
    pub actor: AttachmentDispatchActor,
    pub catalogue: Vec<String>,
    pub role_modules: Vec<String>,
}

/// Composition-owned actor assembly: builds the full
/// [`AttachmentDispatchActor`] (assignment, role, permissions,
/// modules, scope kind, person aliases) and catalogue inputs from
/// the verified session/work context. The reader/context facts
/// Files carries are not enough to dispatch on their own.
#[allow(clippy::too_many_arguments)]
pub trait UploadsActorResolver: Send + Sync {
    fn dispatch_actor<'a>(
        &'a self,
        user_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        target_type: &'a str,
        purpose_key: &'a str,
        target_id: &'a str,
        operation: Operation,
        now: i64,
    ) -> UploadsFuture<'a, UploadsDispatchActor>;

    /// Resolve from a bare-uploads context (generic-upload leg).
    #[allow(clippy::too_many_arguments)]
    fn context_actor<'a>(
        &'a self,
        context: &'a UploadsContext,
        target_type: &'a str,
        purpose_key: &'a str,
        target_id: &'a str,
        operation: Operation,
        now: i64,
    ) -> UploadsFuture<'a, UploadsDispatchActor> {
        self.dispatch_actor(
            &context.user_id,
            &context.company_id,
            context.branch_id.as_deref(),
            context.department_id.as_deref(),
            target_type,
            purpose_key,
            target_id,
            operation,
            now,
        )
    }

    /// Resolve the bind actor from a bare-uploads context. The
    /// retained composition precedent builds this actor from the
    /// selected work context alone; when the session resolver
    /// retained it ([`UploadsContext::sealed`]) resolvers may build
    /// from the sealed context instead of flat facts.
    fn bind_actor<'a>(
        &'a self,
        context: &'a UploadsContext,
        now: i64,
    ) -> UploadsFuture<'a, UploadsDispatchActor> {
        self.context_actor(context, "", "", "", Operation::Bind, now)
    }
}

struct AuthorizeCall<'a> {
    target_type: &'a str,
    purpose_key: &'a str,
    target_id: &'a str,
    operation: Operation,
    now: i64,
}

async fn authorize_via_dispatcher<P: AttachmentDispatcherPorts>(
    connection: &mut PgConnection,
    ports: &P,
    resolved: &UploadsDispatchActor,
    call: AuthorizeCall<'_>,
) -> Result<AttachmentTargetScope, BusinessError> {
    let AuthorizeCall {
        target_type,
        purpose_key,
        target_id,
        operation,
        now,
    } = call;
    let catalogue: Vec<&str> = resolved.catalogue.iter().map(String::as_str).collect();
    let scope = authorize_attachment_target(
        connection,
        ports,
        &resolved.actor,
        target_type,
        purpose_key,
        target_id,
        operation,
        now,
        &catalogue,
        &resolved.role_modules,
    )
    .await
    .map_err(tx_business)?;
    scope_of(scope)
}

// ---------------------------------------------------------------------------
// §f.1 Create-set authority over the composition dispatcher
// ---------------------------------------------------------------------------

/// Composition-owned Leave mutation lock (people-payroll row lock
/// under the assignment lock). Consulted only for `leave_request`
/// targets, exactly as the create/reserve use cases call it.
pub trait UploadsLeaveLock: Send + Sync {
    fn lock_leave_mutation<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
        expected_target_version: i64,
    ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError>;
}

/// Fail-closed Leave lock until composition binds the row-lock port.
pub struct UnboundUploadsLeaveLock;

impl UploadsLeaveLock for UnboundUploadsLeaveLock {
    fn lock_leave_mutation<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _reader: &'a AttachmentReader,
        _target: &'a AttachmentTarget<'a>,
        _expected_target_version: i64,
    ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError> {
        Box::pin(async move {
            Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::Unavailable,
                "LEAVE_ATTACHMENT_ADAPTER_UNAVAILABLE",
                "Leave evidence access is not ready.",
            )))
        })
    }
}

/// Composition-owned intake readiness probe (ClamAV ping/signature
/// age, preview tools) behind the sanitizer provider.
pub trait UploadsReadinessProbe: Send + Sync {
    fn readiness<'a>(
        &'a self,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError>;
}

/// Fixed-verdict readiness probe for composition wiring that already
/// evaluated the providers elsewhere; supplied values are returned
/// verbatim, so an unready triple still fail-closes intake.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StaticUploadsReadinessProbe {
    pub enabled: bool,
    pub ready: bool,
    pub preview_ready: bool,
}

impl StaticUploadsReadinessProbe {
    pub fn new(enabled: bool, ready: bool, preview_ready: bool) -> Self {
        Self {
            enabled,
            ready,
            preview_ready,
        }
    }
}

impl UploadsReadinessProbe for StaticUploadsReadinessProbe {
    fn readiness<'a>(
        &'a self,
        _v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
        let readiness = AttachmentIntakeReadiness {
            enabled: self.enabled,
            ready: self.ready,
            preview_ready: self.preview_ready,
        };
        Box::pin(async move { Ok(readiness) })
    }
}

/// [`AttachmentCreateSetAuthority`] over the composition dispatcher:
/// read/write authorization returns the owning record's **current**
/// version from the dispatched scope; the Leave lock and readiness
/// probes delegate to their composition ports.
pub struct DispatcherCreateSetAuthority<P, A, L, R> {
    ports: Arc<P>,
    resolver: Arc<A>,
    leave: Arc<L>,
    readiness: Arc<R>,
    now: fn() -> i64,
}

impl<P, A, L, R> Clone for DispatcherCreateSetAuthority<P, A, L, R> {
    fn clone(&self) -> Self {
        Self {
            ports: self.ports.clone(),
            resolver: self.resolver.clone(),
            leave: self.leave.clone(),
            readiness: self.readiness.clone(),
            now: self.now,
        }
    }
}

impl<P, A, L, R> DispatcherCreateSetAuthority<P, A, L, R> {
    pub fn new(ports: Arc<P>, resolver: Arc<A>, leave: Arc<L>, readiness: Arc<R>) -> Self {
        Self {
            ports,
            resolver,
            leave,
            readiness,
            now: system_now_millis,
        }
    }

    pub fn with_now(
        ports: Arc<P>,
        resolver: Arc<A>,
        leave: Arc<L>,
        readiness: Arc<R>,
        now: fn() -> i64,
    ) -> Self {
        Self {
            ports,
            resolver,
            leave,
            readiness,
            now,
        }
    }
}

impl<P, A, L, R> AttachmentCreateSetAuthority for DispatcherCreateSetAuthority<P, A, L, R>
where
    P: AttachmentDispatcherPorts,
    A: UploadsActorResolver,
    L: UploadsLeaveLock,
    R: UploadsReadinessProbe,
{
    fn authorize_read<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        Box::pin(async move {
            let resolved = self
                .resolver
                .dispatch_actor(
                    reader.user_id(),
                    reader.company_id().as_str(),
                    reader.branch_id(),
                    reader.department_id(),
                    target.target_type,
                    target.purpose_key,
                    target.target_id,
                    Operation::Read,
                    (self.now)(),
                )
                .await?;
            authorize_via_dispatcher(
                c,
                self.ports.as_ref(),
                &resolved,
                AuthorizeCall {
                    target_type: target.target_type,
                    purpose_key: target.purpose_key,
                    target_id: target.target_id,
                    operation: Operation::Read,
                    now: (self.now)(),
                },
            )
            .await
            .map_err(PgTransactionError::Business)
        })
    }

    fn authorize_write<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        Box::pin(async move {
            let resolved = self
                .resolver
                .dispatch_actor(
                    reader.user_id(),
                    reader.company_id().as_str(),
                    reader.branch_id(),
                    reader.department_id(),
                    target.target_type,
                    target.purpose_key,
                    target.target_id,
                    Operation::Write,
                    (self.now)(),
                )
                .await?;
            authorize_via_dispatcher(
                c,
                self.ports.as_ref(),
                &resolved,
                AuthorizeCall {
                    target_type: target.target_type,
                    purpose_key: target.purpose_key,
                    target_id: target.target_id,
                    operation: Operation::Write,
                    now: (self.now)(),
                },
            )
            .await
            .map_err(PgTransactionError::Business)
        })
    }

    fn lock_leave_mutation<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
        expected_target_version: i64,
    ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError> {
        self.leave
            .lock_leave_mutation(c, reader, target, expected_target_version)
    }

    fn intake_readiness<'a>(
        &'a self,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
        self.readiness.readiness(v2_enabled_effective)
    }
}

// ---------------------------------------------------------------------------
// §f.3 Generic-upload authority over the composition dispatcher
// ---------------------------------------------------------------------------

/// [`GenericUploadAuthority`] over the composition dispatcher, on the
/// caller's serializable unit: write for a pending intent, read for a
/// replay, returning the owning record's current version. The generic
/// executor rechecks company and both versions against the
/// reservation (409 `ATTACHMENT_TARGET_CHANGED` on drift).
pub struct DispatcherGenericUploadAuthority<P, A> {
    ports: Arc<P>,
    resolver: Arc<A>,
    now: fn() -> i64,
}

impl<P, A> Clone for DispatcherGenericUploadAuthority<P, A> {
    fn clone(&self) -> Self {
        Self {
            ports: self.ports.clone(),
            resolver: self.resolver.clone(),
            now: self.now,
        }
    }
}

impl<P, A> DispatcherGenericUploadAuthority<P, A> {
    pub fn new(ports: Arc<P>, resolver: Arc<A>) -> Self {
        Self {
            ports,
            resolver,
            now: system_now_millis,
        }
    }

    pub fn with_now(ports: Arc<P>, resolver: Arc<A>, now: fn() -> i64) -> Self {
        Self {
            ports,
            resolver,
            now,
        }
    }
}

impl<P, A> GenericUploadAuthority for DispatcherGenericUploadAuthority<P, A>
where
    P: AttachmentDispatcherPorts,
    A: UploadsActorResolver,
{
    fn authorize_write<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a GenericUploadActor,
        reservation: &'a GenericUploadReservation<'a>,
        target: &'a GenericUploadTarget<'a>,
    ) -> crate::application::attachment_upload::GenericUploadFuture<'a, AttachmentTargetScope> {
        Box::pin(async move {
            let resolved = self
                .resolver
                .dispatch_actor(
                    &actor.user_id,
                    &actor.company_id,
                    actor.branch_id.as_deref(),
                    actor.department_id.as_deref(),
                    target.target_type,
                    reservation.purpose_key,
                    target.target_id,
                    Operation::Write,
                    (self.now)(),
                )
                .await?;
            authorize_via_dispatcher(
                connection,
                self.ports.as_ref(),
                &resolved,
                AuthorizeCall {
                    target_type: target.target_type,
                    purpose_key: reservation.purpose_key,
                    target_id: target.target_id,
                    operation: Operation::Write,
                    now: (self.now)(),
                },
            )
            .await
        })
    }

    fn authorize_read<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a GenericUploadActor,
        reservation: &'a GenericUploadReservation<'a>,
        target: &'a GenericUploadTarget<'a>,
    ) -> crate::application::attachment_upload::GenericUploadFuture<'a, AttachmentTargetScope> {
        Box::pin(async move {
            let resolved = self
                .resolver
                .dispatch_actor(
                    &actor.user_id,
                    &actor.company_id,
                    actor.branch_id.as_deref(),
                    actor.department_id.as_deref(),
                    target.target_type,
                    reservation.purpose_key,
                    target.target_id,
                    Operation::Read,
                    (self.now)(),
                )
                .await?;
            authorize_via_dispatcher(
                connection,
                self.ports.as_ref(),
                &resolved,
                AuthorizeCall {
                    target_type: target.target_type,
                    purpose_key: reservation.purpose_key,
                    target_id: target.target_id,
                    operation: Operation::Read,
                    now: (self.now)(),
                },
            )
            .await
        })
    }
}

// ---------------------------------------------------------------------------
// §f.4a Local quarantine writer over LocalFieldQuarantineWriter
// ---------------------------------------------------------------------------

/// Local-disk [`GenericUploadQuarantineWriter`] over the landed
/// [`LocalFieldQuarantineWriter`] (portal precedent): an exclusive
/// locked put that succeeds as already-stored only when the
/// identical bytes are present. Different bytes under the same key
/// fail closed in the store's current-object verification.
pub struct LocalGenericUploadQuarantineWriter {
    inner: LocalFieldQuarantineWriter,
}

impl LocalGenericUploadQuarantineWriter {
    pub fn new(inner: LocalFieldQuarantineWriter) -> Self {
        Self { inner }
    }

    pub fn inner(&self) -> &LocalFieldQuarantineWriter {
        &self.inner
    }
}

impl GenericUploadQuarantineWriter for LocalGenericUploadQuarantineWriter {
    fn put_once<'a>(
        &'a self,
        key: &'a str,
        bytes: &'a [u8],
        media_type: &'a str,
        checksum_sha256: &'a str,
    ) -> crate::application::attachment_upload::GenericUploadFuture<'a, GenericUploadPutOutcome>
    {
        Box::pin(async move {
            let publication = FieldQuarantinePublication {
                key: key.to_owned(),
                bytes: bytes.to_vec(),
                media_type: media_type.to_owned(),
                checksum_sha256: checksum_sha256.to_owned(),
                uploaded_at: system_now_millis(),
            };
            let lock = self.inner.lock_object(key).await?;
            let receipt = self.inner.publish_locked(publication, lock).await?;
            Ok(if receipt.created() {
                GenericUploadPutOutcome::Stored
            } else {
                GenericUploadPutOutcome::AlreadyStored
            })
        })
    }
}

// ---------------------------------------------------------------------------
// §f.4b Scan-now drain on the caller's unit
// ---------------------------------------------------------------------------

fn source_required() -> BusinessError {
    BusinessError::invalid(
        "ATTACHMENT_SOURCE_REQUIRED",
        "Choose a quarantined file source.",
    )
}

fn source_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_SOURCE_NOT_FOUND",
        "File source not found.",
    )
}

fn settled_state(settlement: &AttachmentScanSettlement) -> &'static str {
    match settlement {
        AttachmentScanSettlement::Available => "available",
        AttachmentScanSettlement::MalwareRejected => "malware_rejected",
        AttachmentScanSettlement::Error { .. } => "scan_error",
    }
}

/// [`GenericUploadScanner`] draining the exact completed source on
/// the caller's serializable unit (retained `scanAttachmentNow`):
/// claim the pending scan for the source, compute through the
/// composition sanitization provider, settle in-unit, then return
/// the persisted source state. No pending job returns the current
/// state untouched; an interrupted compute leaves the claim lease to
/// expire and reports the in-flight `scanning` state, which the
/// executor's gate refuses as not yet available.
pub struct GenericUploadScannerImpl<P, C, I> {
    holding_id: HoldingId,
    provider: P,
    clock: Arc<C>,
    identifiers: Arc<tokio::sync::Mutex<I>>,
}

impl<P, C, I> GenericUploadScannerImpl<P, C, I> {
    pub fn new(holding_id: HoldingId, provider: P, clock: Arc<C>, identifiers: I) -> Self {
        Self {
            holding_id,
            provider,
            clock,
            identifiers: Arc::new(tokio::sync::Mutex::new(identifiers)),
        }
    }
}

impl<P, C, I> GenericUploadScanner for GenericUploadScannerImpl<P, C, I>
where
    P: AttachmentSanitizationProvider,
    C: Clock + Sync + Send,
    I: IdentifierSource + Send,
{
    fn scan_now<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        source_id: &'a str,
    ) -> crate::application::attachment_upload::GenericUploadFuture<'a, String> {
        Box::pin(async move {
            if source_id.is_empty() {
                return Err(source_required());
            }
            let row: Option<(Option<String>, String)> =
                sqlx::query_as("SELECT company_id,source_state FROM attachments WHERE id=$1")
                    .bind(source_id)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
            let Some((Some(company_id), current_state)) = row else {
                return Err(source_not_found());
            };
            self.provider.require_ready(self.clock.as_ref()).await?;
            let company = CompanyId::new(company_id.as_str()).map_err(|_| unavailable())?;
            let scope = AttachmentScanScope {
                holding_id: self.holding_id.clone(),
                company_id: company,
            };
            let filter = RecordId::new(source_id.to_owned()).map_err(|_| unavailable())?;
            let mut identifiers = self.identifiers.lock().await;
            let claim = claim_attachment_scan(
                connection,
                &scope,
                Some(&filter),
                self.clock.as_ref(),
                &mut *identifiers,
            )
            .await
            .map_err(tx_business)?;
            let Some(claim) = claim else {
                return Ok(current_state);
            };
            let prepared = prepare_current_attachment_scan(connection, claim, self.clock.as_ref())
                .await
                .map_err(tx_business)?;
            match self.provider.compute(&prepared, self.clock.as_ref()).await {
                Ok(evidence) => {
                    let receipt = retain_current_attachment_scan(
                        connection,
                        &prepared,
                        &evidence,
                        self.clock.as_ref(),
                        &mut *identifiers,
                    )
                    .await
                    .map_err(tx_business)?;
                    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    receipt
                        .require_current(connection, self.clock.as_ref())
                        .await
                        .map_err(tx_business)?;
                    Ok(settled_state(&receipt.outcome()).to_owned())
                }
                Err(AttachmentScanComputeError::Failed(failure)) => {
                    let receipt = fail_current_attachment_scan(
                        connection,
                        &prepared,
                        &failure,
                        self.clock.as_ref(),
                        &mut *identifiers,
                    )
                    .await
                    .map_err(tx_business)?;
                    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    receipt
                        .require_current(connection, self.clock.as_ref())
                        .await
                        .map_err(tx_business)?;
                    Ok(settled_state(&receipt.outcome()).to_owned())
                }
                Err(AttachmentScanComputeError::Interrupted) => Ok("scanning".to_owned()),
            }
        })
    }
}

// ---------------------------------------------------------------------------
// §f.5 Compatibility bind over the generic bind machinery
// ---------------------------------------------------------------------------

/// Set receipt scope `(branch_id, department_id)` read inside the
/// bind unit (composition `Selected` precedent).
pub type CompatReceiptScope = (Option<String>, Option<String>);

/// Composition-supplied per-request factory for the compat-bind
/// Workflow authority and version port (r16w61 §1.6 option 1 seam):
/// both parts borrow per-request state — the resolved context, the
/// in-unit set receipt scope, the bind actor's role modules and the
/// request time — that no backend-lifetime stored value can carry,
/// so composition mints them per bind instead of storing one
/// authority behind a mutex. [`CompatBindImpl`] reads the receipt
/// scope on the caller's unit before calling
/// [`CompatBindFactory::authority`], mirroring the retained
/// composition precedent's per-unit `Selected` construction; the
/// minted authority itself revalidates actor currentness on this
/// unit in its `PgCommandAuthority` phases (the precedent does so
/// via `require_selected_actor_current` on the sealed context —
/// see the lane report on why that exact path cannot cross into
/// the uploads unit today).
pub trait CompatBindFactory: Send + Sync {
    type Authority<'a>: PgCommandAuthority
    where
        Self: 'a;
    type Versions<'a>: GenericBindVersionPort
    where
        Self: 'a;

    /// Mint the Workflow authority for one bind from the resolved
    /// context (including its optional sealed handle, when the
    /// resolver retained one for this unit) and the set receipt
    /// scope read on this unit.
    fn authority<'a>(
        &'a self,
        context: &'a UploadsContext,
        receipt_scope: CompatReceiptScope,
    ) -> Self::Authority<'a>;

    /// Mint the version port for one bind from the bind actor's
    /// role modules and the request time (never a frozen mount-time
    /// `now`).
    fn versions<'a>(&'a self, role_modules: &'a [String], now: i64) -> Self::Versions<'a>;
}

fn compat_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMPAT_BIND_ADAPTER_UNAVAILABLE",
        "Compatibility binding is not ready.",
    )
}

/// Fail-closed compat bind until composition binds a
/// [`CompatBindFactory`]: compatibility families complete and scan,
/// then refuse here and the unit rolls back (r16w36 §f.5 interim
/// posture). Swap the whole `compat_bind` port when the factory
/// lands; never fall through to TS.
pub struct UnboundCompatBind;

impl UploadsCompatBind for UnboundCompatBind {
    fn bind_compat<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _context: &'a UploadsContext,
        _set_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
        _now: i64,
    ) -> UploadsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(compat_unavailable()) })
    }
}

/// [`UploadsCompatBind`] over the landed generic bind executor
/// ([`bind_generic_record_in_unit`], compatibility dialect): runs
/// the bind on the same unit under the retained deterministic key
/// and returns the bind-result `data` for the 201 reply. The clock,
/// identifiers, authorize and finance version ports are
/// composition-supplied stored values; the Workflow authority and
/// version port are minted per bind by the [`CompatBindFactory`].
pub struct CompatBindImpl<F, C, I, Z, FA, R> {
    factory: Arc<F>,
    clock: Arc<C>,
    identifiers: Arc<tokio::sync::Mutex<I>>,
    authorize: Arc<Z>,
    finance: Arc<FA>,
    resolver: Arc<R>,
}

impl<F, C, I, Z, FA, R> Clone for CompatBindImpl<F, C, I, Z, FA, R> {
    fn clone(&self) -> Self {
        Self {
            factory: self.factory.clone(),
            clock: self.clock.clone(),
            identifiers: self.identifiers.clone(),
            authorize: self.authorize.clone(),
            finance: self.finance.clone(),
            resolver: self.resolver.clone(),
        }
    }
}

impl<F, C, I, Z, FA, R> CompatBindImpl<F, C, I, Z, FA, R> {
    pub fn new(
        factory: Arc<F>,
        clock: Arc<C>,
        identifiers: I,
        authorize: Arc<Z>,
        finance: Arc<FA>,
        resolver: Arc<R>,
    ) -> Self {
        Self {
            factory,
            clock,
            identifiers: Arc::new(tokio::sync::Mutex::new(identifiers)),
            authorize,
            finance,
            resolver,
        }
    }
}

impl<F, C, I, Z, FA, R> UploadsCompatBind for CompatBindImpl<F, C, I, Z, FA, R>
where
    F: CompatBindFactory,
    C: Clock + Sync + Send,
    I: IdentifierSource + Send,
    Z: GenericBindAuthorizePort,
    FA: FinanceAttachmentVersionPort + Sync,
    R: UploadsActorResolver,
{
    fn bind_compat<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        context: &'a UploadsContext,
        set_id: &'a str,
        expected_version: i64,
        key: &'a str,
        now: i64,
    ) -> UploadsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let resolved = self.resolver.bind_actor(context, now).await?;
            let company = CompanyId::new(context.company_id.as_str()).map_err(|_| {
                BusinessError::invalid(
                    "ATTACHMENT_READ_INVALID",
                    "Use a current selected Company reader.",
                )
            })?;
            let catalogue: Vec<&str> = resolved.catalogue.iter().map(String::as_str).collect();
            let environment = |name: &str| std::env::var(name).ok();
            // Composition precedent order (`bind_generic_record_shared_in_unit`),
            // adapted to the uploads unit: read the set receipt scope on
            // this unit, then mint both parts; the minted authority
            // revalidates actor currentness on this unit in its phases.
            let receipt_scope = {
                let source = read_generic_bind_set(connection, &company, set_id)
                    .await
                    .map_err(tx_business)?;
                (
                    source.data().branch_id.clone(),
                    source.data().department_id.clone(),
                )
            };
            let mut authority = self.factory.authority(context, receipt_scope);
            let versions = self.factory.versions(&resolved.role_modules, now);
            let mut identifiers = self.identifiers.lock().await;
            let result = bind_generic_record_in_unit(
                connection,
                &mut authority,
                self.clock.as_ref(),
                &mut *identifiers,
                self.authorize.as_ref(),
                &versions,
                self.finance.as_ref(),
                &resolved.actor,
                &company,
                set_id,
                key,
                expected_version,
                &environment,
                &catalogue,
                &resolved.role_modules,
                true,
            )
            .await
            .map_err(tx_business)?;
            serde_json::to_value(result).map_err(|_| unavailable())
        })
    }
}

// ---------------------------------------------------------------------------
// §f.6 Native peel dispatch (per-leg composition services)
// ---------------------------------------------------------------------------

/// One peeled native leg service (finance journal, finance payment
/// or field writer upload), bound by composition. Receives the
/// already-buffered bounded bytes and returns the wire status and
/// full `{data: …}` body, exactly as the retained TS dispatch did.
pub trait PeelLegService: Send + Sync {
    fn upload<'a>(
        &'a self,
        context: &'a UploadsContext,
        upload_id: &'a str,
        content_type: Option<&'a str>,
        bytes: &'a [u8],
    ) -> UploadsFuture<'a, (u16, serde_json::Value)>;
}

/// [`UploadsPeelDispatch`] routing each peeled leg to its bound
/// native service; an unbound leg keeps the fail-closed retained
/// refusal ([`UnboundPeelDispatch`]) and never falls through to the
/// generic leg.
#[derive(Clone, Default)]
pub struct DelegatingPeelDispatch {
    journal: Option<Arc<dyn PeelLegService>>,
    payment: Option<Arc<dyn PeelLegService>>,
    field: Option<Arc<dyn PeelLegService>>,
}

impl DelegatingPeelDispatch {
    pub fn new(
        journal: Option<Arc<dyn PeelLegService>>,
        payment: Option<Arc<dyn PeelLegService>>,
        field: Option<Arc<dyn PeelLegService>>,
    ) -> Self {
        Self {
            journal,
            payment,
            field,
        }
    }

    pub fn unbound() -> Self {
        Self::default()
    }

    fn leg_service(&self, leg: PeelLeg) -> Option<&Arc<dyn PeelLegService>> {
        match leg {
            PeelLeg::FinanceJournal => self.journal.as_ref(),
            PeelLeg::FinancePayment => self.payment.as_ref(),
            PeelLeg::FieldWriter => self.field.as_ref(),
        }
    }
}

impl UploadsPeelDispatch for DelegatingPeelDispatch {
    fn peeled<'a>(
        &'a self,
        context: &'a UploadsContext,
        leg: PeelLeg,
        upload_id: &'a str,
        content_type: Option<&'a str>,
        bytes: &'a [u8],
    ) -> UploadsFuture<'a, (u16, serde_json::Value)> {
        Box::pin(async move {
            match self.leg_service(leg) {
                Some(service) => {
                    service
                        .upload(context, upload_id, content_type, bytes)
                        .await
                }
                None => {
                    UnboundPeelDispatch
                        .peeled(context, leg, upload_id, content_type, bytes)
                        .await
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::sync::Mutex;

    fn context() -> UploadsContext {
        UploadsContext {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            holding_id: "holding-1".into(),
            expires_at: 9_999_999,
            sealed: None,
        }
    }

    #[test]
    fn upload_url_prefix_mirrors_workspace_base() {
        assert_eq!(
            derive_upload_url_prefix("acme", None, None).unwrap(),
            "/api/v1/holdings/acme"
        );
        assert_eq!(
            derive_upload_url_prefix("acme", Some("main"), None).unwrap(),
            "/api/v1/holdings/acme/branches/main"
        );
        assert_eq!(
            derive_upload_url_prefix("acme", Some("main"), Some("ops")).unwrap(),
            "/api/v1/holdings/acme/branches/main/departments/ops"
        );
        // Department scope without a branch segment, as retained.
        assert_eq!(
            derive_upload_url_prefix("acme", None, Some("ops")).unwrap(),
            "/api/v1/holdings/acme/departments/ops"
        );
        for bad in ["", "Acme", "acme/x", "acme.example"] {
            let error = derive_upload_url_prefix(bad, None, None).unwrap_err();
            assert_eq!(error.code, "ATTACHMENT_CONFIGURATION_INVALID", "{bad}");
        }
        assert!(derive_upload_url_prefix("acme", Some("Bad Branch"), None).is_err());
        assert!(derive_upload_url_prefix("acme", None, Some("")).is_err());
    }

    #[tokio::test]
    async fn local_quarantine_writer_stores_once_then_recognizes_identical_bytes() {
        let root = tempfile::tempdir().expect("tempdir");
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))
                .expect("private tempdir");
        }
        let writer = LocalGenericUploadQuarantineWriter::new(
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
            )
            .await
            .expect("first put");
        assert_eq!(first, GenericUploadPutOutcome::Stored);
        let second = writer
            .put_once(
                "holding-1/quarantine/up-1/original",
                bytes,
                "text/csv",
                &checksum,
            )
            .await
            .expect("identical replay put");
        assert_eq!(second, GenericUploadPutOutcome::AlreadyStored);
        // Different bytes under the same key are an error, never an overwrite.
        let other = b"x,y\n9,9\n";
        let other_checksum = hex::encode(Sha256::digest(other));
        assert!(
            writer
                .put_once(
                    "holding-1/quarantine/up-1/original",
                    other,
                    "text/csv",
                    &other_checksum
                )
                .await
                .is_err()
        );
    }

    struct RecordingLeg {
        calls: Arc<Mutex<Vec<String>>>,
        status: u16,
    }

    impl PeelLegService for RecordingLeg {
        fn upload<'a>(
            &'a self,
            _context: &'a UploadsContext,
            upload_id: &'a str,
            _content_type: Option<&'a str>,
            bytes: &'a [u8],
        ) -> UploadsFuture<'a, (u16, serde_json::Value)> {
            self.calls.lock().unwrap().push(upload_id.to_owned());
            let status = self.status;
            let len = bytes.len();
            Box::pin(async move { Ok((status, serde_json::json!({"data":{"len":len}}))) })
        }
    }

    #[tokio::test]
    async fn peel_dispatch_routes_bound_leg_and_refuses_unbound() {
        let journal_calls = Arc::new(Mutex::new(Vec::new()));
        let dispatch = DelegatingPeelDispatch::new(
            Some(Arc::new(RecordingLeg {
                calls: journal_calls.clone(),
                status: 201,
            })),
            None,
            None,
        );
        let ctx = context();
        let (status, body) = dispatch
            .peeled(
                &ctx,
                PeelLeg::FinanceJournal,
                "intent-1",
                Some("application/pdf"),
                b"pdf",
            )
            .await
            .expect("bound journal leg");
        assert_eq!(status, 201);
        assert_eq!(body, serde_json::json!({"data":{"len":3}}));
        assert_eq!(*journal_calls.lock().unwrap(), vec!["intent-1".to_owned()]);

        // Unbound legs keep the retained fail-closed refusals.
        let payment = dispatch
            .peeled(&ctx, PeelLeg::FinancePayment, "intent-2", None, b"x")
            .await
            .unwrap_err();
        assert_eq!(payment.code, "FINANCE_UPLOADS_NATIVE_REQUIRED");
        let field = dispatch
            .peeled(&ctx, PeelLeg::FieldWriter, "intent-3", None, b"x")
            .await
            .unwrap_err();
        assert_eq!(field.code, "FIELD_FILES_NATIVE_REQUIRED");

        let unbound = DelegatingPeelDispatch::unbound();
        let journal = unbound
            .peeled(&ctx, PeelLeg::FinanceJournal, "intent-1", None, b"x")
            .await
            .unwrap_err();
        assert_eq!(journal.code, "FINANCE_UPLOADS_NATIVE_REQUIRED");
    }

    #[test]
    fn settled_states_match_persisted_source_states() {
        assert_eq!(
            settled_state(&AttachmentScanSettlement::Available),
            "available"
        );
        assert_eq!(
            settled_state(&AttachmentScanSettlement::MalwareRejected),
            "malware_rejected"
        );
        assert_eq!(
            settled_state(&AttachmentScanSettlement::Error {
                next_attempt: Some(2)
            }),
            "scan_error"
        );
        assert_eq!(source_required().code, "ATTACHMENT_SOURCE_REQUIRED");
        assert_eq!(source_not_found().code, "ATTACHMENT_SOURCE_NOT_FOUND");
    }

    #[test]
    fn static_readiness_probe_returns_supplied_triple() {
        use futures_util::FutureExt as _;
        let probe = StaticUploadsReadinessProbe::new(true, false, true);
        let readiness = probe.readiness(true).now_or_never().unwrap().unwrap();
        assert!(readiness.enabled && !readiness.ready && readiness.preview_ready);
    }

    #[test]
    fn unbound_compat_bind_refusal_code_is_stable() {
        let error = compat_unavailable();
        assert_eq!(error.code, "COMPAT_BIND_ADAPTER_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        fn assert_bind<B: UploadsCompatBind>() {}
        assert_bind::<UnboundCompatBind>();
    }

    #[test]
    fn uploads_context_equality_ignores_sealed_handle() {
        let mut other = context();
        other.expires_at += 1;
        assert_ne!(context(), other);
        assert_eq!(context(), context());
    }

    // GAT factory seam proof: a borrowed-authority factory of the
    // composition per-unit authority shape compiles against the
    // trait. Bodies only refuse; no connection is touched here.
    struct FakeAuthority<'a> {
        _context: &'a UploadsContext,
    }

    impl PgCommandAuthority for FakeAuthority<'_> {
        async fn lock_sources(
            &mut self,
            _c: &mut PgConnection,
            _command: &erpx_workflow_server::public::commands::WorkflowRequest,
        ) -> Result<(), PgTransactionError<BusinessError>> {
            Err(BusinessError::invalid("FAKE", "fake").into())
        }

        async fn authorize(
            &mut self,
            _c: &mut PgConnection,
            _command: &erpx_workflow_server::public::commands::WorkflowRequest,
        ) -> Result<
            erpx_workflow_server::public::commands::CommandActor,
            PgTransactionError<BusinessError>,
        > {
            Err(BusinessError::invalid("FAKE", "fake").into())
        }

        async fn verify_command(
            &mut self,
            _c: &mut PgConnection,
            _actor: &erpx_workflow_server::public::commands::CommandActor,
            _command: &erpx_workflow_server::public::commands::WorkflowRequest,
            _disposition: erpx_workflow_server::public::commands::CommandDisposition,
        ) -> Result<(), PgTransactionError<BusinessError>> {
            Err(BusinessError::invalid("FAKE", "fake").into())
        }
    }

    struct FakeVersions<'a> {
        _modules: &'a [String],
        _now: i64,
    }

    impl GenericBindVersionPort for FakeVersions<'_> {
        fn assert_version<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a AttachmentDispatchActor,
            _set: &'a crate::domain::field_visit_bind::FieldBindSet,
            _expected: i64,
            _command_id: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { Err(BusinessError::invalid("FAKE", "fake").into()) })
        }

        #[allow(clippy::too_many_arguments)]
        fn bump_version<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a AttachmentDispatchActor,
            _set: &'a crate::domain::field_visit_bind::FieldBindSet,
            _expected: i64,
            _next: i64,
            _now: i64,
            _command_id: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { Err(BusinessError::invalid("FAKE", "fake").into()) })
        }

        fn retain_version<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a AttachmentDispatchActor,
            _set: &'a crate::domain::field_visit_bind::FieldBindSet,
            _version: i64,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { Err(BusinessError::invalid("FAKE", "fake").into()) })
        }
    }

    struct FakeFactory;

    impl CompatBindFactory for FakeFactory {
        type Authority<'a> = FakeAuthority<'a>;
        type Versions<'a> = FakeVersions<'a>;

        fn authority<'a>(
            &'a self,
            context: &'a UploadsContext,
            _receipt_scope: CompatReceiptScope,
        ) -> Self::Authority<'a> {
            FakeAuthority { _context: context }
        }

        fn versions<'a>(&'a self, role_modules: &'a [String], now: i64) -> Self::Versions<'a> {
            FakeVersions {
                _modules: role_modules,
                _now: now,
            }
        }
    }

    #[test]
    fn compat_factory_mints_borrowed_authority_and_versions() {
        fn assert_factory<F: CompatBindFactory>() {}
        assert_factory::<FakeFactory>();
        let factory = FakeFactory;
        let modules = vec!["people".to_owned()];
        let versions = factory.versions(&modules, 42);
        assert_eq!(versions._now, 42);
        assert_eq!(versions._modules, modules.as_slice());
    }
}
