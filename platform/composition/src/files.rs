//! Native Files attachment metadata read assembly. Current Account/Holding
//! authority remains with the selected coordinator; owner ports supply the
//! bounded attachment-set and link-status facts.
use crate::business_http::BusinessScopeSlugs;
#[cfg(feature = "field-service")]
use erpx_collaboration_server::public::messaging_native::{
    MessagingActor, read_room, require_member,
};
#[cfg(feature = "existing-business")]
use erpx_customer_authority_server::public::portal_session::{
    PgPortalEnrollment, PortalCustomerRequest, PortalSessionEvidence, PortalSessionFuture,
    PortalSessionVerifier, resolve_portal_customer,
};
use erpx_files_server::public::attachment_command::{
    AttachmentWithdrawAuthority, WithdrawAttachmentRequest, WithdrawOwnerAccess, WithdrawTarget,
    normalize_withdrawal, withdraw_attachment, withdraw_owner_access,
};
use erpx_files_server::public::attachment_http::{
    AttachmentCommandHttpWithdrawRequest, AttachmentReadHttpBackend, AttachmentReadHttpFuture,
    AttachmentReadHttpListRequest, AttachmentReadHttpReply, AttachmentReadHttpStatusRequest,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_content::{
    AttachmentContentAuthority, ContentFacts, ContentVariant, PgContentPorts,
    PrivateAttachmentReadSource, read_private_attachment_source,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::{
    attachment_http::{AttachmentContentHttpByAttachmentRequest, AttachmentContentHttpByLinkRequest, AttachmentContentHttpReply, AttachmentSetUploadHttpRequest, AttachmentUploadHttpRequest, PmsRecordBindHttpError, PmsRecordBindHttpRequest, content_http_reply},
    canonical_original::LocalOriginalStore,
    project_attachment::{ProjectAttachmentContentVariant, project_attachment_link_target_id},
};
#[cfg(feature = "existing-business")]
use erpx_projects_server::public::project_attachment_read_http::ProjectAttachmentContentHttpResponse;
use erpx_files_server::public::attachment_read::{
    AttachmentListFilter, AttachmentReader, AttachmentTarget, AttachmentTargetAuthority,
    AttachmentTargetScope, PostgresAttachmentRead, attachment_link_status, list_attachment_sets,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::portal_attachment_http::{
    PortalAttachmentEvidenceDownloadRequest, PortalAttachmentHttpBackend,
    PortalAttachmentHttpFuture, PortalAttachmentHttpReply,
    PortalAttachmentHttpWithdrawRequest, PortalAttachmentPreviewRequest,
};
#[cfg(feature = "existing-business")]
use erpx_support_server::public::ticket_portal::{
    PgTicketPortal, PortalCustomer, TicketPortalPorts, binding_image, portal_installed,
};
use erpx_identity_access_server::public::portal_session::{
    PortalSessionProof, PortalSessionReadRequest, verify_portal_session,
};
use erpx_identity_access_server::public::{
    AccountPolicy, AuthenticationSecrets, DeviceProof, OpaqueSecret, RequestAudience,
    SecretPurpose, SystemAuthenticationSecrets,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    selected_command_authority::require_selected_actor_current,
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
#[cfg(feature = "existing-business")]
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgUnitOfWork, TransactionOptions};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, RecordId,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_create_set::{
    CreateAttachmentSetInput, CreateSetCall, PgAttachmentCreateSetAuthority,
    PostgresAttachmentCreateSet, UnavailableIntakeReadiness, create_attachment_set,
    create_set_environment,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_http::AttachmentCreateSetHttpRequest;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::native_r3_attachment_sets::{SetsRoute, classify};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_http::AttachmentLinkHttpRequest;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_http::AttachmentGenericBindHttpRequest;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_link::{
    LinkExistingInput, PostgresAttachmentLink, link_environment, link_existing_attachment,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_create_set::AttachmentIntakeReadinessPort;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_features::{
    attachment_uploads_frozen, attachments_v2_enabled, attachments_v2_read_only,
};
#[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
use crate::field_attachment_intake_command::FieldIntakeProviderReadiness as _;
#[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
use erpx_files_server::public::attachment_upload::{
    GenericUploadActor, GenericUploadEnvironment, GenericUploadFuture, GenericUploadHttpBackend,
    GenericUploadHttpContext, GenericUploadHttpContextFacts, GenericUploadScanner,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_http::AttachmentReserveFileHttpRequest;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_reserve::{
    AttachmentReserveEnvironment, AttachmentReservePorts, PostgresAttachmentReserve,
    ReserveFileInput, StoragePolicySnapshot, reserve_attachment_file,
};
use erpx_files_server::public::native_r3_link_set::{
    LinkRow, LinkSetExecutor, LinkSetFuture, LinkSetRequest, LinkSetWork,
};
use std::sync::Mutex;
#[cfg(feature = "existing-business")]
use erpx_projects_server::public::project_attachment_read_http::{
    ProjectAttachmentReadHttpBackend, ProjectAttachmentReadLinksBySetHttpRequest,
};

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FILES_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_UNAVAILABLE",
        "The Files workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct FilesSources;

impl HoldingWorkSourcePreparation for FilesSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Copy)]
struct ReserveFileSources;

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for ReserveFileSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_manage_erpx_server::public::lock_beta_policy_sources(connection).await?;
            Ok(())
        })
    }
}

#[cfg(feature = "existing-business")]
fn reserve_snapshot(
    company: &CompanyId,
    limit: Option<i64>,
) -> Result<StoragePolicySnapshot, BusinessError> {
    StoragePolicySnapshot::new(vec![(company.as_str().to_owned(), limit)])
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Copy)]
struct RecordBindSources { shared: bool }

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for RecordBindSources {
    fn prepare<'a>(&'a self, c: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            erpx_commercial_server::public::purchases::lock_commercial_authority_sources(c).await?;
            if self.shared {
                crate::field_attachment_link_routing::lock_bind_set_routing_sources(c).await?;
                erpx_quality_server::public::attachment_descriptor::lock_quality_attachment_descriptor(c).await?;
            }
            Ok(())
        })
    }
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Copy)]
struct LinkContentOwnerSources;

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for LinkContentOwnerSources {
    fn prepare<'a>(&'a self, connection: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(crate::field_attachment_link_routing::lock_withdraw_link_routing_sources(connection))
    }
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Copy)]
struct SupplierBillContentSources {
    scheduled_release: bool,
}

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for SupplierBillContentSources {
    fn prepare<'a>(&'a self, connection: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            crate::supplier_bill_attachment_leases::lock_supplier_bill_attachment_sources(
                connection, self.scheduled_release,
            ).await?;
            crate::field_attachment_link_routing::lock_withdraw_link_routing_sources(connection).await
        })
    }
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Copy)]
struct MessagingContentSources {
    scheduled_release: bool,
}

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for MessagingContentSources {
    fn prepare<'a>(&'a self, connection: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            crate::messaging_attachment_leases::lock_messaging_attachment_sources(
                connection, self.scheduled_release,
            ).await?;
            crate::field_attachment_link_routing::lock_withdraw_link_routing_sources(connection).await
        })
    }
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Copy)]
struct TalentContentSources {
    scheduled_release: bool,
}

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for TalentContentSources {
    fn prepare<'a>(&'a self, connection: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            crate::talent_attachment_leases::lock_talent_attachment_sources(
                connection, self.scheduled_release,
            ).await?;
            crate::field_attachment_link_routing::lock_withdraw_link_routing_sources(connection).await
        })
    }
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Copy)]
struct IncidentContentSources {
    scheduled_release: bool,
}

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for IncidentContentSources {
    fn prepare<'a>(&'a self, connection: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            crate::incident_attachment_sources::lock_incident_attachment_sources(
                connection, self.scheduled_release,
            ).await?;
            crate::field_attachment_link_routing::lock_withdraw_link_routing_sources(connection).await
        })
    }
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Copy)]
struct SupportTicketContentSources {
    scheduled_release: bool,
}

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for SupportTicketContentSources {
    fn prepare<'a>(&'a self, connection: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            crate::support_ticket_attachment_sources::lock_support_ticket_attachment_sources(
                connection, self.scheduled_release,
            ).await?;
            crate::field_attachment_link_routing::lock_withdraw_link_routing_sources(connection).await
        })
    }
}

/// Source leases for the canonical by-attachment read. Each mounted owner
/// is locked only when its content configuration is mounted, so a partially
/// mounted backend still serves the mounted owner and fails closed for the
/// other instead of refusing the whole read. The withdraw-routing leases
/// always follow, for every owner reader and the generic fence alike. The
/// project reader needs no owner leases beyond the withdraw routing, exactly
/// as on the shared-project wire.
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy)]
struct ContentByAttachmentSources {
    ticket_scheduled_release: Option<bool>,
    incident_scheduled_release: Option<bool>,
    brand_scheduled_release: Option<bool>,
    messaging_scheduled_release: Option<bool>,
    supplier_bill_scheduled_release: Option<bool>,
    talent_scheduled_release: Option<bool>,
    inventory_scheduled_release: Option<bool>,
}

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for ContentByAttachmentSources {
    fn prepare<'a>(&'a self, connection: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if let Some(scheduled_release) = self.ticket_scheduled_release {
                crate::support_ticket_attachment_sources::lock_support_ticket_attachment_sources(
                    connection, scheduled_release,
                ).await?;
            }
            if let Some(scheduled_release) = self.incident_scheduled_release {
                crate::incident_attachment_sources::lock_incident_attachment_sources(
                    connection, scheduled_release,
                ).await?;
            }
            if let Some(scheduled_release) = self.brand_scheduled_release {
                crate::brand_attachment_content::lock_brand_content_sources(
                    connection, scheduled_release,
                ).await?;
            }
            if let Some(scheduled_release) = self.messaging_scheduled_release {
                crate::messaging_attachment_leases::lock_messaging_attachment_sources(
                    connection, scheduled_release,
                ).await?;
            }
            if let Some(scheduled_release) = self.supplier_bill_scheduled_release {
                crate::supplier_bill_attachment_leases::lock_supplier_bill_attachment_sources(
                    connection, scheduled_release,
                ).await?;
            }
            if let Some(scheduled_release) = self.talent_scheduled_release {
                crate::talent_attachment_leases::lock_talent_attachment_sources(
                    connection, scheduled_release,
                ).await?;
            }
            if let Some(scheduled_release) = self.inventory_scheduled_release {
                crate::inventory_attachment_content::lock_inventory_content_sources(
                    connection, scheduled_release,
                ).await?;
            }
            crate::field_attachment_link_routing::lock_withdraw_link_routing_sources(connection).await
        })
    }
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Copy)]
struct BrandContentSources {
    scheduled_release: bool,
}

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for BrandContentSources {
    fn prepare<'a>(&'a self, connection: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            crate::brand_attachment_content::lock_brand_content_sources(
                connection,
                self.scheduled_release,
            ).await?;
            crate::field_attachment_link_routing::lock_withdraw_link_routing_sources(connection).await
        })
    }
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Copy)]
struct InventoryContentSources {
    scheduled_release: bool,
}

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for InventoryContentSources {
    fn prepare<'a>(&'a self, connection: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            crate::inventory_attachment_content::lock_inventory_content_sources(
                connection,
                self.scheduled_release,
            ).await?;
            crate::field_attachment_link_routing::lock_withdraw_link_routing_sources(connection).await
        })
    }
}

fn attachment_read_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_FILE_READ_CHANGED",
        "The private file routing, evidence or current authority changed while it was being read.",
    )
}

#[cfg(feature = "existing-business")]
struct PmsBindIdentifiers;

#[cfg(feature = "existing-business")]
impl erpx_platform_shared_server::public::IdentifierSource for PmsBindIdentifiers {
    fn next(&mut self) -> erpx_platform_shared_server::public::RecordId {
        erpx_platform_shared_server::public::RecordId::new(uuid::Uuid::new_v4().to_string())
            .expect("UUID is a valid record identifier")
    }
}

#[cfg(feature = "existing-business")]
fn pms_bind_purchase_mode() -> Result<erpx_commercial_server::public::purchases::PackageEnforcementMode, BusinessError> {
    use erpx_commercial_server::public::purchases::PackageEnforcementMode::{Disabled, Enforced, Shadow};
    let mode = match std::env::var("ERPX_PMS_PACKAGE_ENFORCEMENT").as_deref() {
        Ok("disabled") | Err(std::env::VarError::NotPresent) => Disabled,
        Ok("shadow") => Shadow,
        Ok("enforced") => Enforced,
        _ => return Err(BusinessError::new(
            FailureKind::Unavailable, "PACKAGE_ENFORCEMENT_CONFIGURATION", "Package enforcement is unavailable.",
        )),
    };
    if mode != Disabled && std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable, "PACKAGE_ENFORCEMENT_ENVIRONMENT", "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

#[cfg(feature = "existing-business")]
pub(crate) trait WithdrawalOwners: Send + Sync {
    fn generic_company_allowed(&self, holding: &HoldingId, company: &CompanyId) -> bool;

    fn legacy_field_alias(&self, holding: &HoldingId) -> bool;

    fn legacy_generic_company_allowed(&self, holding: &HoldingId, company: &CompanyId) -> bool;

    fn prepare<'a>(&'a self, connection: &'a mut PgConnection)
        -> PgWorkFuture<'a, (), BusinessError>;

    fn withdraw<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AuthorizedWorkContext,
        route: crate::field_attachment_link_routing::WithdrawLinkRoute,
        link_id: &'a str,
        key: &'a str,
        reason: &'a str,
    ) -> PgWorkFuture<'a, AttachmentReadHttpReply, BusinessError>;
}

#[cfg(feature = "existing-business")]
#[derive(Clone)]
struct WithdrawalSources(Arc<dyn WithdrawalOwners>);

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for WithdrawalSources {
    fn prepare<'a>(&'a self, connection: &'a mut PgConnection)
        -> PgWorkFuture<'a, (), BusinessError>
    {
        self.0.prepare(connection)
    }
}

#[derive(Clone)]
pub struct FilesConfiguration {
    holding: HoldingId,
    holding_slug: String,
    company: CompanyId,
}

impl FilesConfiguration {
    pub fn new(holding: HoldingId, holding_slug: String, company: CompanyId) -> Self {
        Self {
            holding,
            holding_slug,
            company,
        }
    }

    pub fn holding(&self) -> &HoldingId {
        &self.holding
    }

    pub fn holding_slug(&self) -> &str {
        &self.holding_slug
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

/// Private Customer portal transport facts for the native Files withdraw. The
/// Control pool verifies the opaque product session; the Holding pool owns the
/// customer binding, the Files rows and their one Serializable transaction.
#[cfg(feature = "existing-business")]
#[derive(Clone)]
pub struct PortalFilesRuntime {
    control: DatabasePool,
    holding: DatabasePool,
    environment: String,
    /// Registered product Host -> SSO audience key (for example `portal`).
    products: Vec<(String, String)>,
}

impl PortalFilesRuntime {
    fn audience(&self, host: &str) -> Option<&str> {
        self.products
            .iter()
            .find(|(registered, _)| registered == host)
            .map(|(_, audience)| audience.as_str())
    }
}

fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "branchSlug": workspace.branch_slug,
        "departmentSlug": workspace.department_slug,
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "role": assignment.role,
        "assignmentScopeKind": match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

#[derive(Clone)]
struct CurrentAttachmentAuthority {
    company_id: CompanyId,
    branch_id: Option<String>,
    department_id: Option<String>,
    version: i64,
}

impl AttachmentTargetAuthority for CurrentAttachmentAuthority {
    fn authorize_read<'a>(
        &'a self,
        _: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        _target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        let company_id = self.company_id.clone();
        let branch_id = self.branch_id.clone();
        let department_id = self.department_id.clone();
        let version = if self.version > 0 { self.version } else { 1 };
        Box::pin(async move {
            if reader.company_id() != &company_id {
                return Err(scope().into());
            }
            AttachmentTargetScope::new(company_id, branch_id, department_id, version)
                .map_err(Into::into)
        })
    }
}

/// Perform the generic Files withdrawal with the actor and connection already
/// authorized for the caller's transaction.
async fn withdraw_generic<C: Clock + Send + Sync>(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    link_id: &str,
    reason: &str,
    command_key: &str,
    clock: &C,
) -> Result<AttachmentReadHttpReply, Error> {
    current.require_permission("records.write")?;
    current.require_permission("records.read")?;
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let normalized =
        normalize_withdrawal(reason, command_key).map_err(PgTransactionError::Business)?;
    let reader = AttachmentReader::new(
        current.user_id().as_str().to_owned(),
        workspace.company_id.clone(),
        workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        current.expires_at(),
    )
    .map_err(PgTransactionError::Business)?;
    let authority = CurrentWithdrawAuthority {
        company_id: workspace.company_id.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        current,
        clock,
    };
    let now = clock.now();
    withdraw_attachment(
        connection,
        &authority,
        WithdrawAttachmentRequest {
            actor_id: current.user_id().as_str(),
            company_id: workspace.company_id.as_str(),
            link_id,
            reason: &normalized.reason,
            command_key: &normalized.command_key,
            now: now.get(),
        },
    )
    .await?;
    let read_authority = CurrentAttachmentAuthority {
        company_id: workspace.company_id.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        version: assignment.version,
    };
    let ports = PostgresAttachmentRead::new(read_authority);
    let data = attachment_link_status(
        connection,
        &ports,
        &reader,
        link_id,
        false,
        now.get(),
    )
    .await?;
    let data = serde_json::to_value(data)
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    Ok(AttachmentReadHttpReply {
        data,
        context: context(current),
    })
}

fn owner_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ATTACHMENT_FORBIDDEN",
        "Your current assignment cannot read this file's record.",
    )
}

fn owner_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "The file owner was not found in this Company.",
    )
}

fn owner_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_WITHDRAW_AUTHORITY_CHANGED",
        "The selected role or file record changed. Reload and retry.",
    )
}

/// Withdraw-only owner authority. The generic Files scope is not enough: the
/// owning read port must also prove the current actor may read the target, and
/// the same proof is repeated after the Files row lock so a grant revoked in
/// between cannot withdraw a draft.
struct CurrentWithdrawAuthority<'a, C> {
    company_id: CompanyId,
    branch_id: Option<String>,
    department_id: Option<String>,
    current: &'a AuthorizedWorkContext,
    clock: &'a C,
}

impl<'a, C: Clock + Send + Sync> CurrentWithdrawAuthority<'a, C> {
    async fn authorize<'b>(
        &'b self,
        c: &'b mut PgConnection,
        target: &'b WithdrawTarget<'b>,
    ) -> Result<(), BusinessError> {
        if target.company_id != self.company_id.as_str() {
            return Err(scope());
        }
        if let (Some(current), Some(set)) = (&self.branch_id, target.branch_id)
            && current != set
        {
            return Err(scope());
        }
        if let (Some(current), Some(set)) = (&self.department_id, target.department_id)
            && current != set
        {
            return Err(scope());
        }
        self.current
            .require_permission("records.read")
            .map_err(|_| owner_denied())?;
        match withdraw_owner_access(target.target_type) {
            WithdrawOwnerAccess::RecordsRead => {}
            WithdrawOwnerAccess::Brand => {
                if !self.current.modules().iter().any(|value| value == "brand") {
                    return Err(owner_denied());
                }
                match target.target_type {
                    "holding_brand" if target.target_id != self.current.holding_id().as_str() => {
                        return Err(owner_missing());
                    }
                    "company_storefront_brand" if target.target_id != self.company_id.as_str() => {
                        return Err(owner_missing());
                    }
                    "branch_brand" => {
                        if let Some(branch) = &self.branch_id
                            && target.target_id != branch
                        {
                            return Err(owner_missing());
                        }
                    }
                    _ => {}
                }
            }
            WithdrawOwnerAccess::Legal => {
                self.current
                    .require_permission("legal.read")
                    .map_err(|_| owner_denied())?;
            }
            WithdrawOwnerAccess::Messaging => {
                #[cfg(feature = "field-service")]
                {
                    if !self
                        .current
                        .modules()
                        .iter()
                        .any(|value| value == "collaboration")
                    {
                        return Err(owner_denied());
                    }
                    let room = read_room(c, &self.company_id, target.target_id)
                        .await
                        .map_err(business)?
                        .ok_or_else(owner_missing)?;
                    let actor = MessagingActor {
                        user_id: self.current.user_id().as_str().to_owned(),
                        display_name: self.current.user_id().as_str().to_owned(),
                        company_id: self.company_id.as_str().to_owned(),
                    };
                    require_member(&actor, &room)?;
                }
                #[cfg(not(feature = "field-service"))]
                {
                    let _ = (c, target);
                    return Err(owner_denied());
                }
            }
            WithdrawOwnerAccess::Portal => {
                if !self.current.has_permission("commerce.read")
                    && !self.current.has_permission("support.read")
                {
                    return Err(owner_denied());
                }
            }
        }
        Ok(())
    }
}

impl<C: Clock + Send + Sync> AttachmentWithdrawAuthority for CurrentWithdrawAuthority<'_, C> {
    fn authorize_withdraw<'c>(
        &'c self,
        c: &'c mut PgConnection,
        target: &'c WithdrawTarget<'c>,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            self.authorize(c, target).await?;
            Ok(())
        })
    }

    fn revalidate_withdraw<'c>(
        &'c self,
        c: &'c mut PgConnection,
        target: &'c WithdrawTarget<'c>,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            self.authorize(c, target).await?;
            let now = self.clock.now().get();
            if now >= self.current.expires_at() {
                return Err(owner_changed().into());
            }
            require_selected_actor_current(c, self.current, now).await?;
            Ok(())
        })
    }
}

/// Mounted customer ticket-portal preview facts: the Holding byte store and
/// the scheduled-release lock posture (the same flag the PDA passes to the
/// staff support-ticket content configuration). Absence fails closed before
/// any byte-store read, after the verified binding and preview source have
/// already answered -- TS `files.get` ordering.
#[cfg(feature = "existing-business")]
#[derive(Clone)]
pub(crate) struct CustomerTicketPreviewConfiguration {
    pub(crate) store: Option<Arc<crate::files_object_store::HoldingOriginalStore>>,
    pub(crate) scheduled_release: bool,
}

pub struct FilesService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: FilesConfiguration,
    clock: Arc<C>,
    portal: Option<PortalFilesRuntime>,
    #[cfg(feature = "existing-business")]
    project_bind: Option<(CompanyId, Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>)>,
    #[cfg(feature = "existing-business")]
    project_content_store: Option<Arc<LocalOriginalStore>>,
    #[cfg(feature = "existing-business")]
    supplier_bill_content: Option<crate::supplier_bill_attachment_content::SupplierBillAttachmentContentConfiguration>,
    #[cfg(feature = "existing-business")]
    messaging_content: Option<crate::messaging_attachment_content::MessagingAttachmentContentConfiguration>,
    #[cfg(feature = "existing-business")]
    talent_content: Option<crate::talent_attachment_content::TalentAttachmentContentConfiguration>,
    #[cfg(feature = "existing-business")]
    incident_content: Option<crate::incident_attachment_content::IncidentAttachmentContentConfiguration>,
    #[cfg(feature = "existing-business")]
    brand_content: Option<crate::brand_attachment_content::BrandAttachmentContentConfiguration>,
    #[cfg(feature = "existing-business")]
    inventory_content: Option<crate::inventory_attachment_content::InventoryAttachmentContentConfiguration>,
    #[cfg(feature = "existing-business")]
    support_ticket_content: Option<crate::support_ticket_attachment_content::SupportTicketAttachmentContentConfiguration>,
    #[cfg(feature = "existing-business")]
    generic_content_store: Option<Arc<crate::files_object_store::HoldingOriginalStore>>,
    #[cfg(feature = "existing-business")]
    customer_ticket_preview: Option<CustomerTicketPreviewConfiguration>,
    #[cfg(feature = "existing-business")]
    reserve_intake: Option<Arc<dyn AttachmentIntakeReadinessPort>>,
}

#[cfg(feature = "existing-business")]
pub(crate) struct ReserveFileArgs<'a> {
    pub(crate) host: &'a str,
    pub(crate) proof: DeviceProof,
    pub(crate) holding_slug: String,
    pub(crate) set_id: String,
    pub(crate) reserve_input: ReserveFileInput,
    pub(crate) key: String,
}

#[cfg(feature = "existing-business")]
struct WithdrawPublicArgs<'a> {
    host: &'a str,
    proof: DeviceProof,
    selection: HoldingWorkspaceRequest,
    request: AttachmentCommandHttpWithdrawRequest<'a>,
    owners: Arc<dyn WithdrawalOwners>,
    rendered: bool,
    legacy_field: bool,
}

impl<C: Clock + Send + Sync + 'static> FilesService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: FilesConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            portal: None,
            #[cfg(feature = "existing-business")]
            project_bind: None,
            #[cfg(feature = "existing-business")]
            project_content_store: None,
            #[cfg(feature = "existing-business")]
            supplier_bill_content: None,
            #[cfg(feature = "existing-business")]
            messaging_content: None,
            #[cfg(feature = "existing-business")]
            talent_content: None,
            #[cfg(feature = "existing-business")]
            incident_content: None,
            #[cfg(feature = "existing-business")]
            support_ticket_content: None,
            #[cfg(feature = "existing-business")]
            brand_content: None,
            #[cfg(feature = "existing-business")]
            inventory_content: None,
            #[cfg(feature = "existing-business")]
            generic_content_store: None,
            #[cfg(feature = "existing-business")]
            customer_ticket_preview: None,
            #[cfg(feature = "existing-business")]
            reserve_intake: None,
        }
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn with_project_bind(
        mut self,
        company: CompanyId,
        catalogue: Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>,
    ) -> Self {
        self.project_bind = Some((company, catalogue));
        self
    }

    #[cfg(all(
        feature = "existing-business",
        feature = "files-scan-worker",
        feature = "private-field-api"
    ))]
    pub(crate) fn with_project_content_store(mut self, store: Option<Arc<LocalOriginalStore>>) -> Self {
        self.project_content_store = store;
        self
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn with_supplier_bill_content(
        mut self,
        configuration: crate::supplier_bill_attachment_content::SupplierBillAttachmentContentConfiguration,
    ) -> Self {
        self.supplier_bill_content = Some(configuration);
        self
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn with_messaging_content(
        mut self,
        configuration: crate::messaging_attachment_content::MessagingAttachmentContentConfiguration,
    ) -> Self {
        self.messaging_content = Some(configuration);
        self
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub fn with_talent_content(
        mut self,
        configuration: crate::talent_attachment_content::TalentAttachmentContentConfiguration,
    ) -> Self {
        self.talent_content = Some(configuration);
        self
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn with_incident_content(
        mut self,
        configuration: crate::incident_attachment_content::IncidentAttachmentContentConfiguration,
    ) -> Self {
        self.incident_content = Some(configuration);
        self
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn with_support_ticket_content(
        mut self,
        configuration: crate::support_ticket_attachment_content::SupportTicketAttachmentContentConfiguration,
    ) -> Self {
        self.support_ticket_content = Some(configuration);
        self
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn with_brand_content(
        mut self,
        configuration: crate::brand_attachment_content::BrandAttachmentContentConfiguration,
    ) -> Self {
        self.brand_content = Some(configuration);
        self
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn with_inventory_content(
        mut self,
        configuration: crate::inventory_attachment_content::InventoryAttachmentContentConfiguration,
    ) -> Self {
        self.inventory_content = Some(configuration);
        self
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn with_generic_content_store(
        mut self,
        store: Option<Arc<crate::files_object_store::HoldingOriginalStore>>,
    ) -> Self {
        self.generic_content_store = store;
        self
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn with_customer_ticket_preview(
        mut self,
        configuration: CustomerTicketPreviewConfiguration,
    ) -> Self {
        self.customer_ticket_preview = Some(configuration);
        self
    }

    #[cfg(feature = "existing-business")]
    pub(crate) fn with_reserve_intake(
        mut self,
        intake: Option<Arc<dyn AttachmentIntakeReadinessPort>>,
    ) -> Self {
        self.reserve_intake = intake;
        self
    }

    /// Attach the exact Control/Holding pools used by the external Customer
    /// portal. The portal session is verified here; no staff header or account
    /// cookie can reach this path.
    #[cfg(feature = "existing-business")]
    pub fn with_portal(
        mut self,
        control: DatabasePool,
        holding: DatabasePool,
        environment: String,
        products: Vec<(String, String)>,
    ) -> Self {
        self.portal = Some(PortalFilesRuntime {
            control,
            holding,
            environment,
            products,
        });
        self
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.read".into(),
            module: None,
            destination: "files".into(),
            api: true,
        }
    }

    fn write_access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.write".into(),
            module: None,
            destination: "files".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    #[cfg(feature = "existing-business")]
    pub async fn create_set<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        set_input: CreateAttachmentSetInput,
        key: String,
    ) -> Result<AttachmentReadHttpReply, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let action_company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let intake = self.reserve_intake.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let request = input()?;
                    if request.company_id != company {
                        return Err(scope());
                    }
                    if !request.mutation {
                        return Err(scope());
                    }
                    Ok(request)
                },
                Self::write_access(),
                FilesSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let action_company = action_company.clone();
                    let clock = clock.clone();
                    let set_input = set_input.clone();
                    let key = key.clone();
                    let intake = intake.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != action_company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let intake = intake.ok_or_else(|| {
                            PgTransactionError::Business(unavailable())
                        })?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let reader = AttachmentReader::new(
                            current.user_id().as_str().to_owned(),
                            workspace.company_id.clone(),
                            workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            current.expires_at(),
                        )
                        .map_err(PgTransactionError::Business)?;
                        let now = clock.now().get();
                        let authority_clock = now;
                        let authority = PgAttachmentCreateSetAuthority::new(
                            crate::attachment_dispatcher_ports::StaffAttachmentDispatcherPorts::new(),
                            crate::generic_attachment_bind::dispatch_actor(current),
                            crate::media_publication_manage::permission_ids().clone(),
                            current.modules().to_vec(),
                            intake,
                        )
                        .with_clock(Arc::new(move || authority_clock));
                        let ports = PostgresAttachmentCreateSet::new(authority);
                        let view = create_attachment_set(
                            connection,
                            &ports,
                            &reader,
                            &set_input,
                            CreateSetCall {
                                idempotency_key: &key,
                                environment: &create_set_environment(),
                                compatibility_adapter: false,
                                now,
                            },
                        )
                        .await?;
                        let data = serde_json::to_value(view)
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        Ok(AttachmentReadHttpReply {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
    #[cfg(feature = "existing-business")]
    pub(crate) async fn reserve_file<Input>(
        &self,
        args: ReserveFileArgs<'_>,
        input: Input,
    ) -> Result<AttachmentReadHttpReply, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let ReserveFileArgs {
            host,
            proof,
            holding_slug,
            set_id,
            reserve_input,
            key,
        } = args;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let action_company = self.configuration.company.clone();
        let slug = self.configuration.holding_slug.clone();
        let clock = self.clock.clone();
        let intake = self.reserve_intake.clone();
        let want_slug = holding_slug.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let request = input()?;
                    if request.company_id != company {
                        return Err(scope());
                    }
                    if want_slug != slug {
                        return Err(scope());
                    }
                    if !request.mutation {
                        return Err(scope());
                    }
                    Ok(request)
                },
                Self::write_access(),
                ReserveFileSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let action_company = action_company.clone();
                    let clock = clock.clone();
                    let intake = intake.clone();
                    let holding_slug = holding_slug.clone();
                    let set_id = set_id.clone();
                    let reserve_input = reserve_input.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != action_company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let intake = intake.ok_or_else(|| {
                            PgTransactionError::Business(unavailable())
                        })?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let reader = AttachmentReader::new(
                            current.user_id().as_str().to_owned(),
                            workspace.company_id.clone(),
                            workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            current.expires_at(),
                        )
                        .map_err(PgTransactionError::Business)?;
                        let now = clock.now().get();
                        let authority_clock = now;
                        let authority = PgAttachmentCreateSetAuthority::new(
                            crate::attachment_dispatcher_ports::StaffAttachmentDispatcherPorts::new(),
                            crate::generic_attachment_bind::dispatch_actor(current),
                            crate::media_publication_manage::permission_ids().clone(),
                            current.modules().to_vec(),
                            intake,
                        )
                        .with_clock(Arc::new(move || authority_clock));
                        let limit = erpx_manage_erpx_server::public::company_storage_limit(
                            connection,
                            reader.company_id(),
                        )
                        .await?;
                        let snapshot = reserve_snapshot(reader.company_id(), limit)?;
                        let ports = PostgresAttachmentReserve::with_storage_policy_snapshot(
                            authority,
                            snapshot,
                        );
                        if let Some(set) = ports
                            .read_set_by_id(
                                connection,
                                reader.company_id().as_str(),
                                &set_id,
                            )
                            .await?
                        {
                            match classify(&set.target_type) {
                                SetsRoute::FinanceJournal
                                | SetsRoute::FinancePayment => {
                                    return Err(BusinessError::new(
                                        FailureKind::Unavailable,
                                        "ATTACHMENT_OWNER_UNAVAILABLE",
                                        "File evidence ownership is unavailable.",
                                    )
                                    .into());
                                }
                                SetsRoute::Generic
                                | SetsRoute::Project
                                | SetsRoute::FieldServiceVisit => {}
                            }
                        }
                        let upload_url_prefix =
                            format!("/api/v1/holdings/{holding_slug}/uploads");
                        let environment = AttachmentReserveEnvironment {
                            v2_enabled: attachments_v2_enabled(),
                            uploads_frozen: attachment_uploads_frozen(),
                        };
                        let reserved = reserve_attachment_file(
                            connection,
                            &ports,
                            &reader,
                            current.holding_id().as_str(),
                            &set_id,
                            &reserve_input,
                            &key,
                            &upload_url_prefix,
                            &environment,
                            now,
                        )
                        .await?;
                        Ok(AttachmentReadHttpReply {
                            data: serde_json::json!({
                                "uploadIntentId": reserved.upload_intent_id,
                                "attachmentLinkId": reserved.attachment_link_id,
                                "uploadUrl": reserved.upload_url,
                                "expiresAt": reserved.expires_at,
                            }),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    // --- Insertion F2: FilesService::link_existing (POST) ---
    #[cfg(feature = "existing-business")]
    pub async fn link_existing<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        set_id: String,
        link_input: LinkExistingInput,
        key: String,
    ) -> Result<AttachmentReadHttpReply, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let action_company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let request = input()?;
                    if request.company_id != company {
                        return Err(scope());
                    }
                    if !request.mutation {
                        return Err(scope());
                    }
                    Ok(request)
                },
                Self::write_access(),
                FilesSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let action_company = action_company.clone();
                    let clock = clock.clone();
                    let set_id = set_id.clone();
                    let link_input = link_input.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != action_company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let reader = AttachmentReader::new(
                            current.user_id().as_str().to_owned(),
                            workspace.company_id.clone(),
                            workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            current.expires_at(),
                        )
                        .map_err(PgTransactionError::Business)?;
                        let now = clock.now().get();
                        let authority_clock = now;
                        // Intake readiness is never consulted by the link
                        // ports (authorize/lock only); the fail-closed
                        // readiness satisfies the constructor without
                        // inventing an intake verdict.
                        let authority = PgAttachmentCreateSetAuthority::new(
                            crate::attachment_dispatcher_ports::StaffAttachmentDispatcherPorts::new(),
                            crate::generic_attachment_bind::dispatch_actor(current),
                            crate::media_publication_manage::permission_ids().clone(),
                            current.modules().to_vec(),
                            Arc::new(UnavailableIntakeReadiness),
                        )
                        .with_clock(Arc::new(move || authority_clock));
                        let ports = PostgresAttachmentLink::new(authority);
                        let result = link_existing_attachment(
                            connection,
                            &ports,
                            &reader,
                            &set_id,
                            &link_input,
                            &key,
                            &link_environment(),
                            now,
                        )
                        .await?;
                        Ok(AttachmentReadHttpReply {
                            data: serde_json::json!({
                                "attachmentLinkId": result.attachment_link_id,
                                "sourceId": result.source_id,
                            }),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    // --- Insertion F3: FilesService::link_set (generic GET work host) ---
    pub async fn link_set<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        work: Arc<Mutex<Option<LinkSetWork>>>,
    ) -> Result<Vec<LinkRow>, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                FilesSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let work = work.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let reader = AttachmentReader::new(
                            current.user_id().as_str().to_owned(),
                            workspace.company_id.clone(),
                            workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            current.expires_at(),
                        )
                        .map_err(PgTransactionError::Business)?;
                        let authority = CurrentAttachmentAuthority {
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            department_id: workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            version: assignment.version,
                        };
                        let work = work
                            .lock()
                            .ok()
                            .and_then(|mut guard| guard.take())
                            .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
                        let now = clock.now().get();
                        work(connection, &reader, &authority, now).await
                    })
                },
            )
            .await
    }
    pub async fn list<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        filter: AttachmentListFilter,
        read_only: bool,
    ) -> Result<AttachmentReadHttpReply, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let filter = filter.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                FilesSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let filter = filter.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let reader = AttachmentReader::new(
                            current.user_id().as_str().to_owned(),
                            workspace.company_id.clone(),
                            workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            current.expires_at(),
                        )
                        .map_err(PgTransactionError::Business)?;
                        let authority = CurrentAttachmentAuthority {
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            department_id: workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            version: assignment.version,
                        };
                        let ports = PostgresAttachmentRead::new(authority);
                        let now = clock.now();
                        let data = list_attachment_sets(
                            connection,
                            &ports,
                            &reader,
                            &filter,
                            read_only,
                            now.get(),
                        )
                        .await?;
                        let data = serde_json::to_value(data)
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        Ok(AttachmentReadHttpReply {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn status<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        link_id: String,
    ) -> Result<AttachmentReadHttpReply, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let link_id = link_id.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                FilesSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let reader = AttachmentReader::new(
                            current.user_id().as_str().to_owned(),
                            workspace.company_id.clone(),
                            workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            current.expires_at(),
                        )
                        .map_err(PgTransactionError::Business)?;
                        let authority = CurrentAttachmentAuthority {
                            company_id: workspace.company_id.clone(),
                            branch_id: workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            department_id: workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            version: assignment.version,
                        };
                        let ports = PostgresAttachmentRead::new(authority);
                        let now = clock.now();
                        let data = attachment_link_status(
                            connection,
                            &ports,
                            &reader,
                            &link_id,
                            false,
                            now.get(),
                        )
                        .await?;
                        let data = serde_json::to_value(data)
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        Ok(AttachmentReadHttpReply {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    #[cfg(feature = "existing-business")]
    async fn bind_pms_record(
        &self,
        proof: DeviceProof,
        selection: erpx_identity_access_server::public::account_inbound_http::CapturedHoldingMutation,
        request: PmsRecordBindHttpRequest<'_>,
    ) -> Result<AttachmentReadHttpReply, PmsRecordBindHttpError> {
        use crate::field_attachment_link_routing::{BindSetRoute, NativeGenericBindOwner, inspect_bind_set_routing};
        use crate::generic_attachment_bind::{
            BindPmsRecord, BindReadyShared, GenericBindResult, PmsAttachmentPurchases,
            SharedGenericBindOutcome, bind_pms_record_in_unit, bind_ready_shared_generic_in_unit,
        };
        use erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement;
        use erpx_commercial_server::public::purchases::current_package_catalogue;
        use erpx_files_server::public::field_visit_bind::read_generic_bind_set;

        let holding = self.configuration.holding.clone();
        let clock = self.clock.clone();
        let id = request.set_id.to_owned();
        let key = request.command_key.to_owned();
        let expected = request.expected_version;
        let shared = request.shared;
        let project_bind = self.project_bind.clone();
        let synthesized_precondition =
            unique_request_header(request.headers, "x-erpx-legacy-bind-precondition")
                .map_err(|error| PmsRecordBindHttpError { error, message: None })?
                .map(str::to_owned);
        // Keep the authorized set's dynamic wire detail outside the business
        // error so returning the error still rolls back the entire owner unit.
        let required_message = Arc::new(std::sync::Mutex::new(None));
        let action_message = required_message.clone();
        self.authorizer.execute_with_sources_deferred(
            request.host,
            proof,
            move || selection.resolve(),
            WorkAuthorizationRequest {
                permission: if shared {
                    WorkPermissionRequirement::SelectedAssignment
                } else {
                    "pms.read".into()
                },
                module: None,
                destination: if shared { "files".into() } else { "pms".into() },
                api: true,
            },
            RecordBindSources { shared },
            move |c, current| {
                let (clock, holding, id, key) = (clock.clone(), holding.clone(), id.clone(), key.clone());
                let action_message = action_message.clone();
                let project_bind = project_bind.clone();
                let synthesized_precondition = synthesized_precondition.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding {
                        return Err(scope().into());
                    }
                    let company = &current.selection().workspace().company_id;
                    let mut native_owner = None;
                    if shared {
                        let route = inspect_bind_set_routing(c, company, &id).await?;
                        native_owner = route.native_generic_owner();
                        if native_owner.is_none() {
                            let name = match route.route() {
                                BindSetRoute::FinanceJournal => "financeJournal",
                                BindSetRoute::FinancePayment => {
                                    return Err(BusinessError::new(
                                        FailureKind::Unavailable,
                                        "NATIVE_SERVICE_PAYMENT_REQUIRED",
                                        "Bind this evidence through the current payment confirmation.",
                                    ).into());
                                }
                                BindSetRoute::Field => "field",
                                BindSetRoute::Project => {
                                    let unavailable = || BusinessError::new(
                                        FailureKind::Unavailable, "NATIVE_PROJECTS_UNAVAILABLE",
                                        "The native Projects service is unavailable.",
                                    );
                                    match synthesized_precondition.as_deref() {
                                        Some("context") => return Err(BusinessError::new(
                                            FailureKind::Conflict, "WORK_CONTEXT_CHANGED",
                                            "Your work role changed. Reload and review before retrying.",
                                        ).into()),
                                        Some(_) => return Err(BusinessError::new(
                                            FailureKind::Unavailable, "NATIVE_PROJECTS_UNAVAILABLE",
                                            "The native Projects reader is unavailable.",
                                        ).into()),
                                        None => {}
                                    }
                                    let (configured_company, catalogue) = project_bind.as_ref().ok_or_else(unavailable)?;
                                    if current.beta() && !erpx_identity_access_server::public::work_admission::beta_destination_allowed("projects", true) {
                                        return Err(BusinessError::new(
                                            FailureKind::Forbidden, "BETA_CAPABILITY_UNAVAILABLE",
                                            "This capability is not part of the public beta.",
                                        ).into());
                                    }
                                    if !current.modules().iter().any(|module| module == "projects") {
                                        return Err(BusinessError::new(
                                            FailureKind::Forbidden, "MODULE_UNAVAILABLE",
                                            "This module is unavailable for the current role.",
                                        ).into());
                                    }
                                    let response = crate::projects::ProjectsService::<C>::bind_project_attachment_in_unit(
                                        c, current, clock.as_ref(),
                                        crate::projects::BindProjectAttachmentInput {
                                            holding: &holding,
                                            company: configured_company,
                                            catalogue,
                                            set_id: &id,
                                            expected_version: expected,
                                            key: &key,
                                        },
                                    ).await.map_err(|error| -> Error { match error {
                                        PgTransactionError::Business(error) if error.kind == FailureKind::NotFound => BusinessError::new(
                                            FailureKind::NotFound, "NOT_FOUND", "Project not found in this scope.",
                                        ).into(),
                                        PgTransactionError::Business(error) if error.kind != FailureKind::Unavailable => error.into(),
                                        _ => unavailable().into(),
                                    }})?;
                                    route.require_current(c).await?;
                                    let result: GenericBindResult =
                                        serde_json::from_value(response.data).map_err(|_| unavailable())?;
                                    if result.set_id != id || expected.checked_add(1) != Some(result.version)
                                        || result.manifest.is_empty() || result.manifest.len() > 100
                                    {
                                        return Err(unavailable().into());
                                    }
                                    return Ok(AttachmentReadHttpReply {
                                        data: serde_json::json!({"kind": "applied", "result": result}),
                                        context: response.context,
                                    });
                                }
                                BindSetRoute::Generic => "generic",
                            };
                            return Ok(AttachmentReadHttpReply {
                                data: serde_json::json!({
                                    "kind": "retained",
                                    "route": name,
                                    "compatibilityAdapter": route.uses_compatibility_adapter(),
                                }),
                                context: context(current),
                            });
                        }
                    }
                    erpx_files_server::public::attachment_features::require_attachments_v2()?;
                    let missing = || BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Hotel file set not found.");
                    let set = read_generic_bind_set(c, company, &id).await.map_err(|error| match error {
                        PgTransactionError::Business(error) if !shared && error.code == "ATTACHMENT_SET_NOT_FOUND" => missing().into(),
                        other => other,
                    })?;
                    if !shared && !matches!(
                        set.data().target_type.as_str(),
                        "pms_task" | "pms_guest" | "pms_reservation" | "pms_stay" | "pms_lost_property"
                    ) {
                        return Err(missing().into());
                    }
                    let mode = if matches!(native_owner, Some(NativeGenericBindOwner::BrandPublication) | Some(NativeGenericBindOwner::GenericRecord)) {
                        erpx_commercial_server::public::purchases::PackageEnforcementMode::Disabled
                    } else {
                        pms_bind_purchase_mode()?
                    };
                    let catalogue = current_package_catalogue().map_err(|_| unavailable())?;
                    let purchases = PmsAttachmentPurchases { catalogue: &catalogue, mode };
                    let bind = if shared {
                        match bind_ready_shared_generic_in_unit(BindReadyShared {
                            connection: c,
                            current,
                            clock: clock.as_ref(),
                            identifiers: &mut PmsBindIdentifiers,
                            purchases,
                            set_id: &id,
                            key: &key,
                            expected,
                        }).await {
                            Ok(SharedGenericBindOutcome::Applied(result)) => Ok(result),
                            Ok(SharedGenericBindOutcome::Retained { .. }) => Err(BusinessError::new(
                                FailureKind::Conflict, "FILES_BIND_SET_ROUTE_CHANGED", "The attachment set routing source changed.",
                            ).into()),
                            Err(error) => Err(error),
                        }
                    } else {
                        bind_pms_record_in_unit(BindPmsRecord {
                            connection: c,
                            current,
                            clock: clock.as_ref(),
                            identifiers: &mut PmsBindIdentifiers,
                            purchases,
                            set_id: &id,
                            key: &key,
                            expected,
                        }).await
                    };
                    let result = bind.inspect_err(|error| {
                        if matches!(error, PgTransactionError::Business(failure) if failure.code == "ATTACHMENT_REQUIRED") {
                            let set = set.data();
                            *action_message.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(format!(
                                "At least {} {} file(s) are required.", set.required_count, set.purpose_key,
                            ));
                        }
                    })?;
                    Ok(AttachmentReadHttpReply {
                        data: if shared {
                            serde_json::json!({"kind": "applied", "result": result})
                        } else {
                            serde_json::to_value(result).map_err(|_| unavailable())?
                        },
                        context: context(current),
                    })
                })
            },
        ).await.map_err(|error| {
            let error = business(error);
            let message = if error.code == "ATTACHMENT_REQUIRED" {
                required_message.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
            } else {
                None
            };
            PmsRecordBindHttpError { error, message }
        })
    }

    #[cfg(feature = "existing-business")]
    async fn bind_bank_statement(
        &self,
        proof: DeviceProof,
        selection: erpx_identity_access_server::public::account_inbound_http::CapturedHoldingMutation,
        host: String,
        set_id: String,
        expected: i64,
        key: String,
    ) -> Result<AttachmentReadHttpReply, Error> {
        use erpx_files_server::public::attachment_create_set::attachment_policy;
        use erpx_files_server::public::field_visit_bind::read_generic_bind_set;
        use erpx_files_server::public::finance_attachment_command::{
            FinanceAttachmentActor, FinanceAttachmentCommand, bind_finance_attachment,
        };
        use erpx_platform_shared_server::public::CommandKey;

        let holding = self.configuration.holding.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                &host,
                proof,
                move || selection.resolve(),
                WorkAuthorizationRequest {
                    permission: "finance.write".into(),
                    module: None,
                    destination: "finance".into(),
                    api: true,
                },
                FilesSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    let set_id = set_id.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let now = clock.now().get();
                        require_selected_actor_current(connection, current, now).await?;
                        current.require_permission("finance.write")?;
                        erpx_files_server::public::attachment_features::require_attachments_v2()?;
                        erpx_files_server::public::attachment_features::require_attachment_uploads_not_frozen_binding()?;
                        let company = current.selection().workspace().company_id.clone();
                        let source = read_generic_bind_set(connection, &company, &set_id).await?;
                        let set = source.data().clone();
                        if !bank_statement_content_fence(
                            &set.target_type,
                            &set.purpose_key,
                            &set.component_kind,
                        ) {
                            return Err(not_found().into());
                        }
                        if set.expected_version != expected {
                            return Err(BusinessError::new(
                                FailureKind::Conflict,
                                "ATTACHMENT_SET_STALE",
                                "Create a record-document set for the current record version.",
                            )
                            .into());
                        }
                        let (link_ids, manifest) = if bank_statement_bind_replay(&set, &key) {
                            let manifest =
                                bank_statement_bound_manifest(&set).ok_or_else(bank_statement_bind_changed)?;
                            let link_ids: Vec<String> =
                                manifest.iter().map(|item| item.link_id.clone()).collect();
                            (link_ids, manifest)
                        } else if set.state == "draft" {
                            let policy = attachment_policy(
                                &set.target_type,
                                &set.purpose_key,
                                &set.component_kind,
                            )?;
                            let manifest = source.prepare(connection, policy.version).await?;
                            let link_ids: Vec<String> =
                                manifest.iter().map(|item| item.link_id.clone()).collect();
                            (link_ids, manifest)
                        } else {
                            return Err(BusinessError::new(
                                FailureKind::Conflict,
                                "ATTACHMENT_SET_LOCKED",
                                "A file set was already bound or closed.",
                            )
                            .into());
                        };
                        let dispatch = crate::generic_attachment_bind::dispatch_actor(current);
                        let catalogue: Vec<&str> = crate::generic_attachment_bind::permission_ids()
                            .iter()
                            .map(String::as_str)
                            .collect();
                        let actor = FinanceAttachmentActor {
                            user_id: dispatch.user_id.clone(),
                            assignment_id: dispatch.assignment_id.clone(),
                            company_id: dispatch.company_id.clone(),
                            role: dispatch.role.clone(),
                            scope_kind: dispatch.scope_kind.clone(),
                            permissions: catalogue
                                .iter()
                                .filter(|id| dispatch.permissions.iter().any(|value| value == *id))
                                .map(|id| (*id).to_owned())
                                .collect(),
                        };
                        let command_key = CommandKey::new(&key)?;
                        let finance = crate::finance_attachment_binding::FinanceVersionPort;
                        let bound = bind_finance_attachment(
                            connection,
                            &finance,
                            &FinanceAttachmentCommand {
                                actor: &actor,
                                command: &command_key,
                                company_id: company.as_str(),
                                target_type: &set.target_type,
                                target_id: &set.target_id,
                                expected_version: expected,
                                link_ids: &link_ids,
                                now,
                            },
                        )
                        .await?;
                        if bound.set_id != set.id
                            || bound.target_type != set.target_type
                            || bound.target_id != set.target_id
                            || expected.checked_add(1) != Some(bound.version)
                        {
                            return Err(bank_statement_bind_changed().into());
                        }
                        let result = crate::generic_attachment_bind::GenericBindResult {
                            set_id: set.id.clone(),
                            version: bound.version,
                            manifest,
                        };
                        let data = serde_json::to_value(&result).map_err(|_| unavailable())?;
                        Ok(AttachmentReadHttpReply {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn withdraw<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        link_id: String,
        reason: String,
        command_key: String,
    ) -> Result<AttachmentReadHttpReply, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let action_company = self.configuration.company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let request = input()?;
                    if request.company_id != company {
                        return Err(scope());
                    }
                    if !request.mutation {
                        return Err(scope());
                    }
                    Ok(request)
                },
                Self::write_access(),
                FilesSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let action_company = action_company.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    let reason = reason.clone();
                    let command_key = command_key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != action_company
                        {
                            return Err(scope().into());
                        }
                        withdraw_generic(
                            connection, current, &link_id, &reason, &command_key, clock.as_ref(),
                        )
                        .await
                    })
                },
            )
            .await
    }

    #[cfg(feature = "existing-business")]
    async fn withdraw_public(
        &self,
        args: WithdrawPublicArgs<'_>,
    ) -> Result<AttachmentReadHttpReply, Error> {
        use crate::field_attachment_link_routing::{WithdrawLinkRoute, inspect_withdraw_link_routing};
        use erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement;

        let WithdrawPublicArgs {
            host,
            proof,
            selection,
            request,
            owners,
            rendered,
            legacy_field,
        } = args;
        let holding = self.configuration.holding.clone();
        let company = selection.company_id.clone();
        let clock = self.clock.clone();
        let link_id = request.link_id.to_owned();
        let reason = request.reason.to_owned();
        let key = request.command_key.to_owned();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || Ok(selection),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::AnyOf(vec![
                        "records.write".into(),
                        "module.finance.read".into(),
                    ]),
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                WithdrawalSources(owners.clone()),
                move |connection, current| {
                    let (holding, company, clock, owners, link_id, key, reason) =
                        (holding.clone(), company.clone(), clock.clone(), owners.clone(),
                            link_id.clone(), key.clone(), reason.clone());
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        if legacy_field {
                            return owners.withdraw(connection, current, WithdrawLinkRoute::Field,
                                &link_id, &key, &reason).await;
                        }
                        let lineage = inspect_withdraw_link_routing(connection, &company, &link_id).await?;
                        lineage.require_current(connection).await?;
                        let mut reply = match lineage.route() {
                            WithdrawLinkRoute::Generic => {
                                if !owners.generic_company_allowed(&holding, &company) {
                                    return Err(not_found().into());
                                }
                                if !current.modules().iter().any(|module| module == "files") {
                                    return Err(BusinessError::new(
                                        FailureKind::Forbidden, "MODULE_UNAVAILABLE",
                                        "This module is unavailable for the current role.",
                                    ).into());
                                }
                                let mut reply = withdraw_generic(
                                    connection, current, &link_id, &reason, &key, clock.as_ref(),
                                ).await?;
                                reply.context = Value::Null;
                                reply
                            }
                            route => {
                                if !rendered {
                                    return Err(BusinessError::new(
                                        FailureKind::Conflict, "WORK_CONTEXT_CHANGED",
                                        "Your work role changed. Reload before withdrawing files.",
                                    ).into());
                                }
                                let mut reply = owners.withdraw(connection, current, route, &link_id, &key, &reason).await?;
                                if route == WithdrawLinkRoute::Field {
                                    reply.context = Value::Null;
                                }
                                reply
                            }
                        };
                        lineage.require_current(connection).await?;
                        erpx_work_projection_server::public::work_navigation_http::canonical_destination_links(&mut reply.data);
                        Ok(reply)
                    })
                },
            )
            .await
    }

    fn portal_cookie_token(headers: &HeaderMap) -> Result<String, BusinessError> {
        let raw = headers
            .get("cookie")
            .and_then(|value| value.to_str().ok())
            .ok_or_else(portal_session_required)?;
        raw.split(';')
            .filter_map(|part| part.trim().split_once('='))
            .find(|(name, _)| *name == "__Host-erpx-product")
            .map(|(_, value)| value.to_owned())
            .filter(|value| !value.is_empty())
            .ok_or_else(portal_session_required)
    }

    /// Support-path cookie rule (D1): exactly one `__Host-erpx-product`
    /// cookie across all Cookie headers, mirroring
    /// `support_workspace::portal_customer`. Duplicates fail closed instead
    /// of first-cookie-wins.
    fn portal_cookie_token_exact(headers: &HeaderMap) -> Result<String, BusinessError> {
        let mut tokens = headers
            .get_all("cookie")
            .iter()
            .filter_map(|header| header.to_str().ok())
            .flat_map(|cookie| cookie.split(';'))
            .filter_map(|part| part.trim().split_once('='))
            .filter_map(|(name, value)| (name == "__Host-erpx-product").then_some(value));
        let token = tokens
            .next()
            .filter(|token| !token.is_empty())
            .ok_or_else(portal_session_required)?;
        if tokens.next().is_some() {
            return Err(portal_session_required());
        }
        Ok(token.to_owned())
    }

    /// Withdraw one staged external-customer file through the verified portal
    /// product session. The session, the exact customer binding and the Files
    /// link commit in one serializable Holding transaction; a missing native
    /// portal runtime or a changed binding fails closed.
    #[cfg(feature = "existing-business")]
    pub async fn portal_withdraw(
        &self,
        host: &str,
        headers: &HeaderMap,
        link_id: String,
        reason: String,
        command_key: String,
    ) -> Result<AttachmentReadHttpReply, Error> {
        let portal = self
            .portal
            .as_ref()
            .ok_or_else(|| PgTransactionError::Business(portal_unavailable()))?;
        let token = Self::portal_cookie_token(headers)?;
        let normalized = normalize_withdrawal(&reason, &command_key)?;
        let now = self.clock.now().get();
        let environment = portal.environment.clone();
        let holding_id = self.configuration.holding().as_str().to_owned();
        let holding_slug = self.configuration.holding_slug().to_owned();
        let audience = portal.audience(host).map(str::to_owned);
        let request = PortalCustomerRequest {
            token: &token,
            audience: audience.as_deref(),
            environment: &environment,
            holding_id: &holding_id,
            holding_slug: &holding_slug,
        };
        let mut control = portal
            .control
            .raw()
            .acquire()
            .await
            .map_err(|_| PgTransactionError::Business(portal_unavailable()))?;
        let mut holding = portal
            .holding
            .raw()
            .acquire()
            .await
            .map_err(|_| PgTransactionError::Business(portal_unavailable()))?;
        let (proof, expires_at) = {
            let mut verifier = PortalSessionVerifierImpl {
                connection: &mut control,
                expires_at: 0,
            };
            let mut enrollment = PgPortalEnrollment::new(&mut holding);
            let proof = resolve_portal_customer(&mut verifier, &mut enrollment, &request, now)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => portal_unavailable(),
                })?;
            (proof, verifier.expires_at)
        };
        drop(holding);
        drop(control);
        if expires_at <= now || proof.holding_id.as_deref() != Some(holding_id.as_str()) {
            return Err(PgTransactionError::Business(portal_session_required()));
        }
        let user_id = proof.user_id;
        let email = proof.email;
        let normalized_reason = normalized.reason;
        let normalized_key = normalized.command_key;
        let control = portal.control.clone();
        let clock = self.clock.clone();
        let token = token.clone();
        let environment = environment.clone();
        PgUnitOfWork::new(portal.holding.clone())
            .run(TransactionOptions::default(), move |connection| {
                let user_id = user_id.clone();
                let email = email.clone();
                let link_id = link_id.clone();
                let normalized_reason = normalized_reason.clone();
                let normalized_key = normalized_key.clone();
                let control = control.clone();
                let clock = clock.clone();
                let token = token.clone();
                let audience = audience.clone();
                let environment = environment.clone();
                Box::pin(async move {
                    // The portal binding owns the Company of this Holding unit.
                    // Read it from the exact link/set row instead of the static
                    // Files configuration so a Holding with several Companies
                    // (and the development fixture) resolves the same owner row
                    // the customer session was enrolled against.
                    let scope: Option<(String, String)> = sqlx::query_as(
                        "SELECT s.target_id,s.company_id FROM attachment_links l \
                             JOIN attachment_sets s ON s.id=l.set_id \
                             WHERE l.id=$1 AND s.target_type='customer_access_binding'",
                    )
                    .bind(&link_id)
                    .fetch_optional(&mut *connection)
                    .await?;
                    let (binding, company) =
                        scope.ok_or_else(|| PgTransactionError::Business(portal_missing()))?;
                    let company =
                        CompanyId::new(company).map_err(PgTransactionError::Business)?;
                    let authority = PortalWithdrawAuthority {
                        company_id: company.as_str(),
                        user_id: &user_id,
                        email: &email,
                        now,
                    };
                    withdraw_attachment(
                        connection,
                        &authority,
                        WithdrawAttachmentRequest {
                            actor_id: &user_id,
                            company_id: company.as_str(),
                            link_id: &link_id,
                            reason: &normalized_reason,
                            command_key: &normalized_key,
                            now,
                        },
                    )
                    .await?;
                    let reader =
                        AttachmentReader::new(user_id.clone(), company.clone(), None, None, expires_at)
                            .map_err(PgTransactionError::Business)?;
                    let ports = PostgresAttachmentRead::new(PortalAttachmentReadAuthority {
                        company_id: company,
                        binding_id: binding,
                    });
                    let view =
                        attachment_link_status(connection, &ports, &reader, &link_id, false, now)
                            .await?;
                    // The status projection writes its access audit through the
                    // Holding unit. Force every deferred owner effect now, then
                    // re-verify the portal session with a fresh clock reading so
                    // an expiry raised by that audit rolls the whole withdrawal
                    // back instead of committing a stale receipt.
                    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                        .execute(&mut *connection)
                        .await?;
                    let checked_at = clock.now().get();
                    let mut control = control
                        .raw()
                        .acquire()
                        .await
                        .map_err(|_| PgTransactionError::Business(portal_unavailable()))?;
                    let proof = verify_portal_token(
                        &mut control,
                        &token,
                        audience.as_deref(),
                        &environment,
                        checked_at,
                    )
                    .await?;
                    let current = proof.ok_or_else(|| {
                        PgTransactionError::Business(portal_session_revoked())
                    })?;
                    if current.expires_at <= checked_at
                        || !current.email_verified
                        || current.user_id != user_id
                    {
                        return Err(PgTransactionError::Business(portal_session_revoked()));
                    }
                    let data = serde_json::to_value(view)
                        .map_err(|_| PgTransactionError::Business(portal_unavailable()))?;
                    Ok(AttachmentReadHttpReply {
                        data,
                        context: Value::Object(Default::default()),
                    })
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => PgTransactionError::Business(error),
                PgTransactionError::Persistence(_) => {
                    PgTransactionError::Business(portal_unavailable())
                }
            })
    }
}

#[cfg(feature = "existing-business")]
impl<C: Clock + Send + Sync + 'static> FilesService<C> {
    /// Read one sanitized customer preview through the verified portal
    /// product session, reusing the by-link machinery of the staff ticket
    /// reader (`read_link` + verified preview bytes + witness re-reads) with
    /// the customer authority substituted: approved binding for the exact
    /// ticket, `customer_shareable` purpose only, preview variant only, one
    /// allowed-access audit row, and the TS final guard (binding, binding
    /// image, preview witness, access image, session) before commit. Every
    /// failure rolls the unit back: unlike the staff readers there is no
    /// committed denial audit on this wire.
    pub async fn portal_support_ticket_preview(
        &self,
        host: &str,
        headers: &HeaderMap,
        binding_id: String,
        link_id: String,
    ) -> Result<AttachmentContentHttpReply, Error> {
        let portal = self
            .portal
            .as_ref()
            .ok_or_else(|| PgTransactionError::Business(portal_unavailable()))?;
        let config = self
            .customer_ticket_preview
            .clone()
            .ok_or_else(|| PgTransactionError::Business(portal_unavailable()))?;
        let token = Self::portal_cookie_token_exact(headers)?;
        let now = self.clock.now().get();
        let environment = portal.environment.clone();
        let holding_id = self.configuration.holding().as_str().to_owned();
        let holding_slug = self.configuration.holding_slug().to_owned();
        // D1 (N281 recommendation, support-path verifier): audience is
        // always the request Host, never the product map (which is
        // `None` on the holding host). The end-of-unit
        // `verify_portal_token` re-check below is retained, covering
        // the TS snapshot compare the support path lacks.
        let audience = Some(host.to_owned());
        let request = PortalCustomerRequest {
            token: &token,
            audience: audience.as_deref(),
            environment: &environment,
            holding_id: &holding_id,
            holding_slug: &holding_slug,
        };
        let mut control = portal
            .control
            .raw()
            .acquire()
            .await
            .map_err(|_| PgTransactionError::Business(portal_unavailable()))?;
        let mut holding = portal
            .holding
            .raw()
            .acquire()
            .await
            .map_err(|_| PgTransactionError::Business(portal_unavailable()))?;
        let (proof, expires_at) = {
            let mut verifier = PortalSessionVerifierImpl {
                connection: &mut control,
                expires_at: 0,
            };
            let mut enrollment = PgPortalEnrollment::new(&mut holding);
            let proof = resolve_portal_customer(&mut verifier, &mut enrollment, &request, now)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => portal_unavailable(),
                })?;
            (proof, verifier.expires_at)
        };
        drop(holding);
        drop(control);
        if expires_at <= now || proof.holding_id.as_deref() != Some(holding_id.as_str()) {
            return Err(PgTransactionError::Business(portal_session_required()));
        }
        let customer = PortalCustomer {
            user_id: proof.user_id,
            email: proof.email,
            holding_id: proof.holding_id,
        };
        let control_pool = portal.control.clone();
        let clock = self.clock.clone();
        let token = token.clone();
        let environment = environment.clone();
        PgUnitOfWork::new(portal.holding.clone())
            .run(TransactionOptions::default(), move |connection| {
                let customer = customer.clone();
                let binding_id = binding_id.clone();
                let link_id = link_id.clone();
                let config = config.clone();
                let control = control_pool.clone();
                let clock = clock.clone();
                let token = token.clone();
                let environment = environment.clone();
                let audience = audience.clone();
                Box::pin(async move {
                    if !portal_installed(&mut *connection).await? {
                        return Err(customer_preview_not_installed().into());
                    }
                    {
                        let mut portal =
                            PgTicketPortal::new(&mut *connection, "{}", clock.now().get());
                        portal.lock_sources().await?;
                    }
                    crate::support_ticket_attachment_sources::lock_support_ticket_attachment_sources(
                        connection,
                        config.scheduled_release,
                    )
                    .await?;
                    let binding = {
                        let mut portal =
                            PgTicketPortal::new(&mut *connection, "{}", clock.now().get());
                        portal.customer_binding(&customer, &binding_id).await?
                    };
                    let company = CompanyId::new(binding.company_id.clone())?;
                    let link_record = RecordId::new(link_id.clone())?;
                    let before_image = binding_image(connection, std::slice::from_ref(&binding_id)).await?;
                    let witness = read_private_attachment_source(connection, &company, &link_record)
                        .await?
                        .filter(|witness| {
                            witness.target_type == "support_ticket"
                                && witness.target_id == binding.ticket_id
                                && witness.purpose_key == "customer_shareable"
                        })
                        .ok_or_else(customer_preview_file_not_found)?;
                    crate::support_ticket_attachment_sources::lock_support_ticket_attachment_company_grants(
                        connection, &company,
                    )
                    .await?;
                    let source = crate::supplier_bill_attachment_content::read_link(
                        connection,
                        &company,
                        &link_id,
                        "support_ticket",
                    )
                    .await?
                    .filter(|source| {
                        crate::supplier_bill_attachment_content::customer_preview_eligible(source)
                    })
                    .ok_or_else(customer_preview_file_not_found)?;
                    let reply =
                        crate::supplier_bill_attachment_content::read_customer_preview_bytes(
                            config.store.as_deref(),
                            &source,
                        )
                        .await?;
                    let attachment_id = source
                        .attachment_id
                        .clone()
                        .ok_or_else(customer_preview_file_not_found)?;
                    let event_id = format!("support-portal-file-{}", uuid::Uuid::new_v4());
                    sqlx::query(
                        "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,variant,outcome,created_at) VALUES($1,$2,$3,$4,$5,'preview','allowed',$6)",
                    )
                    .bind(&event_id)
                    .bind(company.as_str())
                    .bind(&attachment_id)
                    .bind(&link_id)
                    .bind(&customer.user_id)
                    .bind(clock.now().get())
                    .execute(&mut *connection)
                    .await?;
                    let event_image: Option<String> = sqlx::query_scalar(
                        "SELECT to_jsonb(event)::text FROM attachment_access_events event WHERE id=$1",
                    )
                    .bind(&event_id)
                    .fetch_optional(&mut *connection)
                    .await?;
                    {
                        let mut portal =
                            PgTicketPortal::new(&mut *connection, "{}", clock.now().get());
                        portal.customer_binding(&customer, &binding_id).await?;
                    }
                    if binding_image(connection, &[binding_id]).await? != before_image {
                        return Err(customer_preview_changed().into());
                    }
                    let witness_after =
                        read_private_attachment_source(connection, &company, &link_record).await?;
                    let source_after = crate::supplier_bill_attachment_content::read_link(
                        connection,
                        &company,
                        &link_id,
                        "support_ticket",
                    )
                    .await?;
                    let source_still = matches!(
                        &source_after,
                        Some(after)
                            if crate::supplier_bill_attachment_content::customer_preview_eligible(after)
                                && after.attachment_id.as_deref() == Some(attachment_id.as_str())
                    );
                    if witness_after.as_ref() != Some(&witness) || !source_still {
                        return Err(customer_preview_changed().into());
                    }
                    let event_after: Option<String> = sqlx::query_scalar(
                        "SELECT to_jsonb(event)::text FROM attachment_access_events event WHERE id=$1",
                    )
                    .bind(&event_id)
                    .fetch_optional(&mut *connection)
                    .await?;
                    if event_image.is_none() || event_after != event_image {
                        return Err(customer_preview_changed().into());
                    }
                    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                        .execute(&mut *connection)
                        .await?;
                    let checked_at = clock.now().get();
                    let mut control = control
                        .raw()
                        .acquire()
                        .await
                        .map_err(|_| PgTransactionError::Business(portal_unavailable()))?;
                    let proof = verify_portal_token(
                        &mut control,
                        &token,
                        audience.as_deref(),
                        &environment,
                        checked_at,
                    )
                    .await?;
                    let current = proof.ok_or_else(portal_session_revoked)?;
                    if current.expires_at <= checked_at
                        || !current.email_verified
                        || current.user_id != customer.user_id
                    {
                        return Err(portal_session_revoked().into());
                    }
                    Ok(reply)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => PgTransactionError::Business(error),
                PgTransactionError::Persistence(_) => {
                    PgTransactionError::Business(portal_unavailable())
                }
            })
    }

    pub async fn portal_evidence_download(
        &self,
        host: &str,
        headers: &HeaderMap,
        link_id: String,
    ) -> Result<AttachmentContentHttpReply, Error> {
        let portal = self
            .portal
            .as_ref()
            .ok_or_else(|| PgTransactionError::Business(portal_unavailable()))?;
        let config = self
            .customer_ticket_preview
            .clone()
            .ok_or_else(|| PgTransactionError::Business(portal_unavailable()))?;
        let token = Self::portal_cookie_token_exact(headers)?;
        let now = self.clock.now().get();
        let environment = portal.environment.clone();
        let holding_id = self.configuration.holding().as_str().to_owned();
        let holding_slug = self.configuration.holding_slug().to_owned();
        let audience = Some(host.to_owned());
        let request = PortalCustomerRequest {
            token: &token,
            audience: audience.as_deref(),
            environment: &environment,
            holding_id: &holding_id,
            holding_slug: &holding_slug,
        };
        let mut control = portal
            .control
            .raw()
            .acquire()
            .await
            .map_err(|_| PgTransactionError::Business(portal_unavailable()))?;
        let mut holding = portal
            .holding
            .raw()
            .acquire()
            .await
            .map_err(|_| PgTransactionError::Business(portal_unavailable()))?;
        let (proof, expires_at) = {
            let mut verifier = PortalSessionVerifierImpl {
                connection: &mut control,
                expires_at: 0,
            };
            let mut enrollment = PgPortalEnrollment::new(&mut holding);
            let proof = resolve_portal_customer(&mut verifier, &mut enrollment, &request, now)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => portal_unavailable(),
                })?;
            (proof, verifier.expires_at)
        };
        drop(holding);
        drop(control);
        if expires_at <= now || proof.holding_id.as_deref() != Some(holding_id.as_str()) {
            return Err(PgTransactionError::Business(portal_session_required()));
        }
        let customer = PortalCustomer {
            user_id: proof.user_id,
            email: proof.email,
            holding_id: proof.holding_id,
        };
        let control_pool = portal.control.clone();
        let clock = self.clock.clone();
        let token = token.clone();
        let environment = environment.clone();
        PgUnitOfWork::new(portal.holding.clone())
            .run(TransactionOptions::default(), move |connection| {
                let customer = customer.clone();
                let link_id = link_id.clone();
                let config = config.clone();
                let control = control_pool.clone();
                let clock = clock.clone();
                let token = token.clone();
                let environment = environment.clone();
                let audience = audience.clone();
                Box::pin(async move {
                    if !portal_installed(&mut *connection).await? {
                        return Err(portal_unavailable().into());
                    }
                    {
                        let mut portal =
                            PgTicketPortal::new(&mut *connection, "{}", clock.now().get());
                        portal.lock_sources().await?;
                    }
                    let scope: Option<(String, String)> = sqlx::query_as(
                        "SELECT s.target_id,s.company_id FROM attachment_links l \
                             JOIN attachment_sets s ON s.id=l.set_id \
                             WHERE l.id=$1 AND s.target_type='customer_access_binding' \
                             AND s.purpose_key='customer_support_evidence' \
                             AND s.component_kind='action'",
                    )
                    .bind(&link_id)
                    .fetch_optional(&mut *connection)
                    .await?;
                    let (binding_id, _) =
                        scope.ok_or_else(|| PgTransactionError::Business(portal_missing()))?;
                    let binding = {
                        let mut portal =
                            PgTicketPortal::new(&mut *connection, "{}", clock.now().get());
                        portal.customer_binding(&customer, &binding_id).await?
                    };
                    let company = CompanyId::new(binding.company_id.clone())?;
                    let link_record = RecordId::new(link_id.clone())?;
                    let before_image = binding_image(connection, std::slice::from_ref(&binding_id)).await?;
                    let witness = read_private_attachment_source(connection, &company, &link_record)
                        .await?
                        .filter(|witness| {
                            witness.target_type == "customer_access_binding"
                                && witness.target_id == binding_id
                                && witness.purpose_key == "customer_support_evidence"
                                && witness.component_kind == "action"
                        })
                        .ok_or_else(|| PgTransactionError::Business(portal_missing()))?;
                    let source = crate::supplier_bill_attachment_content::read_link(
                        connection,
                        &company,
                        &link_id,
                        "customer_access_binding",
                    )
                    .await?
                    .filter(|source| {
                        crate::supplier_bill_attachment_content::customer_evidence_original_eligible(
                            source,
                            &customer.user_id,
                        )
                    })
                    .ok_or_else(|| PgTransactionError::Business(portal_missing()))?;
                    let reply = crate::supplier_bill_attachment_content::read_bytes(
                        config.store.as_deref(),
                        &source,
                        ContentVariant::Original,
                    )
                    .await?;
                    let attachment_id = source
                        .attachment_id
                        .clone()
                        .ok_or_else(|| PgTransactionError::Business(portal_missing()))?;
                    let event_id = format!("support-portal-file-{}", uuid::Uuid::new_v4());
                    sqlx::query(
                        "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,variant,outcome,created_at) VALUES($1,$2,$3,$4,$5,'original','allowed',$6)",
                    )
                    .bind(&event_id)
                    .bind(company.as_str())
                    .bind(&attachment_id)
                    .bind(&link_id)
                    .bind(&customer.user_id)
                    .bind(clock.now().get())
                    .execute(&mut *connection)
                    .await?;
                    let event_image: Option<String> = sqlx::query_scalar(
                        "SELECT to_jsonb(event)::text FROM attachment_access_events event WHERE id=$1",
                    )
                    .bind(&event_id)
                    .fetch_optional(&mut *connection)
                    .await?;
                    {
                        let mut portal =
                            PgTicketPortal::new(&mut *connection, "{}", clock.now().get());
                        portal.customer_binding(&customer, &binding_id).await?;
                    }
                    if binding_image(connection, &[binding_id.clone()]).await? != before_image {
                        return Err(portal_changed().into());
                    }
                    let witness_after =
                        read_private_attachment_source(connection, &company, &link_record).await?;
                    let source_after = crate::supplier_bill_attachment_content::read_link(
                        connection,
                        &company,
                        &link_id,
                        "customer_access_binding",
                    )
                    .await?;
                    let source_still = matches!(
                        &source_after,
                        Some(after)
                            if crate::supplier_bill_attachment_content::customer_evidence_original_eligible(
                                after,
                                &customer.user_id,
                            )
                                && after.attachment_id.as_deref()
                                    == Some(attachment_id.as_str())
                    );
                    if witness_after.as_ref() != Some(&witness) || !source_still {
                        return Err(portal_changed().into());
                    }
                    let event_after: Option<String> = sqlx::query_scalar(
                        "SELECT to_jsonb(event)::text FROM attachment_access_events event WHERE id=$1",
                    )
                    .bind(&event_id)
                    .fetch_optional(&mut *connection)
                    .await?;
                    if event_image.is_none() || event_after != event_image {
                        return Err(portal_changed().into());
                    }
                    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                        .execute(&mut *connection)
                        .await?;
                    let checked_at = clock.now().get();
                    let mut control = control
                        .raw()
                        .acquire()
                        .await
                        .map_err(|_| PgTransactionError::Business(portal_unavailable()))?;
                    let proof = verify_portal_token(
                        &mut control,
                        &token,
                        audience.as_deref(),
                        &environment,
                        checked_at,
                    )
                    .await?;
                    let current = proof.ok_or_else(portal_session_revoked)?;
                    if current.expires_at <= checked_at
                        || !current.email_verified
                        || current.user_id != customer.user_id
                    {
                        return Err(portal_session_revoked().into());
                    }
                    Ok(reply)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => PgTransactionError::Business(error),
                PgTransactionError::Persistence(_) => {
                    PgTransactionError::Business(portal_unavailable())
                }
            })
    }
}

/// Native Account sessions store the SHA-256 digest of the opaque cookie token;
/// legacy Account sessions keep the raw token namespace. Verify the native
/// digest first, then fall back to the retained legacy shape.
#[cfg(feature = "existing-business")]
async fn verify_portal_token(
    connection: &mut sqlx::PgConnection,
    token: &str,
    audience: Option<&str>,
    environment: &str,
    now: i64,
) -> Result<Option<PortalSessionProof>, PgTransactionError<BusinessError>> {
    if let Ok(secret) = OpaqueSecret::new(token.to_owned()) {
        let digest = SystemAuthenticationSecrets.digest(SecretPurpose::Session, &secret);
        let read = PortalSessionReadRequest {
            token: digest.as_str(),
            audience,
            environment,
        };
        let proof = verify_portal_session(&mut *connection, &read, now).await?;
        if proof.is_some() {
            return Ok(proof);
        }
    }
    let read = PortalSessionReadRequest {
        token,
        audience,
        environment,
    };
    verify_portal_session(&mut *connection, &read, now).await
}

#[cfg(feature = "existing-business")]
fn portal_session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "CUSTOMER_PORTAL_SESSION_REQUIRED",
        "Sign in to the customer portal.",
    )
}

#[cfg(feature = "existing-business")]
fn portal_session_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_REVOKED",
        "Sign in again to open this private document.",
    )
}

#[cfg(feature = "existing-business")]
fn portal_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_PORTAL_FILES_UNAVAILABLE",
        "The customer portal file service is unavailable.",
    )
}

#[cfg(feature = "existing-business")]
fn portal_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_LINK_NOT_FOUND",
        "File link not found.",
    )
}

#[cfg(feature = "existing-business")]
fn portal_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CUSTOMER_PORTAL_ATTACHMENT_FORBIDDEN",
        "This customer file cannot be changed by the current sign-in.",
    )
}

#[cfg(feature = "existing-business")]
fn customer_preview_file_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "SUPPORT_PORTAL_FILE_NOT_FOUND",
        "This sanitized Support preview is unavailable.",
    )
}

#[cfg(feature = "existing-business")]
fn customer_preview_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "SUPPORT_PORTAL_SOURCE_CHANGED",
        "The original ticket, verified customer access or public response changed before completion.",
    )
}

#[cfg(feature = "existing-business")]
fn customer_preview_not_installed() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPORT_PORTAL_NOT_INSTALLED",
        "Support Portal storage is not installed.",
    )
}

#[cfg(feature = "existing-business")]
fn portal_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CUSTOMER_PORTAL_ATTACHMENT_CHANGED",
        "The original customer document or file authority changed.",
    )
}

/// The session verifier proves the opaque product session with the Control
/// Authority and retains its exact expiry for the Holding reader.
#[cfg(feature = "existing-business")]
struct PortalSessionVerifierImpl<'c> {
    connection: &'c mut PgConnection,
    expires_at: i64,
}

#[cfg(feature = "existing-business")]
impl PortalSessionVerifier for PortalSessionVerifierImpl<'_> {
    type Error = PgTransactionError<BusinessError>;

    fn verify_session<'a>(
        &'a mut self,
        request: &'a PortalCustomerRequest<'_>,
        now: i64,
    ) -> PortalSessionFuture<'a, Option<PortalSessionEvidence>, Self::Error> {
        Box::pin(async move {
            let proof = verify_portal_token(
                &mut *self.connection,
                request.token,
                request.audience,
                request.environment,
                now,
            )
            .await?;
            if let Some(proof) = &proof {
                self.expires_at = proof.expires_at;
            }
            Ok(proof.map(|proof| PortalSessionEvidence {
                session_id: proof.session_id,
                user_id: proof.user_id,
                email: proof.email,
                email_verified: proof.email_verified,
                authenticated_at: proof.authenticated_at,
                expires_at: proof.expires_at,
            }))
        })
    }
}

/// External-customer authority for one Files draft. The Customer Authority
/// binding must still be approved, unexpired and owned by the verified session
/// identity, and the link must still belong to that exact binding.
#[cfg(feature = "existing-business")]
struct PortalWithdrawAuthority<'a> {
    company_id: &'a str,
    user_id: &'a str,
    email: &'a str,
    now: i64,
}

#[cfg(feature = "existing-business")]
impl PortalWithdrawAuthority<'_> {
    fn current<'b>(
        &'b self,
        connection: &'b mut PgConnection,
        target: &'b WithdrawTarget<'b>,
    ) -> PgWorkFuture<'b, (), BusinessError> {
        Box::pin(async move {
            if target.company_id != self.company_id
                || target.target_type != "customer_access_binding"
            {
                return Err(portal_missing().into());
            }
            if target.created_by != self.user_id {
                return Err(portal_forbidden().into());
            }
            let current: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM customer_access_bindings binding \
                 JOIN customer_access_identities identity ON identity.binding_id=binding.id \
                 WHERE binding.id=$1 AND binding.company_id=$2 AND binding.status='approved' \
                 AND binding.expires_at>$3 AND identity.user_id=$4 AND identity.email=$5 \
                 AND binding.email=$5)",
            )
            .bind(target.target_id)
            .bind(self.company_id)
            .bind(self.now)
            .bind(self.user_id)
            .bind(self.email)
            .fetch_one(&mut *connection)
            .await?;
            if !current {
                return Err(portal_changed().into());
            }
            Ok(())
        })
    }
}

#[cfg(feature = "existing-business")]
impl AttachmentWithdrawAuthority for PortalWithdrawAuthority<'_> {
    fn authorize_withdraw<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        target: &'c WithdrawTarget<'c>,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        self.current(connection, target)
    }

    fn revalidate_withdraw<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        target: &'c WithdrawTarget<'c>,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        self.current(connection, target)
    }
}

/// The portal status read is confined to the exact customer binding that owned
/// the withdrawn link. Staff branch/department scope never applies.
#[cfg(feature = "existing-business")]
struct PortalAttachmentReadAuthority {
    company_id: CompanyId,
    binding_id: String,
}

#[cfg(feature = "existing-business")]
impl AttachmentTargetAuthority for PortalAttachmentReadAuthority {
    fn authorize_read<'a>(
        &'a self,
        _: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        Box::pin(async move {
            if reader.company_id() != &self.company_id
                || target.target_type != "customer_access_binding"
                || target.target_id != self.binding_id.as_str()
            {
                return Err(portal_missing().into());
            }
            AttachmentTargetScope::new(self.company_id.clone(), None, None, 1).map_err(Into::into)
        })
    }
}

#[cfg(feature = "existing-business")]
fn generic_link_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_LINK_NOT_FOUND",
        "File link not found.",
    )
}

/// The generic reader serves only the Files descriptor targets: the
/// `records.read` class of `withdraw_owner_access`, minus every target with
/// a specialized native owner (the shared content readers, the Field and
/// Finance namespaced readers, Legal, Portal and the employee-evidence
/// readers). Unknown specialized prefixes stay fail-closed.
#[cfg(feature = "existing-business")]
fn generic_content_target(target_type: &str) -> bool {
    if withdraw_owner_access(target_type) != WithdrawOwnerAccess::RecordsRead {
        return false;
    }
    !target_type.starts_with("finance_")
        && !matches!(
            target_type,
            "supplier_bill"
                | "support_incident"
                | "support_ticket"
                | "project"
                | "field_service_visit"
                | "invoice_payment"
                | "employee_request"
                | "expense_claim"
                | "leave_request"
                | "expense_payment"
                | "talent_candidate"
                | "talent_offer"
                | "stock_count"
                | "inventory_stock_count"
                | "stock_transfer"
                | "inventory_transfer"
                | "inventory_transit"
                | "landed_cost"
                | "inventory_lot"
        )
}

/// Generic owner authority for the Files content use cases. The routing
/// fence runs per candidate link, so canonical attachment reads fence every
/// resolved link exactly like the by-link read.
#[cfg(feature = "existing-business")]
struct GenericContentAuthority<'a> {
    current: &'a AuthorizedWorkContext,
    company: CompanyId,
}

#[cfg(feature = "existing-business")]
impl AttachmentContentAuthority for GenericContentAuthority<'_> {
    fn authorize<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        facts: &'a ContentFacts,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if !generic_content_target(&facts.target_type) {
                return Err(PgTransactionError::Business(generic_link_not_found()));
            }
            let routing = crate::field_attachment_link_routing::inspect_withdraw_link_routing(
                connection,
                &self.company,
                &facts.link_id,
            )
            .await?;
            if routing.route() != crate::field_attachment_link_routing::WithdrawLinkRoute::Generic {
                return Err(PgTransactionError::Business(generic_link_not_found()));
            }
            self.current
                .require_permission("records.read")
                .map_err(|_| PgTransactionError::Business(owner_denied()))
        })
    }
}

#[cfg(feature = "existing-business")]
const BANK_STATEMENT_TARGET: &str = "finance_bank_statement";

#[cfg(feature = "existing-business")]
fn bank_statement_content_fence(
    target_type: &str,
    purpose_key: &str,
    component_kind: &str,
) -> bool {
    target_type == BANK_STATEMENT_TARGET
        && purpose_key == "bank_statement"
        && component_kind == "record"
}

#[cfg(feature = "existing-business")]
fn bank_statement_permission_and_record_denial(
    finance_read: bool,
    module_finance_read: bool,
    exists_in_company: Option<bool>,
) -> Option<BusinessError> {
    if !finance_read || !module_finance_read {
        Some(owner_denied())
    } else if exists_in_company == Some(false) {
        Some(owner_missing())
    } else {
        None
    }
}

#[cfg(feature = "existing-business")]
fn bank_statement_expected_attachment_denial(
    actual_attachment_id: Option<&str>,
    expected_attachment_id: &str,
) -> Option<BusinessError> {
    (actual_attachment_id != Some(expected_attachment_id)).then(attachment_read_changed)
}

#[cfg(feature = "existing-business")]
fn bank_statement_revoked_actor_denial() -> BusinessError {
    attachment_read_changed()
}

#[cfg(feature = "existing-business")]
use erpx_files_server::public::field_visit_bind::{FieldBindManifestItem, FieldBindSet};

#[cfg(feature = "existing-business")]
fn bank_statement_bind_replay(set: &FieldBindSet, key: &str) -> bool {
    set.state == "bound" && set.bound_command_id.as_deref() == Some(key)
}

#[cfg(feature = "existing-business")]
fn bank_statement_bound_manifest(set: &FieldBindSet) -> Option<Vec<FieldBindManifestItem>> {
    if !bank_statement_content_fence(&set.target_type, &set.purpose_key, &set.component_kind) {
        return None;
    }
    let manifest: Option<Vec<FieldBindManifestItem>> = set
        .links
        .iter()
        .filter(|link| link.state == "bound")
        .map(|link| {
            Some(FieldBindManifestItem {
                link_id: link.id.clone(),
                source_id: link.source_id.clone()?,
                purpose_key: set.purpose_key.clone(),
                checksum_sha256: link.checksum.clone()?,
                media_type: link.media_type.clone()?,
                bytes: link.bytes?,
            })
        })
        .collect();
    match manifest {
        Some(items) if !items.is_empty() => Some(items),
        _ => None,
    }
}

#[cfg(feature = "existing-business")]
fn bank_statement_bind_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_BINDING_CHANGED",
        "The Finance attachment set changed. Reload the files and try again.",
    )
}

#[cfg(feature = "existing-business")]
struct BankStatementContentAuthority<'a> {
    current: &'a AuthorizedWorkContext,
    company: CompanyId,
}

#[cfg(feature = "existing-business")]
impl AttachmentContentAuthority for BankStatementContentAuthority<'_> {
    fn authorize<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        facts: &'a ContentFacts,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if !bank_statement_content_fence(
                &facts.target_type,
                facts.purpose_key.as_deref().unwrap_or_default(),
                facts.component_kind.as_deref().unwrap_or_default(),
            ) || facts.target_id.is_empty()
                || facts.target_id.chars().count() > 400
            {
                return Err(PgTransactionError::Business(generic_link_not_found()));
            }
            let routing = crate::field_attachment_link_routing::inspect_withdraw_link_routing(
                connection,
                &self.company,
                &facts.link_id,
            )
            .await?;
            if routing.route() != crate::field_attachment_link_routing::WithdrawLinkRoute::Generic {
                return Err(PgTransactionError::Business(generic_link_not_found()));
            }
            let finance_read = self.current.require_permission("finance.read").is_ok();
            let module_finance_read = self
                .current
                .require_permission("module.finance.read")
                .is_ok();
            if let Some(denial) =
                bank_statement_permission_and_record_denial(finance_read, module_finance_read, None)
            {
                return Err(PgTransactionError::Business(denial));
            }
            let target =
                erpx_finance_server::public::attachment_version::attachment_version_target(
                    BANK_STATEMENT_TARGET,
                )
                .ok_or_else(|| PgTransactionError::Business(generic_link_not_found()))?;
            let sql = format!(
                "SELECT EXISTS(SELECT 1 FROM {} WHERE id=$1 AND company_id=$2)",
                target.table
            );
            let exists: bool = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(sql))
                .bind(&facts.target_id)
                .bind(self.company.as_str())
                .fetch_one(connection)
                .await?;
            if let Some(denial) = bank_statement_permission_and_record_denial(
                finance_read,
                module_finance_read,
                Some(exists),
            ) {
                return Err(PgTransactionError::Business(denial));
            }
            Ok(())
        })
    }
}

#[cfg(feature = "existing-business")]
struct BankStatementLinkRead<'a, C: Clock> {
    connection: &'a mut PgConnection,
    current: &'a AuthorizedWorkContext,
    company: &'a CompanyId,
    store: &'a crate::files_object_store::HoldingOriginalStore,
    clock: &'a C,
    link_id: &'a str,
    variant: ContentVariant,
    deny_outside: bool,
    expected_attachment: Option<&'a RecordId>,
}

#[cfg(feature = "existing-business")]
async fn read_bank_statement_link_content<C: Clock>(
    args: BankStatementLinkRead<'_, C>,
) -> Result<Result<Option<AttachmentContentHttpReply>, BusinessError>, Error> {
    let BankStatementLinkRead {
        connection,
        current,
        company,
        store,
        clock,
        link_id,
        variant,
        deny_outside,
        expected_attachment,
    } = args;
    use crate::field_attachment_link_routing::{WithdrawLinkRoute, inspect_withdraw_link_routing};
    use erpx_files_server::public::attachment_content::{
        ReadContent, read_attachment_content, read_private_attachment_source,
    };

    let id = RecordId::new(link_id)?;
    let Some(witness) = read_private_attachment_source(connection, company, &id).await? else {
        return Ok(Ok(None));
    };
    if !bank_statement_content_fence(
        &witness.target_type,
        &witness.purpose_key,
        &witness.component_kind,
    ) {
        return if deny_outside {
            Ok(Err(generic_link_not_found()))
        } else {
            Ok(Ok(None))
        };
    }
    if let Some(expected) = expected_attachment {
        require_talent_expected_attachment(connection, company, link_id, Some(expected)).await?;
    }
    let routing = inspect_withdraw_link_routing(connection, company, link_id).await?;
    if routing.route() != WithdrawLinkRoute::Generic {
        return if deny_outside {
            Ok(Err(generic_link_not_found()))
        } else {
            Ok(Ok(None))
        };
    }
    routing.require_current(connection).await?;
    let ports = PgContentPorts::new(BankStatementContentAuthority {
        current,
        company: company.clone(),
    });
    let result = read_attachment_content(
        connection,
        &ports,
        store,
        ReadContent {
            company_id: company.as_str(),
            user_id: current.user_id().as_str(),
            link_id,
            variant,
            now: clock.now().get(),
        },
    )
    .await;
    require_selected_actor_current(connection, current, clock.now().get())
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(_) => bank_statement_revoked_actor_denial().into(),
            error => error,
        })?;
    routing.require_current(connection).await.map_err(|error| {
        if matches!(&error, PgTransactionError::Business(reason) if reason.code == "FIELD_LINK_ROUTE_CHANGED") {
            attachment_read_changed().into()
        } else {
            error
        }
    })?;
    if read_private_attachment_source(connection, company, &id)
        .await?
        .as_ref()
        != Some(&witness)
    {
        return Err(attachment_read_changed().into());
    }
    match result {
        Ok(read) => Ok(Ok(Some(content_http_reply(read)))),
        Err(PgTransactionError::Business(error)) => Ok(Err(error)),
        Err(error) => Err(error),
    }
}

#[cfg(feature = "existing-business")]
async fn read_files_link_content<C: Clock>(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    store: &crate::files_object_store::HoldingOriginalStore,
    clock: &C,
    link_id: &str,
    variant: ContentVariant,
    deny_outside: bool,
) -> Result<Result<Option<AttachmentContentHttpReply>, BusinessError>, Error> {
    use erpx_files_server::public::attachment_content::read_private_attachment_source;
    let id = RecordId::new(link_id)?;
    let bank_statement = read_private_attachment_source(connection, company, &id)
        .await?
        .is_some_and(|witness| {
            bank_statement_content_fence(
                &witness.target_type,
                &witness.purpose_key,
                &witness.component_kind,
            )
        });
    if bank_statement {
        return read_bank_statement_link_content(BankStatementLinkRead {
            connection,
            current,
            company,
            store,
            clock,
            link_id,
            variant,
            deny_outside,
            expected_attachment: None,
        })
        .await;
    }
    read_generic_link_content(GenericLinkRead {
        connection,
        current,
        company,
        store,
        clock,
        link_id,
        variant,
        deny_outside,
    })
    .await
}

#[cfg(feature = "existing-business")]
struct GenericLinkRead<'a, C: Clock> {
    connection: &'a mut PgConnection,
    current: &'a AuthorizedWorkContext,
    company: &'a CompanyId,
    store: &'a crate::files_object_store::HoldingOriginalStore,
    clock: &'a C,
    link_id: &'a str,
    variant: ContentVariant,
    deny_outside: bool,
}

/// Generic link read in the caller's Holding unit. `None` is the shared
/// dispatcher's outside-owner signal; specialized targets and non-Generic
/// lineage never reach the byte store here. Business denials return as
/// values so their access audit commits; persistence and changed-source
/// failures roll the unit back.
#[cfg(feature = "existing-business")]
async fn read_generic_link_content<C: Clock>(
    args: GenericLinkRead<'_, C>,
) -> Result<Result<Option<AttachmentContentHttpReply>, BusinessError>, Error> {
    let GenericLinkRead {
        connection,
        current,
        company,
        store,
        clock,
        link_id,
        variant,
        deny_outside,
    } = args;
    use crate::field_attachment_link_routing::{WithdrawLinkRoute, inspect_withdraw_link_routing};
    use erpx_files_server::public::attachment_content::{
        ReadContent, read_attachment_content, read_private_attachment_source,
    };

    let id = RecordId::new(link_id)?;
    let Some(witness) = read_private_attachment_source(connection, company, &id).await? else {
        return Ok(Ok(None));
    };
    if !generic_content_target(&witness.target_type) {
        return Ok(Ok(None));
    }
    let routing = inspect_withdraw_link_routing(connection, company, link_id).await?;
    if routing.route() != WithdrawLinkRoute::Generic {
        return if deny_outside {
            Ok(Err(generic_link_not_found()))
        } else {
            Ok(Ok(None))
        };
    }
    routing.require_current(connection).await?;
    let ports = PgContentPorts::new(GenericContentAuthority {
        current,
        company: company.clone(),
    });
    let result = read_attachment_content(
        connection,
        &ports,
        store,
        ReadContent {
            company_id: company.as_str(),
            user_id: current.user_id().as_str(),
            link_id,
            variant,
            now: clock.now().get(),
        },
    )
    .await;
    require_selected_actor_current(connection, current, clock.now().get())
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(_) => attachment_read_changed().into(),
            error => error,
        })?;
    routing.require_current(connection).await.map_err(|error| {
        if matches!(&error, PgTransactionError::Business(reason) if reason.code == "FIELD_LINK_ROUTE_CHANGED") {
            attachment_read_changed().into()
        } else {
            error
        }
    })?;
    if read_private_attachment_source(connection, company, &id).await?.as_ref() != Some(&witness) {
        return Err(attachment_read_changed().into());
    }
    match result {
        Ok(read) => Ok(Ok(Some(content_http_reply(read)))),
        Err(PgTransactionError::Business(error)) => Ok(Err(error)),
        Err(error) => Err(error),
    }
}

#[cfg(feature = "existing-business")]
fn talent_route(
    witness: &PrivateAttachmentReadSource,
) -> Result<erpx_talent_server::public::attachment_lease::Route, Error> {
    use erpx_talent_server::public::attachment_lease::TalentTarget;
    let target = TalentTarget::from_type(&witness.target_type)
        .ok_or_else(|| PgTransactionError::Business(attachment_read_changed()))?;
    erpx_talent_server::public::attachment_lease::Route::new(
        witness.set_id.clone(),
        target,
        witness.target_id.clone(),
        witness.purpose_key.clone(),
        witness.component_kind.clone(),
        witness.component_ref.clone(),
    )
    .map_err(|_| PgTransactionError::Business(attachment_read_changed()))
}

#[cfg(feature = "existing-business")]
async fn require_talent_expected_attachment(
    connection: &mut PgConnection,
    company: &CompanyId,
    link_id: &str,
    expected: Option<&RecordId>,
) -> Result<(), Error> {
    let Some(expected) = expected else {
        return Ok(());
    };
    let attachment_id: Option<String> = sqlx::query_scalar::<_, Option<String>>(
        "SELECT l.attachment_id FROM attachment_links l \
         JOIN attachment_sets s ON s.id=l.set_id \
         WHERE l.id=$1 AND s.company_id=$2",
    )
    .bind(link_id)
    .bind(company.as_str())
    .fetch_optional(&mut *connection)
    .await?
    .flatten();
    if let Some(denial) =
        bank_statement_expected_attachment_denial(attachment_id.as_deref(), expected.as_str())
    {
        return Err(denial.into());
    }
    Ok(())
}

#[cfg(feature = "existing-business")]
fn support_attachment_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Attachment not found through an authorized file link.",
    )
}

/// Company-scoped canonical links for one attachment, bound first. Mirrors
/// `CANONICAL_LINKS_SQL` in the Files Postgres content adapter.
#[cfg(feature = "existing-business")]
const CONTENT_BY_ATTACHMENT_LINKS_SQL: &str = r#"
SELECT l.id
FROM attachment_links l
JOIN attachment_sets s ON s.id=l.set_id
WHERE l.attachment_id=$1 AND s.company_id=$2 AND l.state IN ('draft','bound')
ORDER BY CASE l.state WHEN 'bound' THEN 0 ELSE 1 END,l.created_at
"#;

#[cfg(feature = "existing-business")]
struct ByAttachmentArgs<'a, C: Clock> {
    connection: &'a mut PgConnection,
    current: &'a AuthorizedWorkContext,
    company: &'a CompanyId,
    configured_company: &'a CompanyId,
    ticket_config: Option<
        &'a crate::support_ticket_attachment_content::SupportTicketAttachmentContentConfiguration,
    >,
    incident_config: Option<
        &'a crate::incident_attachment_content::IncidentAttachmentContentConfiguration,
    >,
    brand_config: Option<&'a crate::brand_attachment_content::BrandAttachmentContentConfiguration>,
    messaging_config: Option<
        &'a crate::messaging_attachment_content::MessagingAttachmentContentConfiguration,
    >,
    talent_config: Option<
        &'a crate::talent_attachment_content::TalentAttachmentContentConfiguration,
    >,
    supplier_bill_config: Option<
        &'a crate::supplier_bill_attachment_content::SupplierBillAttachmentContentConfiguration,
    >,
    inventory_config: Option<
        &'a crate::inventory_attachment_content::InventoryAttachmentContentConfiguration,
    >,
    project_company: Option<&'a CompanyId>,
    project_store: Option<&'a LocalOriginalStore>,
    project_context_missing: bool,
    generic_store: Option<&'a crate::files_object_store::HoldingOriginalStore>,
    clock: &'a C,
    attachment_id: &'a str,
    variant: ContentVariant,
}

/// Canonical attachment read for every owner this dispatch claims. Company
/// scope comes from the authorized selection (the generic and project arms
/// additionally require their configured Company, like their bare paths);
/// each candidate link routes by its witness target type: the brand,
/// messaging, supplier-bill, incident and support-ticket readers first,
/// then the native project reader, then the generic fence for the remaining
/// Files descriptor targets, then the terminal not-found for every other
/// owner. An owner whose reader is not mounted records the unavailable
/// denial instead of bytes, so a partially mounted backend still serves
/// its mounted owners. A committed reader denial falls through to the
/// next candidate exactly like the generic canonical use case;
/// `ATTACHMENT_NOT_AVAILABLE` is terminal; persistence and changed-source
/// failures roll the unit back. Every owner reader receives the canonical
/// attachment identifier as its expected attachment, so a link retargeted
/// to another attachment never serves bytes for this read; the project
/// reader re-resolves the link by its project target inside the same unit
/// and its verified bytes are re-hashed for the reply checksum.
#[cfg(feature = "existing-business")]
async fn read_attachment_content_by_attachment<C: Clock + Send + Sync>(
    args: ByAttachmentArgs<'_, C>,
) -> Result<Result<AttachmentContentHttpReply, BusinessError>, Error> {
    let ByAttachmentArgs {
        connection,
        current,
        company,
        configured_company,
        ticket_config,
        incident_config,
        brand_config,
        messaging_config,
        talent_config,
        supplier_bill_config,
        inventory_config,
        project_company,
        project_store,
        project_context_missing,
        generic_store,
        clock,
        attachment_id,
        variant,
    } = args;
    let expected = RecordId::new(attachment_id)?;
    let links: Vec<String> = sqlx::query_scalar(CONTENT_BY_ATTACHMENT_LINKS_SQL)
        .bind(attachment_id)
        .bind(company.as_str())
        .fetch_all(&mut *connection)
        .await?;
    let mut denial = None;
    for link_id in links {
        let Some(witness) =
            read_private_attachment_source(&mut *connection, company, &RecordId::new(&link_id)?).await?
        else {
            continue;
        };
        match witness.target_type.as_str() {
            "support_ticket" => match ticket_config {
                Some(config) => {
                    match crate::support_ticket_attachment_content::read_support_ticket_link_content(
                        crate::support_ticket_attachment_content::SupportTicketLinkRead {
                            connection: &mut *connection,
                            current,
                            company,
                            config,
                            clock,
                            link_id: &link_id,
                            variant,
                            expected_attachment: Some(&expected),
                        },
                    )
                    .await?
                    {
                        Ok(Some(reply)) => return Ok(Ok(reply)),
                        Ok(None) => {}
                        Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => {
                            return Ok(Err(error));
                        }
                        Err(error) => denial = Some(error),
                    }
                }
                None => denial = Some(unavailable()),
            },
            "support_incident" => match incident_config {
                Some(config) => {
                    match crate::incident_attachment_content::read_incident_link_content(
                        crate::incident_attachment_content::IncidentLinkRead {
                            connection: &mut *connection,
                            current,
                            company,
                            config,
                            clock,
                            link_id: &link_id,
                            variant,
                            expected_attachment: Some(&expected),
                        },
                    )
                    .await?
                    {
                        Ok(Some(reply)) => return Ok(Ok(reply)),
                        Ok(None) => {}
                        Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => {
                            return Ok(Err(error));
                        }
                        Err(error) => denial = Some(error),
                    }
                }
                None => denial = Some(unavailable()),
            },
            "holding_brand" | "branch_brand" | "company_storefront_brand" => {
                match brand_config {
                    Some(config) => {
                        match crate::brand_attachment_content::read_brand_link_content(
                            crate::brand_attachment_content::BrandLinkRead {
                                connection: &mut *connection,
                                current,
                                company,
                                config,
                                clock,
                                link_id: &link_id,
                                variant,
                                expected_attachment: Some(&expected),
                            },
                        )
                        .await?
                        {
                            Ok(Some(reply)) => return Ok(Ok(reply)),
                            Ok(None) => {}
                            Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => {
                                return Ok(Err(error));
                            }
                            Err(error) => denial = Some(error),
                        }
                    }
                    None => denial = Some(unavailable()),
                }
            }
            "messaging_room" => match messaging_config {
                Some(config) => {
                    match crate::messaging_attachment_content::read_messaging_link_content(
                        crate::messaging_attachment_content::MessagingLinkRead {
                            connection: &mut *connection,
                            current,
                            company,
                            config,
                            clock,
                            link_id: &link_id,
                            variant,
                            expected_attachment: Some(&expected),
                        },
                    )
                    .await?
                    {
                        Ok(Some(reply)) => return Ok(Ok(reply)),
                        Ok(None) => {}
                        Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => {
                            return Ok(Err(error));
                        }
                        Err(error) => denial = Some(error),
                    }
                }
                None => denial = Some(unavailable()),
            },
            "talent_candidate" | "talent_offer" => match talent_config {
                Some(config) => {
                    let selected = talent_route(&witness)?;
                    require_talent_expected_attachment(
                        &mut *connection,
                        company,
                        &link_id,
                        Some(&expected),
                    )
                    .await?;
                    match crate::talent_attachment_content::read_talent_link_content(
                        crate::talent_attachment_content::TalentLinkRead {
                            connection: &mut *connection,
                            current,
                            company,
                            config,
                            clock,
                            link_id: &link_id,
                            variant,
                            selected: &selected,
                        },
                    )
                    .await?
                    {
                        Ok(Some(reply)) => return Ok(Ok(reply)),
                        Ok(None) => {}
                        Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => {
                            return Ok(Err(error));
                        }
                        Err(error) => denial = Some(error),
                    }
                }
                None => denial = Some(unavailable()),
            },
            "supplier_bill" => match supplier_bill_config {
                Some(config) => {
                    match crate::supplier_bill_attachment_content::read_supplier_bill_link_content(
                        crate::supplier_bill_attachment_content::SupplierBillLinkRead {
                            connection: &mut *connection,
                            current,
                            company,
                            config,
                            clock,
                            link_id: &link_id,
                            variant,
                            expected_attachment: Some(&expected),
                        },
                    )
                    .await?
                    {
                        Ok(Some(reply)) => return Ok(Ok(reply)),
                        Ok(None) => {}
                        Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => {
                            return Ok(Err(error));
                        }
                        Err(error) => denial = Some(error),
                    }
                }
                None => denial = Some(unavailable()),
            },
            "stock_count" | "inventory_stock_count" | "stock_transfer" | "inventory_transfer"
            | "inventory_transit" | "landed_cost" | "inventory_lot" => match inventory_config {
                Some(config) => {
                    match crate::inventory_attachment_content::read_inventory_link_content(
                        crate::inventory_attachment_content::InventoryLinkRead {
                            connection: &mut *connection,
                            current,
                            company,
                            config,
                            clock,
                            link_id: &link_id,
                            variant,
                            expected_attachment: Some(&expected),
                        },
                    )
                    .await?
                    {
                        Ok(Some(reply)) => return Ok(Ok(reply)),
                        Ok(None) => {}
                        Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => {
                            return Ok(Err(error));
                        }
                        Err(error) => denial = Some(error),
                    }
                }
                None => denial = Some(unavailable()),
            },
            "project" => match project_company {
                Some(configured) if configured == company => {
                    let project_variant = match variant {
                        ContentVariant::Original => {
                            ProjectAttachmentContentVariant::Original
                        }
                        ContentVariant::Preview => ProjectAttachmentContentVariant::Preview,
                    };
                    match crate::projects::read_shared_project_link_content(
                        &mut *connection,
                        current,
                        crate::projects::ReadSharedProjectLinkContentInput {
                            company,
                            link_id: &link_id,
                            variant: project_variant,
                            store: project_store,
                            now: clock.now(),
                            rendered_context_missing: project_context_missing,
                        },
                    )
                    .await
                    {
                        Ok(Some(project)) => {
                            use sha2::{Digest, Sha256};
                            let checksum_sha256 =
                                hex::encode(Sha256::digest(&project.body));
                            return Ok(Ok(AttachmentContentHttpReply {
                                media_type: project.media_type,
                                filename: project.filename,
                                inline: project.inline,
                                body: project.body,
                                checksum_sha256,
                            }));
                        }
                        Ok(None) => {}
                        Err(PgTransactionError::Business(error))
                            if error.code == "ATTACHMENT_NOT_AVAILABLE" =>
                        {
                            return Ok(Err(error));
                        }
                        Err(PgTransactionError::Business(error))
                            if matches!(
                                error.kind,
                                FailureKind::Forbidden | FailureKind::NotFound
                            ) =>
                        {
                            denial = Some(error);
                        }
                        Err(PgTransactionError::Business(error)) => {
                            return Err(PgTransactionError::Business(error));
                        }
                        Err(error) => return Err(error),
                    }
                }
                Some(_) => denial = Some(scope()),
                None => denial = Some(unavailable()),
            },
            "finance_bank_statement" => match generic_store {
                Some(_) if company != configured_company => denial = Some(scope()),
                Some(store) => {
                    match read_bank_statement_link_content(BankStatementLinkRead {
                        connection: &mut *connection,
                        current,
                        company,
                        store,
                        clock,
                        link_id: &link_id,
                        variant,
                        deny_outside: true,
                        expected_attachment: Some(&expected),
                    })
                    .await?
                    {
                        Ok(Some(reply)) => return Ok(Ok(reply)),
                        Ok(None) => {}
                        Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => {
                            return Ok(Err(error));
                        }
                        Err(error) => denial = Some(error),
                    }
                }
                None => denial = Some(unavailable()),
            },
            other if generic_content_target(other) => match generic_store {
                Some(_) if company != configured_company => denial = Some(scope()),
                Some(store) => {
                    match read_generic_link_content(GenericLinkRead {
                        connection: &mut *connection,
                        current,
                        company,
                        store,
                        clock,
                        link_id: &link_id,
                        variant,
                        deny_outside: true,
                    })
                    .await?
                    {
                        Ok(Some(reply)) => return Ok(Ok(reply)),
                        Ok(None) => {}
                        Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => {
                            return Ok(Err(error));
                        }
                        Err(error) => denial = Some(error),
                    }
                }
                None => denial = Some(unavailable()),
            },
            _ => denial = Some(support_attachment_not_found()),
        }
    }
    Ok(Err(denial.unwrap_or_else(support_attachment_not_found)))
}

pub struct FilesBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<FilesService<C>>,
    #[cfg(feature = "existing-business")]
    withdrawal_owners: Option<Arc<dyn WithdrawalOwners>>,
}

impl<C: Clock + Send + Sync + 'static> FilesBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<FilesService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
            #[cfg(feature = "existing-business")]
            withdrawal_owners: None,
        }
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn with_withdrawal_owners(mut self, owners: Arc<dyn WithdrawalOwners>) -> Self {
        self.withdrawal_owners = Some(owners);
        self
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }

    fn mutation_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let company =
            unique_request_header(headers, "x-erpx-context-company")?.ok_or_else(scope)?;
        if company != self.service.company().as_str() {
            return Err(scope());
        }
        let assignment =
            unique_request_header(headers, "x-erpx-context-assignment")?.ok_or_else(scope)?;
        let revision: i64 = unique_request_header(headers, "x-erpx-context-revision")?
            .ok_or_else(scope)?
            .parse()
            .map_err(|_| scope())?;
        let assignment_version: i64 =
            unique_request_header(headers, "x-erpx-context-assignment-version")?
                .ok_or_else(scope)?
                .parse()
                .map_err(|_| scope())?;
        if !(1..=9_007_199_254_740_991).contains(&revision)
            || !(1..=9_007_199_254_740_991).contains(&assignment_version)
        {
            return Err(scope());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: Some(ExpectedWorkSelection {
                    revision,
                    assignment_id: AssignmentId::new(assignment)?,
                    assignment_version,
                }),
                mutation: true,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> AttachmentReadHttpBackend for FilesBackend<C> {
    #[cfg(feature = "existing-business")]
    fn uses_field_withdrawal_alias(&self) -> bool {
        self.withdrawal_owners.as_ref().is_some_and(|owners| {
            owners.legacy_field_alias(self.service.configuration.holding())
        })
    }

    fn list<'a>(
        &'a self,
        request: AttachmentReadHttpListRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .list(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.filter.clone(),
                    request.read_only,
                )
                .await
                .map_err(business)
        })
    }

    #[cfg(feature = "existing-business")]
    fn create_set<'a>(
        &'a self,
        request: AttachmentCreateSetHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async move {
            // Multi-owner dispatch (r15w19 §f-1): owning services land
            // per-target next; until then non-generic targets fail
            // closed here. Project/field codes are byte-equal to the
            // generic engine refusals (attachment_create_set_use_cases).
            match classify(request.target_type) {
                SetsRoute::Generic => {}
                SetsRoute::Project => {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "NATIVE_PROJECT_FILES_REQUIRED",
                        "Project files are served by the native project file service.",
                    ));
                }
                SetsRoute::FieldServiceVisit => {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "FIELD_FILES_NATIVE_REQUIRED",
                        "The native Field file service is required.",
                    ));
                }
                SetsRoute::FinanceJournal | SetsRoute::FinancePayment => {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "ATTACHMENT_OWNER_UNAVAILABLE",
                        "File evidence ownership is unavailable.",
                    ));
                }
            }
            let (proof, selection) = self.mutation_context(request.headers)?;
            let set_input = CreateAttachmentSetInput {
                target_type: request.target_type.to_owned(),
                target_id: request.target_id.to_owned(),
                component_kind: request.component_kind.to_owned(),
                component_ref: request.component_ref.map(str::to_owned),
                purpose_key: request.purpose_key.to_owned(),
                expected_target_version: request.expected_target_version,
            };
            self.service
                .create_set(
                    request.host,
                    proof,
                    move || Ok(selection),
                    set_input,
                    request.command_key.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
    #[cfg(feature = "existing-business")]
    fn link_existing<'a>(
        &'a self,
        request: AttachmentLinkHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async move {
            let (proof, selection) = self.mutation_context(request.headers)?;
            self.service
                .link_existing(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.set_id.to_owned(),
                    LinkExistingInput {
                        source_link_id: request.source_link_id.to_owned(),
                        caption: request.caption.map(str::to_owned),
                    },
                    request.command_key.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
    #[cfg(feature = "existing-business")]
    fn reserve_file<'a>(
        &'a self,
        request: AttachmentReserveFileHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async move {
            let (proof, selection) = self.mutation_context(request.headers)?;
        self.service
            .reserve_file(
                ReserveFileArgs {
                    host: request.host,
                    proof,
                    holding_slug: request.holding_slug.to_owned(),
                    set_id: request.set_id.to_owned(),
                    reserve_input: ReserveFileInput {
                        filename: request.filename.to_owned(),
                        media_type: request.media_type.to_owned(),
                        bytes: request.bytes,
                        caption: request.caption.map(str::to_owned),
                        supersedes_link_id: request.supersedes_link_id.map(str::to_owned),
                    },
                    key: request.command_key.to_owned(),
                },
                move || Ok(selection),
            )
            .await
            .map_err(business)
        })
    }
    fn status<'a>(
        &'a self,
        request: AttachmentReadHttpStatusRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .status(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.link_id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }

    #[cfg(feature = "existing-business")]
    fn content_owner<'a>(
        &'a self,
        request: AttachmentReadHttpStatusRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async move {
            use crate::field_attachment_link_routing::{WithdrawLinkRoute, inspect_withdraw_link_routing};
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };

            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            let holding = self.service.configuration.holding.clone();
            let link_id = request.link_id.to_owned();
            let brand_content_enabled = self.service.brand_content.is_some();
            let inventory_content_enabled = self.service.inventory_content.is_some();
            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                LinkContentOwnerSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let link_id = link_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        let route = inspect_withdraw_link_routing(connection, company, &link_id).await?;
                        route.require_current(connection).await?;
                        let route = match route.route() {
                            WithdrawLinkRoute::FinanceJournal => "financeJournal",
                            WithdrawLinkRoute::FinancePayment => "financePayment",
                            WithdrawLinkRoute::Field => "field",
                            WithdrawLinkRoute::Generic => {
                                let target_type: Option<String> = sqlx::query_scalar(
                                    "SELECT s.target_type FROM attachment_links l \
                                     JOIN attachment_sets s ON s.id=l.set_id \
                                     WHERE l.id=$1 AND s.company_id=$2",
                                )
                                .bind(&link_id)
                                .bind(company.as_str())
                                .fetch_optional(connection)
                                .await?;
                                match target_type.as_deref() {
                                    Some("supplier_bill") => "supplier-bill",
                                    Some("messaging_room") => "messaging",
                                    Some("talent_candidate" | "talent_offer") => "talent",
                                    Some("support_incident") => "support-incident",
                                    Some("support_ticket") => "support-ticket",
                                    Some("holding_brand" | "branch_brand" | "company_storefront_brand") if brand_content_enabled => "brand",
                                    Some("stock_count" | "inventory_stock_count" | "stock_transfer" | "inventory_transfer" | "inventory_transit" | "landed_cost" | "inventory_lot") if inventory_content_enabled => "inventory",
                                    _ => "generic",
                                }
                            }
                        };
                        Ok(AttachmentReadHttpReply {
                            data: serde_json::json!({"route": route}),
                            context: context(current),
                        })
                    })
                },
            ).await.map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => BusinessError::new(
                    FailureKind::Unavailable, "ATTACHMENT_OWNER_UNAVAILABLE",
                    "File evidence ownership is unavailable.",
                ),
            })
        })
    }

    #[cfg(feature = "existing-business")]
    fn shared_project_content<'a>(
        &'a self,
        request: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<ProjectAttachmentContentHttpResponse>> {
        Box::pin(async move {
            use crate::field_attachment_link_routing::{WithdrawLinkRoute, inspect_withdraw_link_routing};
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };

            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            let missing_hints = unique_request_header(request.headers, "x-erpx-project-context-missing")?.is_some();
            let variant = ProjectAttachmentContentVariant::parse(request.variant)?;
            let holding = self.service.configuration.holding.clone();
            let expected_company = self.service.project_bind.as_ref().map(|(company, _)| company.clone());
            let store = self.service.project_content_store.clone();
            let clock = self.service.clock.clone();
            let link_id = request.link_id.to_owned();
            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                LinkContentOwnerSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let expected_company = expected_company.clone();
                    let store = store.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        let route = inspect_withdraw_link_routing(connection, company, &link_id).await?;
                        route.require_current(connection).await?;
                        if route.route() != WithdrawLinkRoute::Generic {
                            return Err(BusinessError::new(
                                FailureKind::Conflict,
                                "FIELD_LINK_ROUTE_CHANGED",
                                "The file routing source changed.",
                            ).into());
                        }
                        if expected_company.as_ref() != Some(company) {
                            let project = project_attachment_link_target_id(
                                connection, company.as_str(), &link_id,
                            ).await?;
                            return if project.is_some() { Err(scope().into()) } else { Ok(None) };
                        }
                        crate::projects::read_shared_project_link_content(
                            connection, current,
                            crate::projects::ReadSharedProjectLinkContentInput {
                                company,
                                link_id: &link_id,
                                variant,
                                store: store.as_deref(),
                                now: clock.now(),
                                rendered_context_missing: missing_hints,
                            },
                        ).await
                    })
                },
            ).await.map_err(business)
        })
    }

    #[cfg(feature = "existing-business")]
    fn shared_supplier_bill_content<'a>(
        &'a self,
        request: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async move {
            use erpx_files_server::public::attachment_content::ContentVariant;
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            let config = self.service.supplier_bill_content.clone().ok_or_else(unavailable)?;
            let holding = self.service.configuration.holding.clone();
            let clock = self.service.clock.clone();
            let link_id = request.link_id.to_owned();
            let expected_attachment = unique_request_header(
                request.headers, "x-erpx-supplier-bill-attachment-id",
            )?.map(crate::supplier_bill_attachment_content::decode_attachment_id).transpose()?;
            let variant = ContentVariant::parse(request.variant)?;
            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                SupplierBillContentSources { scheduled_release: config.scheduled_release },
                move |connection, current| {
                    let holding = holding.clone();
                    let config = config.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    let expected_attachment = expected_attachment.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        crate::supplier_bill_attachment_content::read_supplier_bill_link_content(
                            crate::supplier_bill_attachment_content::SupplierBillLinkRead {
                                connection,
                                current,
                                company,
                                config: &config,
                                clock: clock.as_ref(),
                                link_id: &link_id,
                                variant,
                                expected_attachment: expected_attachment.as_ref(),
                            },
                        ).await
                    })
                },
            ).await.map_err(business)?
        })
    }

    #[cfg(feature = "existing-business")]
    fn shared_messaging_content<'a>(
        &'a self,
        request: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async move {
            use erpx_files_server::public::attachment_content::ContentVariant;
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            let config = self.service.messaging_content.clone().ok_or_else(unavailable)?;
            let holding = self.service.configuration.holding.clone();
            let clock = self.service.clock.clone();
            let link_id = request.link_id.to_owned();
            let expected_attachment = unique_request_header(
                request.headers, "x-erpx-messaging-attachment-id",
            )?.map(crate::supplier_bill_attachment_content::decode_attachment_id).transpose()?;
            let variant = ContentVariant::parse(request.variant)?;
            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                MessagingContentSources { scheduled_release: config.scheduled_release },
                move |connection, current| {
                    let holding = holding.clone();
                    let config = config.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    let expected_attachment = expected_attachment.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        crate::messaging_attachment_content::read_messaging_link_content(
                            crate::messaging_attachment_content::MessagingLinkRead {
                                connection,
                                current,
                                company,
                                config: &config,
                                clock: clock.as_ref(),
                                link_id: &link_id,
                                variant,
                                expected_attachment: expected_attachment.as_ref(),
                            },
                        ).await
                    })
                },
            ).await.map_err(business)?
        })
    }

    #[cfg(feature = "existing-business")]
    fn shared_talent_content<'a>(
        &'a self,
        request: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async move {
            use erpx_files_server::public::attachment_content::ContentVariant;
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            let config = self.service.talent_content.clone().ok_or_else(unavailable)?;
            let holding = self.service.configuration.holding.clone();
            let clock = self.service.clock.clone();
            let link_id = request.link_id.to_owned();
            let expected_attachment = unique_request_header(
                request.headers, "x-erpx-talent-attachment-id",
            )?.map(crate::supplier_bill_attachment_content::decode_attachment_id).transpose()?;
            let variant = ContentVariant::parse(request.variant)?;
            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                TalentContentSources { scheduled_release: config.scheduled_release },
                move |connection, current| {
                    let holding = holding.clone();
                    let config = config.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    let expected_attachment = expected_attachment.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        let id = RecordId::new(&link_id)?;
                        let Some(witness) = read_private_attachment_source(connection, company, &id).await? else {
                            return Ok(Ok(None));
                        };
                        if !matches!(witness.target_type.as_str(), "talent_candidate" | "talent_offer") {
                            return Ok(Ok(None));
                        }
                        let selected = talent_route(&witness)?;
                        require_talent_expected_attachment(
                            connection,
                            company,
                            &link_id,
                            expected_attachment.as_ref(),
                        ).await?;
                        crate::talent_attachment_content::read_talent_link_content(
                            crate::talent_attachment_content::TalentLinkRead {
                                connection,
                                current,
                                company,
                                config: &config,
                                clock: clock.as_ref(),
                                link_id: &link_id,
                                variant,
                                selected: &selected,
                            },
                        ).await
                    })
                },
            ).await.map_err(business)?
        })
    }

    #[cfg(feature = "existing-business")]
    fn shared_incident_content<'a>(
        &'a self,
        request: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async move {
            use erpx_files_server::public::attachment_content::ContentVariant;
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            let config = self.service.incident_content.clone().ok_or_else(unavailable)?;
            let holding = self.service.configuration.holding.clone();
            let clock = self.service.clock.clone();
            let link_id = request.link_id.to_owned();
            let expected_attachment = unique_request_header(
                request.headers, "x-erpx-incident-attachment-id",
            )?.map(crate::supplier_bill_attachment_content::decode_attachment_id).transpose()?;
            let variant = ContentVariant::parse(request.variant)?;
            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                IncidentContentSources { scheduled_release: config.scheduled_release },
                move |connection, current| {
                    let holding = holding.clone();
                    let config = config.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    let expected_attachment = expected_attachment.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        crate::incident_attachment_content::read_incident_link_content(
                            crate::incident_attachment_content::IncidentLinkRead {
                                connection,
                                current,
                                company,
                                config: &config,
                                clock: clock.as_ref(),
                                link_id: &link_id,
                                variant,
                                expected_attachment: expected_attachment.as_ref(),
                            },
                        ).await
                    })
                },
            ).await.map_err(business)?
        })
    }

    #[cfg(feature = "existing-business")]
    fn shared_ticket_content<'a>(
        &'a self,
        request: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async move {
            use erpx_files_server::public::attachment_content::ContentVariant;
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            let config = self.service.support_ticket_content.clone().ok_or_else(unavailable)?;
            let holding = self.service.configuration.holding.clone();
            let clock = self.service.clock.clone();
            let link_id = request.link_id.to_owned();
            let expected_attachment = unique_request_header(
                request.headers, "x-erpx-ticket-attachment-id",
            )?.map(crate::supplier_bill_attachment_content::decode_attachment_id).transpose()?;
            let variant = ContentVariant::parse(request.variant)?;
            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                SupportTicketContentSources { scheduled_release: config.scheduled_release },
                move |connection, current| {
                    let holding = holding.clone();
                    let config = config.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    let expected_attachment = expected_attachment.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        crate::support_ticket_attachment_content::read_support_ticket_link_content(
                            crate::support_ticket_attachment_content::SupportTicketLinkRead {
                                connection,
                                current,
                                company,
                                config: &config,
                                clock: clock.as_ref(),
                                link_id: &link_id,
                                variant,
                                expected_attachment: expected_attachment.as_ref(),
                            },
                        ).await
                    })
                },
            ).await.map_err(business)?
        })
    }

    #[cfg(feature = "existing-business")]
    fn shared_brand_content<'a>(
        &'a self,
        request: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async move {
            use erpx_files_server::public::attachment_content::ContentVariant;
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            let config = self.service.brand_content.clone().ok_or_else(unavailable)?;
            let holding = self.service.configuration.holding.clone();
            let clock = self.service.clock.clone();
            let link_id = request.link_id.to_owned();
            let expected_attachment = unique_request_header(
                request.headers, "x-erpx-brand-attachment-id",
            )?.map(crate::supplier_bill_attachment_content::decode_attachment_id).transpose()?;
            let variant = ContentVariant::parse(request.variant)?;
            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                BrandContentSources { scheduled_release: config.scheduled_release },
                move |connection, current| {
                    let holding = holding.clone();
                    let config = config.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    let expected_attachment = expected_attachment.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        crate::brand_attachment_content::read_brand_link_content(
                            crate::brand_attachment_content::BrandLinkRead {
                                connection,
                                current,
                                company,
                                config: &config,
                                clock: clock.as_ref(),
                                link_id: &link_id,
                                variant,
                                expected_attachment: expected_attachment.as_ref(),
                            },
                        ).await
                    })
                },
            ).await.map_err(business)?
        })
    }

    #[cfg(feature = "existing-business")]
    fn shared_inventory_content<'a>(
        &'a self,
        request: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async move {
            use erpx_files_server::public::attachment_content::ContentVariant;
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            let config = self.service.inventory_content.clone().ok_or_else(unavailable)?;
            let holding = self.service.configuration.holding.clone();
            let clock = self.service.clock.clone();
            let link_id = request.link_id.to_owned();
            let expected_attachment = unique_request_header(
                request.headers, "x-erpx-inventory-attachment-id",
            )?.map(crate::supplier_bill_attachment_content::decode_attachment_id).transpose()?;
            let variant = ContentVariant::parse(request.variant)?;
            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                InventoryContentSources { scheduled_release: config.scheduled_release },
                move |connection, current| {
                    let holding = holding.clone();
                    let config = config.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    let expected_attachment = expected_attachment.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        crate::inventory_attachment_content::read_inventory_link_content(
                            crate::inventory_attachment_content::InventoryLinkRead {
                                connection,
                                current,
                                company,
                                config: &config,
                                clock: clock.as_ref(),
                                link_id: &link_id,
                                variant,
                                expected_attachment: expected_attachment.as_ref(),
                            },
                        ).await
                    })
                },
            ).await.map_err(business)?
        })
    }

    #[cfg(feature = "existing-business")]
    fn shared_generic_content<'a>(
        &'a self,
        request: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        Box::pin(async move {
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            // No generic store mounted for this target: Ok(None) maps to
            // 204, the dispatcher's outside-owner signal.
            let Some(store) = self.service.generic_content_store.clone() else {
                return Ok(None);
            };
            let holding = self.service.configuration.holding.clone();
            let configured_company = self.service.configuration.company.clone();
            let clock = self.service.clock.clone();
            let link_id = request.link_id.to_owned();
            let variant = ContentVariant::parse(request.variant)?;
            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                LinkContentOwnerSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configured_company = configured_company.clone();
                    let store = store.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        if company != &configured_company {
                            return Ok(Ok(None));
                        }
                        read_files_link_content(
                            &mut *connection,
                            current,
                            company,
                            &store,
                            clock.as_ref(),
                            &link_id,
                            variant,
                            false,
                        ).await
                    })
                },
            ).await.map_err(business)?
        })
    }

    #[cfg(feature = "existing-business")]
    fn content_by_link<'a>(
        &'a self,
        request: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentContentHttpReply> {
        Box::pin(async move {
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            let store = self.service.generic_content_store.clone().ok_or_else(unavailable)?;
            let holding = self.service.configuration.holding.clone();
            let configured_company = self.service.configuration.company.clone();
            let clock = self.service.clock.clone();
            let link_id = request.link_id.to_owned();
            let variant = ContentVariant::parse(request.variant)?;
            let inner = self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                LinkContentOwnerSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configured_company = configured_company.clone();
                    let store = store.clone();
                    let clock = clock.clone();
                    let link_id = link_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        if company != &configured_company {
                            return Err(scope().into());
                        }
                        read_files_link_content(
                            &mut *connection,
                            current,
                            company,
                            &store,
                            clock.as_ref(),
                            &link_id,
                            variant,
                            true,
                        ).await
                    })
                },
            ).await.map_err(business)?;
            match inner {
                Ok(Some(reply)) => Ok(reply),
                Ok(None) => Err(generic_link_not_found()),
                Err(error) => Err(error),
            }
        })
    }

    /// Canonical attachment read. Resolves the company-scoped canonical
    /// links for the attachment and routes each by witness target type:
    /// brand, messaging, supplier-bill, support ticket/incident and project
    /// readers first, then the generic fence for the remaining Files
    /// descriptor targets, fail-closed for every other owner. The preview
    /// `page` selector has no owner meaning here: the readers serve the
    /// single selected variant, exactly as on the shared-ticket wire.
    #[cfg(feature = "existing-business")]
    fn content_by_attachment<'a>(
        &'a self,
        request: AttachmentContentHttpByAttachmentRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentContentHttpReply> {
        Box::pin(async move {
            use erpx_identity_access_server::public::{
                account_inbound_http::CapturedHoldingMutation,
                effective_authority::WorkPermissionRequirement,
            };
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            let ticket_config = self.service.support_ticket_content.clone();
            let incident_config = self.service.incident_content.clone();
            let brand_config = self.service.brand_content.clone();
            let messaging_config = self.service.messaging_content.clone();
            let talent_config = self.service.talent_content.clone();
            let supplier_bill_config = self.service.supplier_bill_content.clone();
            let inventory_config = self.service.inventory_content.clone();
            let project_company = self
                .service
                .project_bind
                .as_ref()
                .map(|(company, _)| company.clone());
            let project_store = self.service.project_content_store.clone();
            let project_context_missing = unique_request_header(
                request.headers,
                "x-erpx-project-context-missing",
            )?
            .is_some();
            let generic_store = self.service.generic_content_store.clone();
            if ticket_config.is_none()
                && incident_config.is_none()
                && brand_config.is_none()
                && messaging_config.is_none()
                && talent_config.is_none()
                && supplier_bill_config.is_none()
                && inventory_config.is_none()
                && project_company.is_none()
                && generic_store.is_none()
            {
                return Err(unavailable());
            }
            let holding = self.service.configuration.holding.clone();
            let configured_company = self.service.configuration.company.clone();
            let clock = self.service.clock.clone();
            let attachment_id = request.attachment_id.to_owned();
            let preparation = ContentByAttachmentSources {
                ticket_scheduled_release: ticket_config
                    .as_ref()
                    .map(|config| config.scheduled_release),
                incident_scheduled_release: incident_config
                    .as_ref()
                    .map(|config| config.scheduled_release),
                brand_scheduled_release: brand_config
                    .as_ref()
                    .map(|config| config.scheduled_release),
                messaging_scheduled_release: messaging_config
                    .as_ref()
                    .map(|config| config.scheduled_release),
                talent_scheduled_release: talent_config
                    .as_ref()
                    .map(|config| config.scheduled_release),
                supplier_bill_scheduled_release: supplier_bill_config
                    .as_ref()
                    .map(|config| config.scheduled_release),
                inventory_scheduled_release: inventory_config
                    .as_ref()
                    .map(|config| config.scheduled_release),
            };
            let variant = ContentVariant::parse(request.variant)?;

            self.service.authorizer.execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || selection.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "files".into(),
                    api: true,
                },
                preparation,
                move |connection, current| {
                    let holding = holding.clone();
                    let configured_company = configured_company.clone();
                    let ticket_config = ticket_config.clone();
                    let incident_config = incident_config.clone();
                    let brand_config = brand_config.clone();
                    let messaging_config = messaging_config.clone();
                    let talent_config = talent_config.clone();
                    let supplier_bill_config = supplier_bill_config.clone();
                    let inventory_config = inventory_config.clone();
                    let project_company = project_company.clone();
                    let project_store = project_store.clone();
                    let generic_store = generic_store.clone();
                    let clock = clock.clone();
                    let attachment_id = attachment_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let company = &current.selection().workspace().company_id;
                        read_attachment_content_by_attachment(ByAttachmentArgs {
                            connection: &mut *connection,
                            current,
                            company,
                            configured_company: &configured_company,
                            ticket_config: ticket_config.as_ref(),
                            incident_config: incident_config.as_ref(),
                            brand_config: brand_config.as_ref(),
                            messaging_config: messaging_config.as_ref(),
                            talent_config: talent_config.as_ref(),
                            supplier_bill_config: supplier_bill_config.as_ref(),
                            inventory_config: inventory_config.as_ref(),
                            project_company: project_company.as_ref(),
                            project_store: project_store.as_deref(),
                            project_context_missing,
                            generic_store: generic_store.as_deref(),
                            clock: clock.as_ref(),
                            attachment_id: &attachment_id,
                            variant,
                        })
                        .await
                    })
                },
            ).await.map_err(business)?
        })
    }

    #[cfg(feature = "existing-business")]
    fn bind_pms_record<'a>(
        &'a self,
        request: PmsRecordBindHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply, PmsRecordBindHttpError> {
        Box::pin(async move {
            use erpx_identity_access_server::public::account_inbound_http::CapturedHoldingMutation;

            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found().into());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            self.service.bind_pms_record(inbound.into_proof(), selection, request)
                .await
        })
    }

    #[cfg(feature = "existing-business")]
    fn bind_generic_set<'a>(
        &'a self,
        request: AttachmentGenericBindHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async move {
            use erpx_identity_access_server::public::account_inbound_http::CapturedHoldingMutation;

            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = CapturedHoldingMutation::capture(request.headers, branch, department);
            self.service
                .bind_bank_statement(
                    inbound.into_proof(),
                    selection,
                    request.host.to_owned(),
                    request.set_id.to_owned(),
                    request.expected_target_version,
                    request.command_key.to_owned(),
                )
                .await
                .map_err(business)
        })
    }

    fn withdraw<'a>(
        &'a self,
        request: AttachmentCommandHttpWithdrawRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async move {
            #[cfg(feature = "existing-business")]
            if let Some(owners) = self.withdrawal_owners.clone()
                && (unique_request_header(request.headers, "x-erpx-api-transport")? == Some("public")
                    || self.uses_field_withdrawal_alias())
            {
                let legacy_field = unique_request_header(request.headers, "x-erpx-api-transport")? != Some("public");
                let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
                if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                    return Err(not_found());
                }
                let (branch, department) = self.scopes.slugs(request.headers)?;
                let selection = erpx_identity_access_server::public::account_inbound_http::CapturedHoldingMutation::capture(
                    request.headers, branch, department,
                ).resolve()?;
                let rendered = unique_request_header(request.headers, "x-erpx-withdraw-rendered")? == Some("1");
                return self.service.withdraw_public(WithdrawPublicArgs {
                    host: request.host,
                    proof: inbound.into_proof(),
                    selection,
                    request,
                    owners,
                    rendered,
                    legacy_field,
                }).await.map_err(business);
            }
            let (proof, selection) = self.mutation_context(request.headers)?;
            #[cfg(feature = "existing-business")]
            if self.withdrawal_owners.as_ref().is_some_and(|owners| {
                !owners.legacy_generic_company_allowed(self.service.configuration.holding(), &selection.company_id)
            }) {
                return Err(not_found());
            }
            self.service
                .withdraw(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.link_id.to_owned(),
                    request.reason.to_owned(),
                    request.command_key.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

#[cfg(feature = "existing-business")]
impl<C: Clock + Send + Sync + 'static> PortalAttachmentHttpBackend for FilesBackend<C> {
    fn withdraw<'a>(
        &'a self,
        request: PortalAttachmentHttpWithdrawRequest<'a>,
    ) -> PortalAttachmentHttpFuture<'a, PortalAttachmentHttpReply> {
        Box::pin(async move {
            let reply = self
                .service
                .portal_withdraw(
                    request.host,
                    request.headers,
                    request.link_id.to_owned(),
                    request.reason.to_owned(),
                    request.command_key.to_owned(),
                )
                .await
                .map_err(business)?;
            Ok(PortalAttachmentHttpReply { data: reply.data })
        })
    }

    fn customer_ticket_preview<'a>(
        &'a self,
        request: PortalAttachmentPreviewRequest<'a>,
    ) -> PortalAttachmentHttpFuture<'a, AttachmentContentHttpReply> {
        Box::pin(async move {
            self.service
                .portal_support_ticket_preview(
                    request.host,
                    request.headers,
                    request.binding_id.to_owned(),
                    request.link_id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }

    fn evidence_download<'a>(
        &'a self,
        request: PortalAttachmentEvidenceDownloadRequest<'a>,
    ) -> PortalAttachmentHttpFuture<'a, AttachmentContentHttpReply> {
        Box::pin(async move {
            self.service
                .portal_evidence_download(
                    request.host,
                    request.headers,
                    request.link_id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}
// --- Insertion F5: generic GET executor + FilesBackend factory ---
// Append after the inherent `impl<C> FilesBackend<C>` block (HEAD :2673-2760,
// ends just before `impl AttachmentReadHttpBackend for FilesBackend<C>`),
// or anywhere at module level in files.rs.
pub struct GenericFilesLinkSetExecutor<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<FilesService<C>>,
    #[cfg(feature = "existing-business")]
    project_backend: Option<Arc<dyn ProjectAttachmentReadHttpBackend>>,
    #[cfg(feature = "existing-business")]
    project_pool: Option<DatabasePool>,
}

impl<C: Clock + Send + Sync + 'static> GenericFilesLinkSetExecutor<C> {
    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<FilesService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
            #[cfg(feature = "existing-business")]
            project_backend: None,
            #[cfg(feature = "existing-business")]
            project_pool: None,
        }
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn with_project_backend(
        mut self,
        backend: Arc<dyn ProjectAttachmentReadHttpBackend>,
        pool: DatabasePool,
    ) -> Self {
        self.project_backend = Some(backend);
        self.project_pool = Some(pool);
        self
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
}

fn link_set_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_READ_INVALID",
        "The file metadata could not be read safely.",
    )
}

fn link_set_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn link_set_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => link_set_unavailable(),
    }
}

impl<C: Clock + Send + Sync + 'static> LinkSetExecutor for GenericFilesLinkSetExecutor<C> {
    fn execute<'a>(
        &'a self,
        request: LinkSetRequest<'a>,
        work: LinkSetWork,
    ) -> LinkSetFuture<'a, Vec<LinkRow>> {
        Box::pin(async move {
            #[cfg(feature = "existing-business")]
            if let (Some(backend), Some(pool)) = (&self.project_backend, &self.project_pool) {
                let delegated = backend
                    .links_by_set(ProjectAttachmentReadLinksBySetHttpRequest {
                        host: request.host,
                        holding_slug: request.holding_slug,
                        headers: request.headers,
                        set_id: request.set_id,
                    })
                    .await;
                match delegated {
                    Ok(reply) => {
                        return serde_json::from_value(reply.data)
                            .map_err(|_| link_set_unavailable());
                    }
                    Err(error)
                        if matches!(
                            error.code,
                            "ATTACHMENT_SET_NOT_FOUND" | "ATTACHMENT_LINK_NOT_FOUND"
                        ) =>
                    {
                        // Project-hidden and non-project sets share the
                        // not-found code; only a non-project (or absent)
                        // set may fall through to the generic work, so a
                        // project denial never widens into a generic read.
                        let target_type: Option<String> = sqlx::query_scalar(
                            "SELECT target_type FROM attachment_sets WHERE id = $1 AND company_id = $2",
                        )
                        .bind(request.set_id)
                        .bind(self.service.company().as_str())
                        .fetch_optional(pool.raw())
                        .await
                        .ok()
                        .flatten();
                        if target_type.as_deref() == Some("project") {
                            return Err(link_set_not_found());
                        }
                    }
                    Err(error) => return Err(error),
                }
            }
            let (proof, selection) = self.context(request.headers)?;
            let work = Arc::new(Mutex::new(Some(work)));
            self.service
                .link_set(request.host, proof, move || Ok(selection), work)
                .await
                .map_err(link_set_business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> FilesBackend<C> {
    #[cfg(feature = "existing-business")]
    pub fn shared_talent_content<'a>(
        &'a self,
        request: AttachmentContentHttpByLinkRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, Option<AttachmentContentHttpReply>> {
        <Self as AttachmentReadHttpBackend>::shared_talent_content(self, request)
    }

    #[cfg(all(feature = "existing-business", feature = "private-field-api"))]
    pub(crate) fn generic_link_set_executor(&self) -> GenericFilesLinkSetExecutor<C> {
        GenericFilesLinkSetExecutor::new(
            self.policy.clone(),
            self.scopes.clone(),
            self.service.clone(),
        )
    }
}

#[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
static GENERIC_UPLOAD_CLOCK: std::sync::OnceLock<Arc<dyn Clock + Send + Sync>> =
    std::sync::OnceLock::new();

#[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
pub(crate) fn install_generic_upload_clock(clock: Arc<dyn Clock + Send + Sync>) {
    let _ = GENERIC_UPLOAD_CLOCK.set(clock);
}

#[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
pub(crate) fn generic_upload_now() -> i64 {
    GENERIC_UPLOAD_CLOCK.get().map_or_else(
        || {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_millis() as i64)
                .unwrap_or(0)
        },
        |clock| clock.now().get(),
    )
}

#[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
pub(crate) struct GenericUploadContext<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    company: CompanyId,
    slug: String,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    worker: crate::attachment_scan_worker::NativeFilesScanWorker<C>,
    frozen: bool,
}

#[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
impl<C: Clock + Send + Sync + 'static> GenericUploadContext<C> {
    pub(crate) fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
        slug: String,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        worker: crate::attachment_scan_worker::NativeFilesScanWorker<C>,
        frozen: bool,
    ) -> Self {
        Self {
            authorizer,
            holding,
            company,
            slug,
            policy,
            scopes,
            worker,
            frozen,
        }
    }

    fn selection(&self, headers: &HeaderMap) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let company =
            unique_request_header(headers, "x-erpx-context-company")?.ok_or_else(scope)?;
        if company != self.company.as_str() {
            return Err(scope());
        }
        let assignment =
            unique_request_header(headers, "x-erpx-context-assignment")?.ok_or_else(scope)?;
        let revision: i64 = unique_request_header(headers, "x-erpx-context-revision")?
            .ok_or_else(scope)?
            .parse()
            .map_err(|_| scope())?;
        let assignment_version: i64 =
            unique_request_header(headers, "x-erpx-context-assignment-version")?
                .ok_or_else(scope)?
                .parse()
                .map_err(|_| scope())?;
        if !(1..=9_007_199_254_740_991).contains(&revision)
            || !(1..=9_007_199_254_740_991).contains(&assignment_version)
        {
            return Err(scope());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: Some(ExpectedWorkSelection {
                    revision,
                    assignment_id: AssignmentId::new(assignment)?,
                    assignment_version,
                }),
                mutation: true,
            },
        ))
    }
}

#[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
impl<C: Clock + Send + Sync + 'static> GenericUploadHttpContext for GenericUploadContext<C> {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> GenericUploadFuture<'a, GenericUploadHttpContextFacts> {
        Box::pin(async move {
            if holding_slug != self.slug {
                return Err(not_found());
            }
            let (enabled, ready, preview) = match self.worker.probe().await {
                Ok(status) => (status.scanner_enabled, status.scanner_ready, status.preview_ready),
                Err(_) => (false, false, false),
            };
            let environment = GenericUploadEnvironment {
                v2_enabled: attachments_v2_enabled(),
                v2_read_only: attachments_v2_read_only(),
                uploads_frozen: self.frozen || attachment_uploads_frozen(),
                scanner_enabled: enabled,
                scanner_ready: ready,
                preview_ready: preview,
            };
            let (proof, selection) = self.selection(headers)?;
            let holding = self.holding.clone();
            let company = self.company.clone();
            self.authorizer
                .execute_with_sources(
                    host,
                    proof,
                    selection,
                    WorkAuthorizationRequest {
                        permission: "records.write".into(),
                        module: None,
                        destination: "files".into(),
                        api: true,
                    },
                    FilesSources,
                    move |_connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("records.write")?;
                            let workspace = current.selection().workspace();
                            Ok(GenericUploadHttpContextFacts {
                                actor: GenericUploadActor {
                                    user_id: current.user_id().as_str().to_owned(),
                                    company_id: workspace.company_id.as_str().to_owned(),
                                    branch_id: workspace
                                        .branch_id
                                        .as_ref()
                                        .map(|value| value.as_str().to_owned()),
                                    department_id: workspace
                                        .department_id
                                        .as_ref()
                                        .map(|value| value.as_str().to_owned()),
                                },
                                environment,
                            })
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

#[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
pub(crate) struct GenericUploadMountBackend {
    inner: GenericUploadHttpBackend,
    pool: DatabasePool,
    scanner: Arc<dyn GenericUploadScanner>,
}

#[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
impl GenericUploadMountBackend {
    pub(crate) fn new(
        inner: GenericUploadHttpBackend,
        pool: DatabasePool,
        scanner: Arc<dyn GenericUploadScanner>,
    ) -> Self {
        Self {
            inner,
            pool,
            scanner,
        }
    }
}

#[cfg(all(feature = "existing-business", feature = "files-scan-worker"))]
impl AttachmentReadHttpBackend for GenericUploadMountBackend {
    fn list<'a>(
        &'a self,
        request: AttachmentReadHttpListRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        self.inner.list(request)
    }

    fn status<'a>(
        &'a self,
        request: AttachmentReadHttpStatusRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        self.inner.status(request)
    }

    fn withdraw<'a>(
        &'a self,
        request: AttachmentCommandHttpWithdrawRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        self.inner.withdraw(request)
    }

    fn complete_generic_upload<'a>(
        &'a self,
        request: AttachmentUploadHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async move {
            let reply = <GenericUploadHttpBackend as AttachmentReadHttpBackend>::complete_generic_upload(&self.inner, request).await?;
            if let Some(source) = reply
                .data
                .get("sourceId")
                .and_then(|value| value.as_str())
                .map(str::to_owned)
            {
                let scanner = self.scanner.clone();
                let unit = PgUnitOfWork::new(self.pool.clone());
                let _ = unit
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let scanner = scanner.clone();
                        let source = source.clone();
                        Box::pin(async move {
                            scanner
                                .scan_now(connection, &source)
                                .await
                                .map_err(PgTransactionError::from)
                        })
                    })
                    .await;
            }
            Ok(reply)
        })
    }

    fn complete_set_upload<'a>(
        &'a self,
        request: AttachmentSetUploadHttpRequest<'a>,
    ) -> AttachmentReadHttpFuture<'a, AttachmentReadHttpReply> {
        Box::pin(async move {
            let reply = <GenericUploadHttpBackend as AttachmentReadHttpBackend>::complete_set_upload(&self.inner, request).await?;
            if let Some(source) = reply
                .data
                .get("sourceId")
                .and_then(|value| value.as_str())
                .map(str::to_owned)
            {
                let scanner = self.scanner.clone();
                let unit = PgUnitOfWork::new(self.pool.clone());
                let _ = unit
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let scanner = scanner.clone();
                        let source = source.clone();
                        Box::pin(async move {
                            scanner
                                .scan_now(connection, &source)
                                .await
                                .map_err(PgTransactionError::from)
                        })
                    })
                    .await;
            }
            Ok(reply)
        })
    }
}

#[cfg(all(test, feature = "existing-business"))]
#[path = "../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(all(test, feature = "existing-business"))]
mod tests {
    use super::{
        BANK_STATEMENT_TARGET, BusinessError, CompanyId, FailureKind, FieldBindSet, fixture,
        bank_statement_bind_changed, bank_statement_bind_replay, bank_statement_bound_manifest,
        bank_statement_content_fence, bank_statement_expected_attachment_denial,
        bank_statement_permission_and_record_denial, bank_statement_revoked_actor_denial,
        generic_content_target, reserve_snapshot,
    };

    use erpx_files_server::public::field_visit_bind::FieldBindLink;

    #[test]
    fn bank_statement_fence_is_exact_and_generic_stays_excluded() {
        assert_eq!(BANK_STATEMENT_TARGET, "finance_bank_statement");
        assert!(bank_statement_content_fence(
            "finance_bank_statement",
            "bank_statement",
            "record"
        ));
        for (target_type, purpose_key, component_kind) in [
            ("finance_bank_statement", "bank_statement", "action"),
            ("finance_bank_statement", "invoice_document", "record"),
            ("finance_bank_statement", "", "record"),
            ("finance_bank_transaction", "bank_statement", "record"),
            ("finance_journal", "bank_statement", "record"),
            ("FINANCE_BANK_STATEMENT", "bank_statement", "record"),
            ("finance_bank_statement ", "bank_statement", "record"),
            ("", "bank_statement", "record"),
        ] {
            assert!(
                !bank_statement_content_fence(target_type, purpose_key, component_kind),
                "{target_type}/{purpose_key}/{component_kind} must fail closed"
            );
        }
        assert!(
            !generic_content_target("finance_bank_statement"),
            "finance_bank_statement must never fall through to the generic reader"
        );
    }

    #[test]
    fn bank_statement_missing_record_and_company_mismatch_deny_target_not_found() {
        let denial = bank_statement_permission_and_record_denial(true, true, Some(false))
            .expect("missing or foreign-company record must deny");
        assert_eq!(denial.kind, FailureKind::NotFound);
        assert_eq!(denial.code, "ATTACHMENT_TARGET_NOT_FOUND");
    }

    #[test]
    fn bank_statement_revoked_permission_denies_forbidden_before_record() {
        for (finance_read, module_finance_read, exists_in_company) in [
            (false, true, Some(true)),
            (true, false, Some(true)),
            (false, false, Some(false)),
        ] {
            let denial = bank_statement_permission_and_record_denial(
                finance_read,
                module_finance_read,
                exists_in_company,
            )
            .expect("revoked permission must deny");
            assert_eq!(denial.kind, FailureKind::Forbidden);
            assert_eq!(denial.code, "ATTACHMENT_FORBIDDEN");
        }
    }

    #[test]
    fn bank_statement_authorizes_only_with_permissions_and_company_record() {
        assert!(bank_statement_permission_and_record_denial(true, true, Some(true)).is_none());
        assert!(bank_statement_permission_and_record_denial(true, true, None).is_none());
    }

    #[test]
    fn bank_statement_mismatched_attachment_denies_read_changed() {
        for actual_attachment_id in [Some("att-other"), None] {
            let denial = bank_statement_expected_attachment_denial(actual_attachment_id, "att-1")
                .expect("mismatched attachment must deny");
            assert_eq!(denial.kind, FailureKind::Conflict);
            assert_eq!(denial.code, "ATTACHMENT_FILE_READ_CHANGED");
        }
        assert!(bank_statement_expected_attachment_denial(Some("att-1"), "att-1").is_none());
    }

    #[test]
    fn bank_statement_revoked_actor_denies_read_changed() {
        let denial = bank_statement_revoked_actor_denial();
        assert_eq!(denial.kind, FailureKind::Conflict);
        assert_eq!(denial.code, "ATTACHMENT_FILE_READ_CHANGED");
    }

    fn bank_link(id: &str, state: &str) -> FieldBindLink {
        FieldBindLink {
            id: id.to_owned(),
            state: state.to_owned(),
            source_id: Some("src-1".to_owned()),
            source_state: Some("available".to_owned()),
            checksum: Some("a".repeat(64)),
            media_type: Some("application/pdf".to_owned()),
            bytes: Some(10),
            binding_type: None,
            binding_id: None,
        }
    }

    fn bank_set(state: &str, bound: Option<&str>, links: Vec<FieldBindLink>) -> FieldBindSet {
        FieldBindSet {
            id: "set-1".to_owned(),
            branch_id: None,
            department_id: None,
            target_id: "statement-1".to_owned(),
            target_type: BANK_STATEMENT_TARGET.to_owned(),
            component_kind: "record".to_owned(),
            component_ref: None,
            purpose_key: "bank_statement".to_owned(),
            expected_version: 3,
            policy_version: 1,
            required_count: 0,
            state: state.to_owned(),
            bound_command_id: bound.map(str::to_owned),
            links,
        }
    }

    #[test]
    fn bank_statement_bind_replay_requires_bound_state_and_exact_key() {
        let links = vec![bank_link("link-1", "bound")];
        assert!(bank_statement_bind_replay(
            &bank_set("bound", Some("key-1"), links.clone()),
            "key-1"
        ));
        for (state, bound) in [
            ("bound", Some("key-other")),
            ("bound", None),
            ("draft", Some("key-1")),
            ("closed", Some("key-1")),
        ] {
            assert!(
                !bank_statement_bind_replay(&bank_set(state, bound, links.clone()), "key-1"),
                "{state}/{bound:?} must not replay"
            );
        }
    }

    #[test]
    fn bank_statement_bound_manifest_keeps_only_complete_bound_links() {
        let set = bank_set(
            "bound",
            Some("key-1"),
            vec![
                bank_link("link-1", "bound"),
                bank_link("link-2", "withdrawn"),
                bank_link("link-3", "bound"),
            ],
        );
        let manifest = bank_statement_bound_manifest(&set).expect("complete bound manifest");
        assert_eq!(manifest.len(), 2);
        assert_eq!(manifest[0].link_id, "link-1");
        assert_eq!(manifest[0].source_id, "src-1");
        assert_eq!(manifest[0].purpose_key, "bank_statement");
        assert_eq!(manifest[0].checksum_sha256, "a".repeat(64));
        assert_eq!(manifest[0].media_type, "application/pdf");
        assert_eq!(manifest[0].bytes, 10);
        assert_eq!(manifest[1].link_id, "link-3");
    }

    #[test]
    fn bank_statement_bound_manifest_fails_closed() {
        let mut incomplete = bank_link("link-1", "bound");
        incomplete.source_id = None;
        assert!(bank_statement_bound_manifest(&bank_set(
            "bound",
            Some("key-1"),
            vec![incomplete],
        ))
        .is_none());
        assert!(bank_statement_bound_manifest(&bank_set(
            "bound",
            Some("key-1"),
            vec![bank_link("link-1", "draft")],
        ))
        .is_none());
        let mut wrong = bank_set("bound", Some("key-1"), vec![bank_link("link-1", "bound")]);
        wrong.purpose_key = "invoice_document".to_owned();
        assert!(bank_statement_bound_manifest(&wrong).is_none());
        let mut wrong = bank_set("bound", Some("key-1"), vec![bank_link("link-1", "bound")]);
        wrong.component_kind = "action".to_owned();
        assert!(bank_statement_bound_manifest(&wrong).is_none());
    }

    #[test]
    fn reserve_storage_policy_snapshot_keeps_explicit_limits() {
        let company = CompanyId::new("co-1").unwrap();
        let unlimited = reserve_snapshot(&company, None).unwrap();
        assert_eq!(unlimited.len(), 1);
        assert!(unlimited.contains_company("co-1"));
        assert!(!unlimited.contains_company("co-2"));
        assert_eq!(unlimited.limit("co-1"), None);
        let zero = reserve_snapshot(&company, Some(0)).unwrap();
        assert!(zero.contains_company("co-1"));
        assert_eq!(zero.limit("co-1"), Some(0));
        let capped = reserve_snapshot(&company, Some(42)).unwrap();
        assert!(capped.contains_company("co-1"));
        assert_eq!(capped.limit("co-1"), Some(42));
    }

    async fn bank_pg_setup(pool: &super::DatabasePool) {
        use erpx_platform_runtime_server::public::postgres::{
            MigrationTrack, load_migrations, migrate_database,
        };
        let migrations = load_migrations(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../migrations/postgres"),
            MigrationTrack::HoldingWrite,
        )
        .await
        .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,closing_fx_rate_micros,base_closing_minor,source_hash,version,imported_by,created_at) \
             VALUES('statement-1','company','bank-1','ST-1','2026-11-23',0,10,1000000,10,repeat('a',64),3,'user-1',1000),\
             ('statement-2','company','bank-1','ST-2','2026-11-24',10,20,1000000,20,repeat('b',64),3,'user-1',1000);\
             INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) \
             VALUES('upload-1','finance_bank_statement','statement-1','bank_statement','proof.pdf','application/pdf',10,'stage-1','ready','user-1',4102444800000,1000,1000),\
             ('upload-2','finance_bank_statement','statement-2','bank_statement','proof2.pdf','application/pdf',10,'stage-2','ready','user-1',4102444800000,1000,1000);\
             INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) \
             VALUES('source-1','upload-1','finance_bank_statement','statement-1','bank_statement','object-1',1,'proof.pdf','application/pdf',10,repeat('a',64),'user-1',1000,'company','application/pdf','available',1000,1000),\
             ('source-2','upload-2','finance_bank_statement','statement-2','bank_statement','object-2',1,'proof2.pdf','application/pdf',10,repeat('b',64),'user-1',1000,'company','application/pdf','available',1000,1000);\
             INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) \
             VALUES('set-1','company','finance_bank_statement','statement-1','record','bank_statement',3,1,'internal','{}',1,10,'draft','user-1',1000,1000),\
             ('set-2','company','finance_bank_statement','statement-2','record','bank_statement',3,1,'internal','{}',1,10,'draft','user-1',1000,1000);\
             INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) \
             VALUES('link-1','set-1','source-1','draft','user-1',1000,4102444800000),\
             ('link-2','set-2','source-2','draft','user-1',1000,4102444800000);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    struct BankPgBind {
        actor: erpx_files_server::public::finance_attachment_command::FinanceAttachmentActor,
        key: erpx_platform_shared_server::public::CommandKey,
        company: String,
        target_id: String,
        link_id: String,
    }

    impl BankPgBind {
        fn new(target_id: &str, link_id: &str, key: &str, permissions: Vec<String>) -> Self {
            Self {
                actor: erpx_files_server::public::finance_attachment_command::FinanceAttachmentActor {
                    user_id: "user-1".into(),
                    assignment_id: "grant-1".into(),
                    company_id: "company".into(),
                    role: "finance_writer".into(),
                    scope_kind: "company".into(),
                    permissions,
                },
                key: erpx_platform_shared_server::public::CommandKey::new(key).unwrap(),
                company: "company".into(),
                target_id: target_id.into(),
                link_id: link_id.into(),
            }
        }

        fn view(&self, now: i64) -> erpx_files_server::public::finance_attachment_command::FinanceAttachmentCommand<'_> {
            erpx_files_server::public::finance_attachment_command::FinanceAttachmentCommand {
                actor: &self.actor,
                command: &self.key,
                company_id: &self.company,
                target_type: BANK_STATEMENT_TARGET,
                target_id: &self.target_id,
                expected_version: 3,
                link_ids: std::slice::from_ref(&self.link_id),
                now,
            }
        }
    }

    async fn bank_pg_run<T, F>(
        pool: &super::DatabasePool,
        work: F,
    ) -> Result<T, super::PgTransactionError<BusinessError>>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(&'a mut sqlx::PgConnection) -> super::PgWorkFuture<'a, T, BusinessError> + Send,
    {
        super::PgUnitOfWork::new(pool.clone())
            .run_once::<T, BusinessError, _>(super::TransactionOptions::default(), work)
            .await
    }

    fn bank_pg_denied<T: std::fmt::Debug>(result: &Result<T, super::PgTransactionError<BusinessError>>) -> &'static str {
        match result {
            Err(super::PgTransactionError::Business(error)) => error.code,
            _ => panic!("expected an owner denial, got {result:?}"),
        }
    }

    async fn bank_pg_count(pool: &super::DatabasePool, query: &'static str) -> i64 {
        sqlx::query_scalar(query)
            .fetch_one(pool.raw())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn bank_statement_bind_commits_replays_and_rolls_back_denials_over_postgres() {
        fixture::with_database(2, |pool| async move {
            use erpx_files_server::public::finance_attachment_command::execute_on_unit;
            use sqlx::Row;
            bank_pg_setup(&pool).await;
            let company = CompanyId::new("company").unwrap();
            let key1 = "bank-statement-bind-0001";
            let key2 = "bank-statement-bind-0002";
            let key3 = "bank-statement-bind-0003";
            let key4 = "bank-statement-bind-0004";

            let happy = bank_pg_run(&pool, {
                let company = company.clone();
                let bind = BankPgBind::new("statement-1", "link-1", key1, vec!["finance.write".into()]);
                move |c| {
                    Box::pin(async move {
                        let source = erpx_files_server::public::field_visit_bind::read_generic_bind_set(c, &company, "set-1").await?;
                        let set = source.data();
                        if !bank_statement_content_fence(&set.target_type, &set.purpose_key, &set.component_kind)
                            || set.expected_version != 3
                        {
                            return Err(bank_statement_bind_changed().into());
                        }
                        execute_on_unit(c, &crate::finance_attachment_binding::FinanceVersionPort, &bind.view(500))
                            .await
                            .map_err(super::PgTransactionError::Business)
                    })
                }
            })
            .await
            .unwrap();
            assert_eq!(happy.set_id, "set-1");
            assert_eq!(happy.link_ids, ["link-1"]);
            assert_eq!(happy.version, 4);
            assert!(happy.changed);
            assert!(!happy.replay);
            assert_eq!(happy.command_id, key1);
            assert_eq!(bank_pg_count(&pool, "SELECT version FROM finance_bank_statements WHERE id='statement-1'").await, 4);
            let set = sqlx::query("SELECT state,bound_at,bound_command_id FROM attachment_sets WHERE id='set-1'")
                .fetch_one(pool.raw()).await.unwrap();
            assert_eq!(set.get::<String, _>("state"), "bound");
            assert_eq!(set.get::<i64, _>("bound_at"), 500);
            assert_eq!(set.get::<String, _>("bound_command_id"), key1);
            let link = sqlx::query("SELECT state,binding_type,binding_id FROM attachment_links WHERE id='link-1'")
                .fetch_one(pool.raw()).await.unwrap();
            assert_eq!(link.get::<String, _>("state"), "bound");
            assert_eq!(link.get::<String, _>("binding_type"), "record_document");
            assert_eq!(link.get::<String, _>("binding_id"), "statement-1");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM command_receipts WHERE command_id=$1").bind(key1).fetch_one(pool.raw()).await.unwrap(), 1, "command_receipts receipt");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_events WHERE command_id=$1").bind(key1).fetch_one(pool.raw()).await.unwrap(), 1, "audit_events receipt");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM outbox_events WHERE command_id=$1").bind(key1).fetch_one(pool.raw()).await.unwrap(), 1, "outbox_events receipt");
            assert_eq!(bank_pg_count(&pool, "SELECT count(*) FROM attachment_events WHERE set_id='set-1' AND action='set.bound'").await, 1);

            let replay = bank_pg_run(&pool, {
                let bind = BankPgBind::new("statement-1", "link-1", key1, vec!["finance.write".into()]);
                move |c| {
                    Box::pin(async move {
                        execute_on_unit(c, &crate::finance_attachment_binding::FinanceVersionPort, &bind.view(501))
                            .await
                            .map_err(super::PgTransactionError::Business)
                    })
                }
            })
            .await
            .unwrap();
            assert!(replay.replay);
            assert_eq!(replay.version, 4);
            assert_eq!(replay.command_id, key1);
            assert_eq!(bank_pg_count(&pool, "SELECT version FROM finance_bank_statements WHERE id='statement-1'").await, 4);
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM command_receipts WHERE command_id=$1").bind(key1).fetch_one(pool.raw()).await.unwrap(), 1);
            assert_eq!(bank_pg_count(&pool, "SELECT count(*) FROM attachment_events WHERE set_id='set-1' AND action='set.bound'").await, 1);

            let wrong_key = bank_pg_run(&pool, {
                let bind = BankPgBind::new("statement-1", "link-1", key2, vec!["finance.write".into()]);
                move |c| {
                    Box::pin(async move {
                        execute_on_unit(c, &crate::finance_attachment_binding::FinanceVersionPort, &bind.view(502))
                            .await
                            .map_err(super::PgTransactionError::Business)
                    })
                }
            })
            .await;
            assert_eq!(bank_pg_denied(&wrong_key), "ATTACHMENT_BINDING_CHANGED");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM command_receipts WHERE command_id=$1").bind(key2).fetch_one(pool.raw()).await.unwrap(), 0);
            assert_eq!(bank_pg_count(&pool, "SELECT version FROM finance_bank_statements WHERE id='statement-1'").await, 4);
            assert_eq!(sqlx::query_scalar::<_, String>("SELECT bound_command_id FROM attachment_sets WHERE id='set-1'").fetch_one(pool.raw()).await.unwrap(), key1);

            let denied = bank_pg_run(&pool, {
                let bind = BankPgBind::new("statement-2", "link-2", key3, vec![]);
                move |c| {
                    Box::pin(async move {
                        execute_on_unit(c, &crate::finance_attachment_binding::FinanceVersionPort, &bind.view(500))
                            .await
                            .map_err(super::PgTransactionError::Business)
                    })
                }
            })
            .await;
            assert_eq!(bank_pg_denied(&denied), "PERMISSION_REQUIRED");
            assert_eq!(bank_pg_count(&pool, "SELECT version FROM finance_bank_statements WHERE id='statement-2'").await, 3);
            assert_eq!(sqlx::query_scalar::<_, String>("SELECT state FROM attachment_sets WHERE id='set-2'").fetch_one(pool.raw()).await.unwrap(), "draft");
            assert_eq!(sqlx::query_scalar::<_, String>("SELECT state FROM attachment_links WHERE id='link-2'").fetch_one(pool.raw()).await.unwrap(), "draft");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM command_receipts WHERE command_id=$1").bind(key3).fetch_one(pool.raw()).await.unwrap(), 0);
            assert_eq!(bank_pg_count(&pool, "SELECT count(*) FROM attachment_events WHERE set_id='set-2'").await, 0);

            let rollback: Result<(), super::PgTransactionError<BusinessError>> = bank_pg_run(&pool, {
                let bind = BankPgBind::new("statement-2", "link-2", key4, vec!["finance.write".into()]);
                move |c| {
                    Box::pin(async move {
                        execute_on_unit(c, &crate::finance_attachment_binding::FinanceVersionPort, &bind.view(500))
                            .await
                            .map_err(super::PgTransactionError::Business)?;
                        Err(BusinessError::new(FailureKind::Conflict, "FORCED_ROLLBACK", "Caller aborts this unit.").into())
                    })
                }
            })
            .await;
            assert_eq!(bank_pg_denied(&rollback), "FORCED_ROLLBACK");
            assert_eq!(bank_pg_count(&pool, "SELECT version FROM finance_bank_statements WHERE id='statement-2'").await, 3);
            assert_eq!(sqlx::query_scalar::<_, String>("SELECT state FROM attachment_sets WHERE id='set-2'").fetch_one(pool.raw()).await.unwrap(), "draft");
            assert_eq!(sqlx::query_scalar::<_, String>("SELECT state FROM attachment_links WHERE id='link-2'").fetch_one(pool.raw()).await.unwrap(), "draft");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM command_receipts WHERE command_id=$1").bind(key4).fetch_one(pool.raw()).await.unwrap(), 0);
            assert_eq!(bank_pg_count(&pool, "SELECT count(*) FROM attachment_events WHERE set_id='set-2'").await, 0);
        })
        .await;
    }
}
