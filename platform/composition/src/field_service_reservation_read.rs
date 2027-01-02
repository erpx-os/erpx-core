//! Private, current-authority Service reservation readback.
use crate::field_service_parts::FieldServicePartsEnvironment;
use erpx_commerce_server::public::field_service_reservation::{
    FieldServiceStockScopeRequest, lock_field_service_stock_scope_sources,
    read_current_field_service_stock_scope,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_field_service_server::public::reservation_read::{
    FieldServiceIssueEvent, FieldServiceReservationRead, FieldServiceReserveEvent,
    FieldServiceReserveResult, FieldServiceStockSnapshot, FieldServiceVisitEvent,
    lock_field_service_reservation_read_sources, read_field_service_issue,
    read_field_service_reservation, read_field_service_visit_by_key,
};
use erpx_identity_access_server::public::{
    DeviceProof,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        SelectedTypedRequest, WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_inventory_server::public::field_service_stock_read::{
    lock_field_service_stock_read_sources, read_field_service_stock,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_workflow_server::public::record_origin::lock_record_origin_sources;
use serde::Serialize;
use sqlx::PgConnection;
use std::sync::Arc;
type Error = PgTransactionError<BusinessError>;
fn denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FIELD_SERVICE_CONFIGURATION_SCOPE_CHANGED",
        "The configured Field Service scope changed.",
    )
}
pub(crate) fn safe(value: i64) -> Result<i64, BusinessError> {
    if !(-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&value) {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "FIELD_SERVICE_READ_LIMIT",
            "The Service source exceeds this bounded read.",
        ));
    }
    Ok(value)
}
pub(crate) fn selected_read_context(
    selected: &erpx_identity_access_server::public::effective_authority::SelectedContextRead,
) -> Result<FieldServiceRenderedContext, BusinessError> {
    let selection = selected.selection();
    let scope = selection.workspace();
    let grant = selection.assignment();
    Ok(FieldServiceRenderedContext {
        user_id: selected.user_id().as_str().into(),
        holding_id: selected.holding_id().as_str().into(),
        company_id: scope.company_id.as_str().into(),
        branch_id: scope.branch_id.as_ref().map(|v| v.as_str().into()),
        department_id: scope.department_id.as_ref().map(|v| v.as_str().into()),
        branch_slug: scope.branch_slug.clone(),
        department_slug: scope.department_slug.clone(),
        assignment_id: grant.id.as_str().into(),
        assignment_version: safe(grant.version)?,
        revision: safe(selection.revision())?,
        role: grant.role.clone(),
        assignment_scope_kind: match grant.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        modules: selected.modules().to_vec(),
        permissions: selected.permissions().to_vec(),
        expires_at: safe(selected.expires_at())?,
    })
}
pub(crate) struct ReplyBudget(pub(crate) usize);
impl std::io::Write for ReplyBudget {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .filter(|n| *n <= 2 * 1024 * 1024)
            .ok_or_else(|| std::io::Error::other("bounded Service reply"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FieldServiceRenderedContext {
    pub user_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub assignment_id: String,
    #[cfg_attr(feature = "contracts", ts(type = "number"))]
    #[cfg_attr(feature="contracts",schema(value_type=i64,minimum=0,maximum=9_007_199_254_740_991_i64))]
    pub assignment_version: i64,
    #[cfg_attr(feature = "contracts", ts(type = "number"))]
    #[cfg_attr(feature="contracts",schema(value_type=i64,minimum=0,maximum=9_007_199_254_740_991_i64))]
    pub revision: i64,
    pub role: String,
    pub assignment_scope_kind: String,
    pub modules: Vec<String>,
    pub permissions: Vec<String>,
    #[cfg_attr(feature = "contracts", ts(type = "number"))]
    #[cfg_attr(feature="contracts",schema(value_type=i64,minimum=0,maximum=9_007_199_254_740_991_i64))]
    pub expires_at: i64,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FieldServiceReservationReadResponse {
    pub context: FieldServiceRenderedContext,
    pub order: FieldServiceReserveResult,
    pub receipt: FieldServiceReserveResult,
    pub event: FieldServiceReserveEvent,
    pub reservation: FieldServiceReservationRead,
    pub stock: FieldServiceStockSnapshot,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FieldServiceIssueReadResponse {
    pub context: FieldServiceRenderedContext,
    pub order: FieldServiceReserveResult,
    pub receipt: FieldServiceReserveResult,
    pub event: FieldServiceIssueEvent,
    pub reservation: FieldServiceReservationRead,
    pub stock: FieldServiceStockSnapshot,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FieldServiceVisitReadResponse {
    pub context: FieldServiceRenderedContext,
    pub order: FieldServiceReserveResult,
    pub receipt: FieldServiceReserveResult,
    pub event: FieldServiceVisitEvent,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FieldServiceBillingReadResponse {
    pub context: FieldServiceRenderedContext,
    pub order: FieldServiceReserveResult,
    pub receipt: FieldServiceReserveResult,
    pub event: FieldServiceVisitEvent,
    pub release: erpx_field_service_server::public::visit::FieldServiceBillingRelease,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FieldServiceAgreementReviewReadResponse {
    pub context: FieldServiceRenderedContext,
    pub receipt: FieldServiceReserveResult,
    pub agreement: FieldServiceReserveResult,
    pub event:
        erpx_field_service_server::public::reservation_read::FieldServiceAgreementReviewEvent,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FieldServiceAgreementCreateReadResponse {
    pub context: FieldServiceRenderedContext,
    pub receipt: FieldServiceReserveResult,
    pub agreement: FieldServiceReserveResult,
    pub event:
        erpx_field_service_server::public::reservation_read::FieldServiceAgreementReviewEvent,
    pub money: erpx_finance_server::public::field_service_agreement_money::AgreementMoneyEvidence,
}
/// Request verification separates immutable create evidence from current state.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FieldServiceRequestReadResponse {
    pub context: FieldServiceRenderedContext,
    pub receipt: erpx_field_service_server::public::reservation_read::FieldServiceRequestResult,
    pub order: erpx_field_service_server::public::reservation_read::FieldServiceRequestOrderRead,
    pub ticket: erpx_field_service_server::public::reservation_read::FieldServiceRequestTicketRead,
    pub event: erpx_field_service_server::public::reservation_read::FieldServiceRequestEvent,
}
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct FieldServiceOrderCreateReadResponse {
    pub context: FieldServiceRenderedContext,
    pub receipt: FieldServiceReserveResult,
    pub order: erpx_field_service_server::public::reservation_read::FieldServiceCreatedOrderRead,
    pub ticket: erpx_field_service_server::public::reservation_read::FieldServiceRequestTicketRead,
    pub event: erpx_field_service_server::public::reservation_read::FieldServiceRequestEvent,
}
pub(crate) fn context(
    current: &AuthorizedWorkContext,
) -> Result<FieldServiceRenderedContext, BusinessError> {
    let selected = current.selection();
    let scope = selected.workspace();
    let grant = selected.assignment();
    Ok(FieldServiceRenderedContext {
        user_id: current.user_id().as_str().into(),
        holding_id: current.holding_id().as_str().into(),
        company_id: scope.company_id.as_str().into(),
        branch_id: scope.branch_id.as_ref().map(|v| v.as_str().into()),
        department_id: scope.department_id.as_ref().map(|v| v.as_str().into()),
        branch_slug: scope.branch_slug.clone(),
        department_slug: scope.department_slug.clone(),
        assignment_id: grant.id.as_str().into(),
        assignment_version: safe(grant.version)?,
        revision: safe(selected.revision())?,
        role: grant.role.clone(),
        assignment_scope_kind: match grant.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        modules: current.modules().to_vec(),
        permissions: current.command_iam_metadata().permissions.clone(),
        expires_at: safe(current.expires_at())?,
    })
}
/// Wrap an applied Project/Generic bind result in the field bind reply
/// shape. The TS dispatcher returned the same `{setId,version,manifest}`.
#[cfg(feature = "existing-business")]
fn applied_bind_response(
    current: &AuthorizedWorkContext,
    result: crate::generic_attachment_bind::GenericBindResult,
) -> Result<crate::field_attachment::FieldAttachmentBindResponse, BusinessError> {
    Ok(crate::field_attachment::FieldAttachmentBindResponse {
        data: crate::field_attachment::FieldAttachmentBindResult {
            set_id: result.set_id,
            version: result.version,
            manifest: crate::field_attachment_bind::manifest(&result.manifest),
        },
        context: context(current)?,
    })
}
#[cfg(feature = "existing-business")]
struct BindIdentifiers;
#[cfg(feature = "existing-business")]
impl erpx_platform_shared_server::public::IdentifierSource for BindIdentifiers {
    fn next(&mut self) -> erpx_platform_shared_server::public::RecordId {
        erpx_platform_shared_server::public::RecordId::new(uuid::Uuid::new_v4().to_string())
            .expect("UUID is a valid record identifier")
    }
}
/// Mirror of the private `files.rs` PMS purchase-mode env gate.
#[cfg(feature = "existing-business")]
fn pms_bind_purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    use PackageEnforcementMode::{Disabled, Enforced, Shadow};
    let mode = match std::env::var("ERPX_PMS_PACKAGE_ENFORCEMENT").as_deref() {
        Ok("disabled") | Err(std::env::VarError::NotPresent) => Disabled,
        Ok("shadow") => Shadow,
        Ok("enforced") => Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != Disabled && std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}
#[derive(Clone)]
struct ReadSources {
    issues: bool,
}
#[derive(Clone)]
struct BillingReadSources;
impl HoldingWorkSourcePreparation for BillingReadSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c).await?;
            lock_record_origin_sources(c).await?;
            erpx_field_service_server::public::reservation_read::lock_field_service_billing_read_sources(c).await?;
            lock_field_service_stock_scope_sources(c).await?;
            lock_field_service_stock_read_sources(c).await
        })
    }
}
#[derive(Clone)]
struct AgreementReadSources;
impl HoldingWorkSourcePreparation for AgreementReadSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c).await?;
            lock_record_origin_sources(c).await?;
            erpx_field_service_server::public::reservation_read::lock_agreement_review_read_sources(
                c,
            )
            .await
        })
    }
}
#[derive(Clone)]
struct AgreementCreateReadSources;
impl HoldingWorkSourcePreparation for AgreementCreateReadSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::field_service_agreement_money::lock_agreement_money_read_sources(c).await?;
            AgreementReadSources.prepare(c).await
        })
    }
}
impl HoldingWorkSourcePreparation for ReadSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c).await?;
            lock_record_origin_sources(c).await?;
            lock_field_service_reservation_read_sources(c).await?;
            lock_field_service_stock_scope_sources(c).await?;
            lock_field_service_stock_read_sources(c).await?;
            if self.issues {
                erpx_inventory_server::public::field_service_consumption_finance::lock_consumption_finance_sources(c).await?;
            }
            Ok(())
        })
    }
}
#[derive(Clone)]
pub struct FieldServiceReservationReadConfiguration {
    holding: HoldingId,
    company: CompanyId,
    catalogue: Arc<CommercialCatalogue>,
    issues: bool,
    workspace: bool,
    attachment: Option<bool>,
    attachment_bind: Option<bool>,
    attachment_journal_binds: bool,
    project_bind: Option<(CompanyId, Arc<CommercialCatalogue>)>,
    attachment_companies: Option<std::collections::BTreeSet<CompanyId>>,
    work: bool,
    source_record: Option<crate::field_service_source_record::SourceRecordMode>,
    detail: bool,
    requests: bool,
    order_creates: bool,
    visits: bool,
    completions: bool,
    recoveries: bool,
    cancellations: bool,
    billings: bool,
    agreement_reviews: bool,
    agreement_creates: bool,
    parts_posting_setup: bool,
    parts_prerequisites: bool,
    stock_setup: bool,
    #[cfg(feature = "field-service-http")]
    initial_count: Option<(
        crate::service_initial_physical_stock::ServiceInitialPhysicalStockEnvironment,
        crate::service_initial_physical_stock::CountBindingFeatures,
    )>,
}
impl FieldServiceReservationReadConfiguration {
    pub fn new(
        environment: FieldServicePartsEnvironment,
        holding: HoldingId,
        company: CompanyId,
        catalogue: Arc<CommercialCatalogue>,
    ) -> Result<Self, BusinessError> {
        if matches!(environment, FieldServicePartsEnvironment::Production) {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "FIELD_SERVICE_PRODUCTION_COMPOSITION_UNAVAILABLE",
                "Field Service production release is not available.",
            ));
        }
        Ok(Self {
            holding,
            company,
            catalogue,
            issues: false,
            workspace: false,
            attachment: None,
            attachment_bind: None,
            attachment_journal_binds: false,
            project_bind: None,
            attachment_companies: None,
            work: false,
            source_record: None,
            detail: false,
            requests: false,
            order_creates: false,
            visits: false,
            completions: false,
            recoveries: false,
            cancellations: false,
            billings: false,
            agreement_reviews: false,
            agreement_creates: false,
            parts_posting_setup: false,
            parts_prerequisites: false,
            stock_setup: false,
            #[cfg(feature = "field-service-http")]
            initial_count: None,
        })
    }
    pub fn with_parts_posting_setup(mut self) -> Self {
        self.parts_posting_setup = true;
        self
    }
    pub fn with_stock_setup(mut self) -> Self {
        self.stock_setup = true;
        self
    }
    /// Explicit private development opt-in. The environment and file policy
    /// come from trusted runtime configuration, never HTTP request fields.
    #[cfg(feature = "field-service-http")]
    pub fn with_initial_count(
        mut self,
        files: crate::service_initial_physical_stock::CountBindingFeatures,
    ) -> Self {
        self.initial_count = Some((
            crate::service_initial_physical_stock::ServiceInitialPhysicalStockEnvironment::new(
                erpx_pms_server::public::initial_count_modules::InitialCountModuleMode::Development,
                "private-development-initial-count".into(),
                None,
            ),
            files,
        ));
        self
    }
    pub fn with_parts_prerequisites(mut self) -> Self {
        self.parts_prerequisites = true;
        self
    }
    pub fn with_detail(mut self) -> Self {
        self.detail = true;
        self
    }
    pub fn with_source_record(
        mut self,
        mode: crate::field_service_source_record::SourceRecordMode,
    ) -> Self {
        self.source_record = Some(mode);
        self
    }
    pub fn with_work(mut self) -> Self {
        self.work = true;
        self
    }
    pub fn with_attachment_binds(mut self, read_only: bool) -> Self {
        self.attachment_bind = Some(read_only);
        self
    }
    /// Opt in to the financeJournal arm of the attachment-set bind
    /// dispatcher. Without it the arm fails closed, mirroring the TS
    /// dispatcher's unconfigured native finance writer.
    pub fn with_attachment_journal_binds(mut self, enabled: bool) -> Self {
        self.attachment_journal_binds = enabled;
        self
    }
    /// Native Projects bind port for the Project arm of the bind
    /// dispatcher, mirroring `FilesService::with_project_bind`.
    pub fn with_project_bind(
        mut self,
        company: CompanyId,
        catalogue: Arc<CommercialCatalogue>,
    ) -> Self {
        self.project_bind = Some((company, catalogue));
        self
    }
    pub fn with_attachments(mut self, read_only: bool) -> Self {
        self.attachment = Some(read_only);
        self
    }
    pub fn with_field_attachment_companies(
        mut self,
        companies: std::collections::BTreeSet<CompanyId>,
    ) -> Self {
        self.attachment_companies = Some(companies);
        self
    }
    fn attachment_company_allowed(&self, company: &CompanyId) -> bool {
        self.attachment_companies
            .as_ref()
            .map_or(company == &self.company, |allowed| {
                allowed.contains(company)
            })
    }
    pub fn with_workspace(mut self) -> Self {
        self.workspace = true;
        self
    }
    pub fn with_billings(mut self) -> Self {
        self.billings = true;
        self
    }
    pub fn with_cancellations(mut self) -> Self {
        self.cancellations = true;
        self
    }
    pub fn with_agreement_reviews(mut self) -> Self {
        self.agreement_reviews = true;
        self
    }
    pub fn with_agreement_creates(mut self) -> Self {
        self.agreement_creates = true;
        self
    }
    pub fn with_recoveries(mut self) -> Self {
        self.recoveries = true;
        self
    }
    pub fn with_completions(mut self) -> Self {
        self.completions = true;
        self
    }
    pub fn with_visits(mut self) -> Self {
        self.visits = true;
        self
    }
    pub fn with_order_creates(mut self) -> Self {
        self.order_creates = true;
        self
    }
    pub fn with_requests(mut self) -> Self {
        self.requests = true;
        self
    }
    pub fn with_issues(mut self) -> Self {
        self.issues = true;
        self
    }
    pub fn company_id(&self) -> &CompanyId {
        &self.company
    }
}
pub struct FieldServiceReservationReadService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    config: FieldServiceReservationReadConfiguration,
    clock: Arc<C>,
}
/// Run the Field status projection with the same selected actor and file unit.
pub(crate) async fn read_field_attachment_status_in_unit<C: Clock>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    config: &FieldServiceReservationReadConfiguration,
    clock: &C,
    id: &str,
) -> Result<crate::field_attachment::FieldAttachmentStatusResponse, Error> {
    let read_only = config
        .attachment
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
    let company = &current.selection().workspace().company_id;
    if current.holding_id() != &config.holding || !config.attachment_company_allowed(company) {
        return Err(denied().into());
    }
    current.require_permission("records.read")?;
    if !current
        .modules()
        .iter()
        .any(|module| module == "field_service")
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "MODULE_UNAVAILABLE",
            "This module is unavailable for the current role.",
        )
        .into());
    }
    crate::field_attachment::status(
        c,
        &crate::field_attachment::AttachmentContext {
            actor: current,
            holding: &config.holding,
            company,
            catalogue: &config.catalogue,
            clock,
        },
        id,
        read_only,
    )
    .await
}

/// Run the Field owner mutation on a caller-held, typed attachment unit.
pub(crate) async fn withdraw_field_attachment_in_unit<C: Clock>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    config: &FieldServiceReservationReadConfiguration,
    clock: &C,
    id: &str,
    key: &str,
    reason: &str,
) -> Result<(), Error> {
    let company = &current.selection().workspace().company_id;
    if current.holding_id() != &config.holding || !config.attachment_company_allowed(company) {
        return Err(denied().into());
    }
    if config.attachment != Some(false) {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "ATTACHMENTS_READ_ONLY",
            "Attachment intake is disabled during rollback. Existing clean bound evidence remains readable.",
        ).into());
    }
    current.require_permission("records.write")?;
    current.require_permission("records.read")?;
    if !current
        .modules()
        .iter()
        .any(|module| module == "field_service")
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "MODULE_UNAVAILABLE",
            "This module is unavailable for the current role.",
        )
        .into());
    }
    crate::field_attachment::withdraw(
        c,
        &crate::field_attachment::AttachmentContext {
            actor: current,
            holding: &config.holding,
            company,
            catalogue: &config.catalogue,
            clock,
        },
        id,
        key,
        reason,
    )
    .await
}

impl<C: Clock + Send + Sync + 'static> FieldServiceReservationReadService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        config: FieldServiceReservationReadConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            config,
            clock,
        }
    }
    pub async fn operations_workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<serde_json::Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(
            self.config.source_record,
            Some(crate::field_service_source_record::SourceRecordMode::Enforced)
        ) {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        crate::field_operations_command::read_selected_field_operations_workspace(
            &self.authorizer,
            host,
            proof,
            input,
            crate::field_collaboration_command::FieldCollaborationTarget {
                holding: self.config.holding.clone(),
                company: self.config.company.clone(),
                clock: self.clock.clone(),
                catalogue: self.config.catalogue.clone(),
            },
        )
        .await
    }
    pub async fn operations_root_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: Result<String, BusinessError>,
        body: axum::body::Body,
    ) -> Result<serde_json::Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(
            self.config.source_record,
            Some(crate::field_service_source_record::SourceRecordMode::Enforced)
        ) {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        crate::field_operations_command::execute_selected_field_operations_http(
            &self.authorizer,
            host,
            proof,
            input,
            crate::field_collaboration_command::FieldCollaborationTarget {
                holding: self.config.holding.clone(),
                company: self.config.company.clone(),
                clock: self.clock.clone(),
                catalogue: self.config.catalogue.clone(),
            },
            key,
            None,
            body,
        )
        .await
    }
    pub async fn operations_read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
    ) -> Result<serde_json::Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(
            self.config.source_record,
            Some(crate::field_service_source_record::SourceRecordMode::Enforced)
        ) {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        crate::field_operations_command::read_selected_field_operations(
            &self.authorizer,
            host,
            proof,
            input,
            crate::field_collaboration_command::FieldCollaborationTarget {
                holding: self.config.holding.clone(),
                company: self.config.company.clone(),
                clock: self.clock.clone(),
                catalogue: self.config.catalogue.clone(),
            },
            id,
        )
        .await
    }
    pub async fn operations_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
        key: Result<String, BusinessError>,
        body: axum::body::Body,
    ) -> Result<serde_json::Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(
            self.config.source_record,
            Some(crate::field_service_source_record::SourceRecordMode::Enforced)
        ) {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        crate::field_operations_command::execute_selected_field_operations_http(
            &self.authorizer,
            host,
            proof,
            input,
            crate::field_collaboration_command::FieldCollaborationTarget {
                holding: self.config.holding.clone(),
                company: self.config.company.clone(),
                clock: self.clock.clone(),
                catalogue: self.config.catalogue.clone(),
            },
            key,
            Some(id),
            body,
        )
        .await
    }
    pub async fn support_read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
    ) -> Result<crate::field_support_read::FieldSupportReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(
            self.config.source_record,
            Some(crate::field_service_source_record::SourceRecordMode::Enforced)
        ) {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        crate::field_support_read::read_selected_field_support(
            &self.authorizer,
            host,
            proof,
            input,
            crate::field_collaboration_command::FieldCollaborationTarget {
                holding: self.config.holding.clone(),
                company: self.config.company.clone(),
                clock: self.clock.clone(),
                catalogue: self.config.catalogue.clone(),
            },
            id,
        )
        .await
    }
    fn inbox_sources(&self) -> crate::field_inbox_read::InboxSources {
        #[cfg(feature = "field-service-http")]
        let initial_count = self
            .config
            .initial_count
            .as_ref()
            .map(|(environment, _)| environment.clone());
        #[cfg(not(feature = "field-service-http"))]
        let initial_count = None;
        crate::field_inbox_read::InboxSources { initial_count }
    }
    pub async fn inbox_state<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
        key: Result<String, BusinessError>,
        body: axum::body::Body,
    ) -> Result<serde_json::Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(
            self.config.source_record,
            Some(crate::field_service_source_record::SourceRecordMode::Enforced)
        ) {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        crate::field_inbox_command::execute_selected_field_inbox_http(
            &self.authorizer,
            host,
            proof,
            input,
            crate::field_collaboration_command::FieldCollaborationTarget {
                holding: self.config.holding.clone(),
                company: self.config.company.clone(),
                clock: self.clock.clone(),
                catalogue: self.config.catalogue.clone(),
            },
            self.inbox_sources(),
            id,
            key,
            body,
        )
        .await
    }
    pub async fn executive_evidence<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request: erpx_field_service_server::public::executive_evidence::FieldEvidenceRequest,
        action: erpx_field_service_server::public::executive_evidence::EvidenceAction,
    ) -> Result<crate::field_executive_read::FieldExecutiveReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(
            self.config.source_record,
            Some(crate::field_service_source_record::SourceRecordMode::Enforced)
        ) {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        crate::field_executive_evidence::read_selected_field_evidence(
            &self.authorizer,
            host,
            proof,
            input,
            crate::field_collaboration_command::FieldCollaborationTarget {
                holding: self.config.holding.clone(),
                company: self.config.company.clone(),
                clock: self.clock.clone(),
                catalogue: self.config.catalogue.clone(),
            },
            request,
            action,
        )
        .await
    }
    pub async fn executive_read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: erpx_field_service_server::public::executive::FieldExecutiveQuery,
    ) -> Result<crate::field_executive_read::FieldExecutiveReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(
            self.config.source_record,
            Some(crate::field_service_source_record::SourceRecordMode::Enforced)
        ) {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        crate::field_executive_read::read_selected_field_executive(
            &self.authorizer,
            host,
            proof,
            input,
            crate::field_collaboration_command::FieldCollaborationTarget {
                holding: self.config.holding.clone(),
                company: self.config.company.clone(),
                clock: self.clock.clone(),
                catalogue: self.config.catalogue.clone(),
            },
            query,
        )
        .await
    }
    pub async fn inbox_candidates<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: erpx_collaboration_server::public::field_inbox::FieldInboxQuery,
    ) -> Result<crate::field_inbox_read::FieldInboxReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(
            self.config.source_record,
            Some(crate::field_service_source_record::SourceRecordMode::Enforced)
        ) {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        crate::field_inbox_read::read_selected_field_inbox(
            &self.authorizer,
            host,
            proof,
            input,
            crate::field_collaboration_command::FieldCollaborationTarget {
                holding: self.config.holding.clone(),
                company: self.config.company.clone(),
                clock: self.clock.clone(),
                catalogue: self.config.catalogue.clone(),
            },
            self.inbox_sources(),
            query,
        )
        .await
    }
    pub async fn collaboration_read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<crate::field_collaboration_read::FieldCollaborationReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(
            self.config.source_record,
            Some(crate::field_service_source_record::SourceRecordMode::Enforced)
        ) {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        crate::field_collaboration_read::read_selected_field_collaboration(
            &self.authorizer,
            host,
            proof,
            input,
            crate::field_collaboration_command::FieldCollaborationTarget {
                holding: self.config.holding.clone(),
                company: self.config.company.clone(),
                clock: self.clock.clone(),
                catalogue: self.config.catalogue.clone(),
            },
        )
        .await
    }
    pub async fn collaboration_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: Result<String, BusinessError>,
        body: axum::body::Body,
    ) -> Result<serde_json::Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !matches!(
            self.config.source_record,
            Some(crate::field_service_source_record::SourceRecordMode::Enforced)
        ) {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        crate::field_collaboration_command::execute_selected_field_collaboration_http(
            &self.authorizer,
            host,
            proof,
            input,
            crate::field_collaboration_command::FieldCollaborationTarget {
                holding: self.config.holding.clone(),
                company: self.config.company.clone(),
                clock: self.clock.clone(),
                catalogue: self.config.catalogue.clone(),
            },
            key,
            body,
        )
        .await
    }
    pub fn registered_setup_companies(&self) -> bool {
        #[cfg(feature = "field-service-http")]
        {
            self.config.initial_count.is_some()
        }
        #[cfg(not(feature = "field-service-http"))]
        {
            false
        }
    }
    fn setup_company_ownership(&self) -> crate::service_company_ownership::ServiceCompanyOwnership {
        if self.registered_setup_companies() {
            crate::service_company_ownership::ServiceCompanyOwnership::RegisteredHolding
        } else {
            self.config.company.clone().into()
        }
    }
    pub fn company_id(&self) -> &CompanyId {
        &self.config.company
    }
    pub fn registered_attachment_companies(&self) -> bool {
        self.config.attachment_companies.is_some()
    }
    #[cfg(feature = "field-service-http")]
    pub async fn initial_count_read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        request: Input,
        route: crate::service_initial_physical_stock_transport::ServiceInitialCountReadRoute,
    ) -> Result<
        crate::service_initial_physical_stock_contracts::ServiceInitialCountReadResponse,
        Error,
    >
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let (environment, files_features) =
            self.config.initial_count.as_ref().ok_or_else(denied)?;
        crate::service_initial_physical_stock_transport::read_selected_service_initial_count(
            &self.authorizer,
            host,
            proof,
            request,
            crate::service_initial_physical_stock_transport::ServiceInitialCountTarget {
                holding: self.config.holding.clone(),
                company:
                    crate::service_company_ownership::ServiceCompanyOwnership::RegisteredHolding,
                clock: self.clock.clone(),
                environment: environment.clone(),
                files_features: files_features.clone(),
            },
            route,
        )
        .await
    }
    #[cfg(feature = "field-service-http")]
    pub async fn initial_count_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        request: Input,
        command: crate::service_initial_physical_stock_transport::ServiceInitialCountTransportCommand,
    ) -> Result<
        crate::service_initial_physical_stock_contracts::ServiceInitialCountCommandResponse,
        Error,
    >
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let (environment, files_features) =
            self.config.initial_count.as_ref().ok_or_else(denied)?;
        crate::service_initial_physical_stock_transport::execute_selected_service_initial_count(
            &self.authorizer,
            host,
            proof,
            request,
            crate::service_initial_physical_stock_transport::ServiceInitialCountTarget {
                holding: self.config.holding.clone(),
                company:
                    crate::service_company_ownership::ServiceCompanyOwnership::RegisteredHolding,
                clock: self.clock.clone(),
                environment: environment.clone(),
                files_features: files_features.clone(),
            },
            command,
        )
        .await
    }
    pub async fn parts_posting_setup<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        request: Input,
    ) -> Result<crate::service_parts_posting_setup::ServicePostingReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.parts_posting_setup {
            return Err(denied().into());
        }
        crate::service_parts_posting_setup::read_selected_service_posting_setup(
            &self.authorizer,
            host,
            proof,
            request,
            crate::service_parts_posting_setup::ServicePostingTarget {
                holding: self.config.holding.clone(),
                company: self.setup_company_ownership(),
                clock: self.clock.clone(),
                environment:
                    crate::service_parts_posting_setup::ServicePostingEnvironment::Development,
            },
        )
        .await
    }
    pub async fn customer_preparation<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        request: Input,
    ) -> Result<crate::service_customer_preparation::ServiceCustomerReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.stock_setup {
            return Err(denied().into());
        }
        crate::service_customer_preparation::read_selected_service_customer(
            &self.authorizer,
            host,
            proof,
            request,
            crate::service_parts_posting_setup::ServicePostingTarget {
                holding: self.config.holding.clone(),
                company: self.setup_company_ownership(),
                clock: self.clock.clone(),
                environment:
                    crate::service_parts_posting_setup::ServicePostingEnvironment::Development,
            },
        )
        .await
    }
    pub async fn customer_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        request: Input,
        command: crate::service_customer_preparation::ServiceCustomerTransportCommand,
    ) -> Result<crate::service_customer_preparation::ServiceCustomerCommandResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.stock_setup {
            return Err(denied().into());
        }
        crate::service_customer_preparation::execute_selected_service_customer(
            &self.authorizer,
            host,
            proof,
            request,
            crate::service_parts_posting_setup::ServicePostingTarget {
                holding: self.config.holding.clone(),
                company: self.setup_company_ownership(),
                clock: self.clock.clone(),
                environment:
                    crate::service_parts_posting_setup::ServicePostingEnvironment::Development,
            },
            command,
        )
        .await
    }
    pub async fn stock_setup<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        request: Input,
    ) -> Result<crate::service_stock_setup::ServiceStockReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.stock_setup {
            return Err(denied().into());
        }
        crate::service_stock_setup::read_selected_service_stock(
            &self.authorizer,
            host,
            proof,
            request,
            crate::service_parts_posting_setup::ServicePostingTarget {
                holding: self.config.holding.clone(),
                company: self.setup_company_ownership(),
                clock: self.clock.clone(),
                environment:
                    crate::service_parts_posting_setup::ServicePostingEnvironment::Development,
            },
        )
        .await
    }
    pub async fn stock_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        request: Input,
        command: crate::service_stock_setup::ServiceStockTransportCommand,
    ) -> Result<crate::service_stock_setup::ServiceStockCommandResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.stock_setup {
            return Err(denied().into());
        }
        crate::service_stock_setup::execute_selected_service_stock(
            &self.authorizer,
            host,
            proof,
            request,
            crate::service_parts_posting_setup::ServicePostingTarget {
                holding: self.config.holding.clone(),
                company: self.setup_company_ownership(),
                clock: self.clock.clone(),
                environment:
                    crate::service_parts_posting_setup::ServicePostingEnvironment::Development,
            },
            command,
        )
        .await
    }
    pub async fn parts_prerequisites<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        request: Input,
    ) -> Result<crate::service_parts_prerequisite_setup::ServicePrerequisitesReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.parts_prerequisites {
            return Err(denied().into());
        }
        crate::service_parts_prerequisite_setup::read_selected_service_prerequisites(
            &self.authorizer,
            host,
            proof,
            request,
            crate::service_parts_posting_setup::ServicePostingTarget {
                holding: self.config.holding.clone(),
                company: self.setup_company_ownership(),
                clock: self.clock.clone(),
                environment:
                    crate::service_parts_posting_setup::ServicePostingEnvironment::Development,
            },
        )
        .await
    }
    pub async fn parts_prerequisite_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        request: Input,
        command: crate::service_parts_prerequisite_setup::ServicePrerequisiteTransportCommand,
    ) -> Result<crate::service_parts_prerequisite_setup::ServicePrerequisiteCommandResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.parts_prerequisites {
            return Err(denied().into());
        }
        crate::service_parts_prerequisite_setup::execute_selected_service_prerequisite(
            &self.authorizer,
            host,
            proof,
            request,
            crate::service_parts_posting_setup::ServicePostingTarget {
                holding: self.config.holding.clone(),
                company: self.setup_company_ownership(),
                clock: self.clock.clone(),
                environment:
                    crate::service_parts_posting_setup::ServicePostingEnvironment::Development,
            },
            command,
        )
        .await
    }
    pub async fn parts_posting_command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        request: Input,
        command: crate::service_parts_posting_setup::ServicePostingTransportCommand,
    ) -> Result<crate::service_parts_posting_setup::ServicePostingCommandResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.parts_posting_setup {
            return Err(denied().into());
        }
        crate::service_parts_posting_setup::execute_selected_service_posting_setup(
            &self.authorizer,
            host,
            proof,
            request,
            crate::service_parts_posting_setup::ServicePostingTarget {
                holding: self.config.holding.clone(),
                company: self.setup_company_ownership(),
                clock: self.clock.clone(),
                environment:
                    crate::service_parts_posting_setup::ServicePostingEnvironment::Development,
            },
            command,
        )
        .await
    }
    pub async fn read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        order: String,
        reservation: String,
    ) -> Result<FieldServiceReservationReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.config.company.clone();
        let input = move || {
            let mut selection = input()?;
            if selection.company_id != company {
                return Err(denied());
            }
            selection.mutation = false;
            Ok(selection)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("field_service".into()),
                    destination: "service/orders".into(),
                    api: true,
                },
                ReadSources { issues: false },
                move |c, current| {
                    let config = config.clone();
                    let clock = clock.clone();
                    let order = order.clone();
                    let reservation = reservation.clone();
                    Box::pin(async move {
                        if current.holding_id() != &config.holding
                            || current.selection().workspace().company_id != config.company
                        {
                            return Err(denied().into());
                        }
                        current.require_permission("records.read")?;
                        let purchase = PgCompanyPurchaseReader::new(
                            config.holding.clone(),
                            config.company.clone(),
                            c,
                            &config.catalogue,
                        )
                        .inspect(
                            &PurchaseRequest {
                                capabilities: vec![
                                    "service.orders".into(),
                                    "service.parts-assets".into(),
                                ],
                                purpose: CapabilityPurpose::History,
                                mode: PackageEnforcementMode::Enforced,
                            },
                            clock.now(),
                        )
                        .await?;
                        purchase.require_allowed()?;
                        let source = read_field_service_reservation(
                            c,
                            current,
                            order.as_str(),
                            reservation.as_str(),
                        )
                        .await?;
                        let part = source.reservation();
                        let stock_scope = read_current_field_service_stock_scope(
                            c,
                            FieldServiceStockScopeRequest {
                                company_id: config.company.clone(),
                                branch_id: source.branch_id().to_owned(),
                                warehouse_id: part.warehouse_id.clone(),
                                product_id: part.product_id.clone(),
                            },
                        )
                        .await?
                        .ok_or_else(denied)?;
                        let stock =
                            read_field_service_stock(c, &part.warehouse_id, &part.product_id)
                                .await?
                                .ok_or_else(denied)?;
                        let s = stock.data();
                        let reply = FieldServiceReservationReadResponse {
                            context: context(current)?,
                            order: source.order().clone(),
                            receipt: source.receipt().clone(),
                            event: source.event(),
                            reservation: part.clone(),
                            stock: FieldServiceStockSnapshot {
                                warehouse_id: s.warehouse_id.clone(),
                                product_id: s.product_id.clone(),
                                quantity_milli: s.quantity_milli,
                                version: s.version,
                            },
                        };
                        let mut reply_budget = ReplyBudget(0);
                        serde_json::to_writer(&mut reply_budget, &reply).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "FIELD_SERVICE_READ_LIMIT",
                                "The Service source exceeds this bounded read.",
                            )
                        })?;
                        source
                            .require_current(
                                c,
                                current,
                                (2 * 1024 * 1024_usize).saturating_sub(reply_budget.0),
                            )
                            .await?;
                        stock_scope.require_current(c).await?;
                        stock.require_current(c).await?;
                        PgCompanyPurchaseReader::new(
                            config.holding.clone(),
                            config.company.clone(),
                            c,
                            &config.catalogue,
                        )
                        .revalidate(&purchase.witness, clock.now())
                        .await?
                        .require_allowed()?;
                        if clock.now().get() >= current.expires_at() {
                            return Err(denied().into());
                        }
                        Ok(reply)
                    })
                },
            )
            .await
    }
    pub async fn read_agreement_review<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: String,
    ) -> Result<FieldServiceAgreementReviewReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.agreement_reviews {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        let company = self.config.company.clone();
        let input = move || {
            let mut v = input()?;
            if v.company_id != company {
                return Err(denied());
            }
            v.mutation = false;
            Ok(v)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer.execute_with_sources_deferred(
            host, proof, input,
            WorkAuthorizationRequest { permission: "records.read".into(), module: Some("field_service".into()), destination: "service/orders".into(), api: true },
            AgreementReadSources,
            move |c, current| {
                let config = config.clone(); let clock = clock.clone(); let key = key.clone();
                Box::pin(async move {
                    if current.holding_id() != &config.holding || current.selection().workspace().company_id != config.company { return Err(denied().into()); }
                    let source = erpx_field_service_server::public::reservation_read::read_agreement_review_by_key(c,current,&key).await?;
                    let mut caps = vec!["service.orders".into(), "service.agreements".into()];
                    if source.has_asset() { caps.push("service.parts-assets".into()); }
                    let purchase = PgCompanyPurchaseReader::new(config.holding.clone(),config.company.clone(),c,&config.catalogue)
                        .inspect(&PurchaseRequest { capabilities:caps, purpose:CapabilityPurpose::History, mode:PackageEnforcementMode::Enforced },clock.now()).await?;
                    purchase.require_allowed()?;
                    let reply = FieldServiceAgreementReviewReadResponse { context:context(current)?, agreement:source.agreement().clone(),receipt:source.receipt().clone(),event:source.event().clone() };
                    let mut budget=ReplyBudget(0);
                    serde_json::to_writer(&mut budget,&reply).map_err(|_|BusinessError::new(FailureKind::Unavailable,"FIELD_SERVICE_READ_LIMIT","The Service source exceeds this bounded read."))?;
                    source.require_current(c,current).await?;
                    PgCompanyPurchaseReader::new(config.holding.clone(),config.company.clone(),c,&config.catalogue).revalidate(&purchase.witness,clock.now()).await?.require_allowed()?;
                    if clock.now().get()>=current.expires_at(){return Err(denied().into());}
                    Ok(reply)
                })
            }
        ).await
    }
    pub async fn read_agreement_create<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: String,
    ) -> Result<FieldServiceAgreementCreateReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.agreement_creates {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        let company = self.config.company.clone();
        let input = move || {
            let mut v = input()?;
            if v.company_id != company {
                return Err(denied());
            }
            v.mutation = false;
            Ok(v)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer.execute_with_sources_deferred(
            host, proof, input,
            WorkAuthorizationRequest { permission: "records.read".into(), module: Some("field_service".into()), destination: "service/orders".into(), api: true },
            AgreementCreateReadSources,
            move |c, current| {
                let config = config.clone(); let clock = clock.clone(); let key = key.clone();
                Box::pin(async move {
                    if current.holding_id() != &config.holding || current.selection().workspace().company_id != config.company { return Err(denied().into()); }
                    let source = erpx_field_service_server::public::reservation_read::read_agreement_create_by_key(c,current,&key).await?;
                    let mut caps = vec!["service.orders".into(), "service.agreements".into()];
                    if source.has_asset() { caps.push("service.parts-assets".into()); }
                    let purchase = PgCompanyPurchaseReader::new(config.holding.clone(),config.company.clone(),c,&config.catalogue)
                        .inspect(&PurchaseRequest { capabilities:caps, purpose:CapabilityPurpose::History, mode:PackageEnforcementMode::Enforced },clock.now()).await?;
                    purchase.require_allowed()?;
                    let money = erpx_finance_server::public::field_service_agreement_money::read_agreement_money(c,&config.company,&source.agreement().id).await?.ok_or_else(denied)?;
                    let reply = FieldServiceAgreementCreateReadResponse { context:context(current)?, agreement:source.agreement().clone(),receipt:source.receipt().clone(),event:source.event().clone(),money:money.evidence().clone() };
                    let mut budget=ReplyBudget(0);
                    serde_json::to_writer(&mut budget,&reply).map_err(|_|BusinessError::new(FailureKind::Unavailable,"FIELD_SERVICE_READ_LIMIT","The Service source exceeds this bounded read."))?;
                    source.require_current(c,current).await?;
                    money.require_current(c).await?;
                    PgCompanyPurchaseReader::new(config.holding.clone(),config.company.clone(),c,&config.catalogue).revalidate(&purchase.witness,clock.now()).await?.require_allowed()?;
                    if clock.now().get()>=current.expires_at(){return Err(denied().into());}
                    Ok(reply)
                })
            }
        ).await
    }
    pub async fn read_detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
    ) -> Result<crate::field_service_detail::FieldServiceOrderDetailResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.detail {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        let company = self.config.company.clone();
        let input = move || {
            let mut v = input()?;
            if v.company_id != company {
                return Err(denied());
            }
            v.mutation = false;
            Ok(v)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("field_service".into()),
                    destination: "service/orders".into(),
                    api: true,
                },
                crate::field_service_detail::DetailSources,
                move |c, current| {
                    let config = config.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &config.holding
                            || current.selection().workspace().company_id != config.company
                        {
                            return Err(denied().into());
                        }
                        current.require_permission("records.read")?;
                        crate::field_service_detail::build_detail(
                            c,
                            current,
                            &config.holding,
                            &config.company,
                            &config.catalogue,
                            clock.as_ref(),
                            &id,
                        )
                        .await
                    })
                },
            )
            .await
    }
    pub async fn read_workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<crate::field_service_workspace::FieldServiceWorkspaceResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.workspace {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        let company = self.config.company.clone();
        let input = move || {
            let mut v = input()?;
            if v.company_id != company {
                return Err(denied());
            }
            v.mutation = false;
            Ok(v)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("field_service".into()),
                    destination: "service/orders".into(),
                    api: true,
                },
                crate::field_service_workspace::WorkspaceSources,
                move |c, current| {
                    let config = config.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &config.holding
                            || current.selection().workspace().company_id != config.company
                        {
                            return Err(denied().into());
                        }
                        current.require_permission("records.read")?;
                        crate::field_service_workspace::build_workspace(
                            c,
                            current,
                            &config.holding,
                            &config.company,
                            &config.catalogue,
                            clock.as_ref(),
                        )
                        .await
                    })
                },
            )
            .await
    }
    pub async fn read_source_record<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
        expected: Option<f64>,
    ) -> Result<crate::field_service_source_record::FieldServiceSourceRecordResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let mode = self
            .config
            .source_record
            .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
        let company = self.config.company.clone();
        let input = move || {
            let mut v = input()?;
            if v.company_id != company {
                return Err(denied());
            }
            v.mutation = false;
            Ok(v)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("field_service".into()),
                    destination: "service/orders".into(),
                    api: true,
                },
                crate::field_service_source_record::SourceRecordSources,
                move |c, current| {
                    let config = config.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &config.holding
                            || current.selection().workspace().company_id != config.company
                        {
                            return Err(denied().into());
                        }
                        current.require_permission("records.read")?;
                        crate::field_service_source_record::read(
                            c,
                            &crate::field_service_source_record::SourceRecordContext {
                                purchase_locks: None,
                                actor: current,
                                holding: &config.holding,
                                company: &config.company,
                                catalogue: &config.catalogue,
                                clock: clock.as_ref(),
                            },
                            &id,
                            expected,
                            mode,
                        )
                        .await
                    })
                },
            )
            .await
    }
    pub async fn read_work<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<crate::field_service_workspace::FieldServiceWorkResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.work {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        let company = self.config.company.clone();
        let input = move || {
            let mut v = input()?;
            if v.company_id != company {
                return Err(denied());
            }
            v.mutation = false;
            Ok(v)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("field_service".into()),
                    destination: "service/orders".into(),
                    api: true,
                },
                crate::field_service_workspace::WorkspaceSources,
                move |c, current| {
                    let config = config.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &config.holding
                            || current.selection().workspace().company_id != config.company
                        {
                            return Err(denied().into());
                        }
                        current.require_permission("records.read")?;
                        crate::field_service_workspace::build_work(
                            c,
                            current,
                            &config.holding,
                            &config.company,
                            &config.catalogue,
                            clock.as_ref(),
                        )
                        .await
                    })
                },
            )
            .await
    }
    pub async fn attachment_status<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
    ) -> Result<crate::field_attachment::FieldAttachmentStatusResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.config
            .attachment
            .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
        let input_config = self.config.clone();
        let input = move || {
            let mut v = input()?;
            if !input_config.attachment_company_allowed(&v.company_id) {
                return Err(denied());
            }
            v.mutation = false;
            Ok(v)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_typed_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("field_service".into()),
                    destination: "service/orders".into(),
                    api: true,
                },
                crate::field_attachment::FieldAttachmentReadSources,
                move |c, current, _fence| {
                    let config = config.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        read_field_attachment_status_in_unit(
                            c,
                            current,
                            &config,
                            clock.as_ref(),
                            &id,
                        )
                        .await
                    })
                },
            )
            .await
    }
    pub async fn attachment_withdraw<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
        key: String,
        body: axum::body::Body,
    ) -> Result<(), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let input_config = self.config.clone();
        let input = move || {
            let mut v = input()?;
            if !input_config.attachment_company_allowed(&v.company_id) {
                return Err(denied());
            }
            v.mutation = true;
            Ok(v)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        let body = Arc::new(tokio::sync::Mutex::new(Some(body)));
        let cached = Arc::new(tokio::sync::OnceCell::<Option<Vec<u8>>>::new());
        let ingress_config = config.clone();
        let result=self.authorizer.execute_with_selected_typed_transport_ingress_deferred(
            SelectedTypedRequest{host,proof,input,access:WorkAuthorizationRequest{permission:"records.write".into(),module:Some("field_service".into()),destination:"service/orders".into(),api:true},preparation:crate::field_attachment::FieldAttachmentReadSources},
              move |selected:&erpx_identity_access_server::public::effective_authority::SelectedWorkIngress<'_>| -> erpx_identity_access_server::public::effective_authority::SelectedIngressFuture<String,BusinessError> {
                let valid=selected.holding_id()==&ingress_config.holding && ingress_config.attachment_company_allowed(selected.company_id());let read_only=ingress_config.attachment!=Some(false);let body=body.clone();let cached=cached.clone();
                Box::pin(async move {if !valid{return Err(denied())}let bytes=cached.get_or_init(||async{let body=body.lock().await.take()?;axum::body::to_bytes(body,2*1024*1024).await.ok().map(|b|b.to_vec())}).await.as_ref().ok_or_else(||BusinessError::new(FailureKind::InvalidInput,"VALIDATION_FAILED","A withdrawal reason is required."))?;let reason=crate::field_attachment::normalize_reason(bytes)?;if read_only{return Err(BusinessError::new(FailureKind::Unavailable,"ATTACHMENTS_READ_ONLY","Attachment intake is disabled during rollback. Existing clean bound evidence remains readable."))}Ok(reason)})
              },
              |_reason:&String,error:BusinessError|Err(error),
              move |c, current, reason: String, _fence| {
                  let config = config.clone();
                  let clock = clock.clone();
                  let id = id.clone();
                  let key = key.clone();
                  Box::pin(async move {
                      withdraw_field_attachment_in_unit(
                          c, current, &config, clock.as_ref(), &id, &key, &reason,
                      )
                      .await?;
                      Ok(Ok(()))
                  })
              }
        ).await?;
        result.map_err(Into::into)
    }
    pub async fn attachment_bind<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        id: String,
        key: String,
        body: axum::body::Body,
    ) -> Result<crate::field_attachment::FieldAttachmentBindResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let input_config = self.config.clone();
        let input = move || {
            let mut v = input()?;
            if !input_config.attachment_company_allowed(&v.company_id) {
                return Err(denied());
            }
            v.mutation = true;
            Ok(v)
        };
        let config = self.config.clone();
        let ingress_config = config.clone();
        let clock = self.clock.clone();
        let body = Arc::new(tokio::sync::Mutex::new(Some(body)));
        let cached = Arc::new(tokio::sync::OnceCell::<Option<Vec<u8>>>::new());
        let result=self.authorizer.execute_with_selected_typed_transport_ingress_deferred(SelectedTypedRequest{host,proof,input,access:WorkAuthorizationRequest{permission:"records.read".into(),module:None,destination:"service/orders".into(),api:true},preparation:crate::field_attachment_bind::BindSources},
         move|selected:&erpx_identity_access_server::public::effective_authority::SelectedWorkIngress<'_>| -> erpx_identity_access_server::public::effective_authority::SelectedIngressFuture<i64,BusinessError>{let valid=selected.holding_id()==&ingress_config.holding&&ingress_config.attachment_company_allowed(selected.company_id());let read_only=ingress_config.attachment_bind!=Some(false);let body=body.clone();let cached=cached.clone();Box::pin(async move{if !valid{return Err(denied())}let bytes=cached.get_or_init(||async{let body=body.lock().await.take()?;axum::body::to_bytes(body,2*1024*1024).await.ok().map(|v|v.to_vec())}).await.as_ref().ok_or_else(||BusinessError::invalid("VALIDATION_FAILED","Invalid record document bind."))?;let version=crate::field_attachment_bind::normalize_version(bytes)?;if read_only{return Err(BusinessError::new(FailureKind::Unavailable,"ATTACHMENTS_READ_ONLY","Attachment intake is disabled during rollback. Existing clean bound evidence remains readable."))}Ok(version)})},
         |_version:&i64,error:BusinessError|Err(error),
         move|c,current,expected:i64,fence|{
           let config=config.clone();let clock=clock.clone();let id=id.clone();let key=key.clone();
           Box::pin(async move{
             if current.holding_id()!=&config.holding||!config.attachment_company_allowed(&current.selection().workspace().company_id){return Err(denied().into())}
             let company=current.selection().workspace().company_id.clone();
             #[cfg(feature="existing-business")]
             {
             // Mirror the TS bind dispatcher: the shared-bind routing
             // inspection selects the owner; this handler must authorize
             // and bind in that owner's arm, never guess from the set id.
             let routing=crate::field_attachment_link_routing::inspect_bind_set_routing(c,&company,&id).await?;
             match routing.route(){
               crate::field_attachment_link_routing::BindSetRoute::FinanceJournal=>{
                 #[cfg(any(feature="existing-business",feature="finance-field-write"))]
                 {
                   if !config.attachment_journal_binds{
                     return Err(BusinessError::new(FailureKind::Unavailable,"NATIVE_FINANCE_FILES_NOT_CONFIGURED","Field visit files are unavailable.").into());
                   }
                   // This configuration is Development-only by construction
                   // (`new` rejects Production), so the journal environment
                   // is Development; the selected Company chooses the config.
                   let journal_config=crate::finance_journal_create::FinanceJournalCreateConfiguration::new(crate::finance_journal_environment::FinanceJournalEnvironment::Development,config.holding.clone(),company.clone(),config.catalogue.clone())?;
                   let result=crate::finance_field_journal_files_bind::bind(c,current,&journal_config,clock.as_ref(),&id,&key,expected).await?;
                   routing.require_current(c).await?;
                   Ok(Ok(result))
                 }
                 #[cfg(not(any(feature="existing-business",feature="finance-field-write")))]
                 {
                   let _=&routing;
                   Err(BusinessError::new(FailureKind::Unavailable,"NATIVE_FINANCE_FILES_NOT_CONFIGURED","Field visit files are unavailable.").into())
                 }
               }
               crate::field_attachment_link_routing::BindSetRoute::Field=>{
                 if !current.modules().iter().any(|module|module=="field_service"){return Err(BusinessError::new(FailureKind::Forbidden,"MODULE_UNAVAILABLE","This module is unavailable for the current role.").into())}
                 let ctx=crate::field_attachment::AttachmentContext{actor:current,holding:&config.holding,company:&company,catalogue:&config.catalogue,clock:clock.as_ref()};
                 let result=crate::field_attachment_bind::bind(c,&ctx,fence,&id,&key,expected).await?;
                 routing.require_current(c).await?;
                 Ok(Ok(result))
               }
               crate::field_attachment_link_routing::BindSetRoute::FinancePayment=>Err(BusinessError::new(FailureKind::Unavailable,"NATIVE_SERVICE_PAYMENT_REQUIRED","Bind this evidence through the current payment confirmation.").into()),
               crate::field_attachment_link_routing::BindSetRoute::Project=>{
                 // Applied arm, mirroring shared-bind in files.rs: the
                 // Project owner binds in this unit when its port is
                 // configured; unconfigured fails closed 503.
                 let unavailable=||BusinessError::new(FailureKind::Unavailable,"NATIVE_PROJECTS_UNAVAILABLE","The native Projects service is unavailable.");
                 let (configured_company,catalogue)=config.project_bind.as_ref().ok_or_else(unavailable)?;
                 if current.beta()&&!erpx_identity_access_server::public::work_admission::beta_destination_allowed("projects",true){
                   return Err(BusinessError::new(FailureKind::Forbidden,"BETA_CAPABILITY_UNAVAILABLE","This capability is not part of the public beta.").into());
                 }
                 if !current.modules().iter().any(|module|module=="projects"){
                   return Err(BusinessError::new(FailureKind::Forbidden,"MODULE_UNAVAILABLE","This module is unavailable for the current role.").into());
                 }
                 let response=crate::projects::ProjectsService::<C>::bind_project_attachment_in_unit(c,current,clock.as_ref(),crate::projects::BindProjectAttachmentInput{holding:&config.holding,company:configured_company,catalogue,set_id:&id,expected_version:expected,key:&key}).await.map_err(|error|->Error{match error{PgTransactionError::Business(error)if error.kind==FailureKind::NotFound=>BusinessError::new(FailureKind::NotFound,"NOT_FOUND","Project not found in this scope.").into(),PgTransactionError::Business(error)if error.kind!=FailureKind::Unavailable=>error.into(),_=>unavailable().into()}})?;
                 routing.require_current(c).await?;
                 let result:crate::generic_attachment_bind::GenericBindResult=serde_json::from_value(response.data).map_err(|_|unavailable())?;
                 if result.set_id!=id||expected.checked_add(1)!=Some(result.version)||result.manifest.is_empty()||result.manifest.len()>100{
                   return Err(unavailable().into());
                 }
                 Ok(Ok(applied_bind_response(current,result)?))
               }
               crate::field_attachment_link_routing::BindSetRoute::Generic=>{
                 // Native-generic owners (Brand/Pms) apply in this unit;
                 // retained generic and missing sets keep the TS 409.
                 if routing.native_generic_owner().is_none(){
                   return Err(BusinessError::new(FailureKind::Conflict,"ATTACHMENT_SET_CHANGED","The attachment set routing source changed.").into());
                 }
                 erpx_files_server::public::attachment_features::require_attachments_v2()?;
                 let mode=if matches!(routing.native_generic_owner(),Some(crate::field_attachment_link_routing::NativeGenericBindOwner::BrandPublication)|Some(crate::field_attachment_link_routing::NativeGenericBindOwner::GenericRecord)){PackageEnforcementMode::Disabled}else{pms_bind_purchase_mode()?};
                 let purchases=crate::generic_attachment_bind::PmsAttachmentPurchases{catalogue:&config.catalogue,mode};
                 let mut identifiers=BindIdentifiers;
                 let outcome=crate::generic_attachment_bind::bind_ready_shared_generic_in_unit(crate::generic_attachment_bind::BindReadyShared { connection: c, current, clock: clock.as_ref(), identifiers: &mut identifiers, purchases, set_id: &id, key: &key, expected }).await?;
                 match outcome{
                   crate::generic_attachment_bind::SharedGenericBindOutcome::Applied(result)=>{
                     routing.require_current(c).await?;
                     Ok(Ok(applied_bind_response(current,result)?))
                   }
                   crate::generic_attachment_bind::SharedGenericBindOutcome::Retained{..}=>Err(BusinessError::new(FailureKind::Conflict,"FILES_BIND_SET_ROUTE_CHANGED","The attachment set routing source changed.").into()),
                 }
               }
             }
             }
             #[cfg(not(feature="existing-business"))]
             {
               let ctx=crate::field_attachment::AttachmentContext{actor:current,holding:&config.holding,company:&company,catalogue:&config.catalogue,clock:clock.as_ref()};
               Ok(Ok(crate::field_attachment_bind::bind(c,&ctx,fence,&id,&key,expected).await?))
             }
           })
         }
       ).await?;
        result.map_err(Into::into)
    }
    pub async fn read_visit<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: String,
    ) -> Result<FieldServiceVisitReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.visits
            && !self.config.completions
            && !self.config.recoveries
            && !self.config.cancellations
        {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        let company = self.config.company.clone();
        let input = move || {
            let mut v = input()?;
            if v.company_id != company {
                return Err(denied());
            }
            v.mutation = false;
            Ok(v)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("field_service".into()),
                    destination: "service/orders".into(),
                    api: true,
                },
                ReadSources { issues: false },
                move |c, current| {
                    let config = config.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &config.holding
                            || current.selection().workspace().company_id != config.company
                        {
                            return Err(denied().into());
                        }
                        let source = read_field_service_visit_by_key(c, current, &key).await?;
                        let allowed = match source.event().action.as_str() {
                            "complete" => config.completions,
                            "exception" | "resume" => config.recoveries,
                            "cancel" => config.cancellations,
                            _ => config.visits,
                        };
                        if !allowed {
                            return Err(BusinessError::new(
                                FailureKind::NotFound,
                                "NOT_FOUND",
                                "Not found.",
                            )
                            .into());
                        }
                        let mut caps = vec!["service.orders".into()];
                        match source.event().action.as_str() {
                            "cancel" => {}
                            "schedule" | "dispatch" => caps.push("service.dispatch".into()),
                            _ => caps.push("service.visits".into()),
                        }
                        if source.has_asset() {
                            caps.push("service.parts-assets".into());
                        }
                        let purchase = PgCompanyPurchaseReader::new(
                            config.holding.clone(),
                            config.company.clone(),
                            c,
                            &config.catalogue,
                        )
                        .inspect(
                            &PurchaseRequest {
                                capabilities: caps,
                                purpose: CapabilityPurpose::History,
                                mode: PackageEnforcementMode::Enforced,
                            },
                            clock.now(),
                        )
                        .await?;
                        purchase.require_allowed()?;
                        let reply = FieldServiceVisitReadResponse {
                            context: context(current)?,
                            order: source.order().clone(),
                            receipt: source.receipt().clone(),
                            event: source.event().clone(),
                        };
                        let mut budget = ReplyBudget(0);
                        serde_json::to_writer(&mut budget, &reply).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "FIELD_SERVICE_READ_LIMIT",
                                "The Service source exceeds this bounded read.",
                            )
                        })?;
                        source.require_current(c, current).await?;
                        PgCompanyPurchaseReader::new(
                            config.holding.clone(),
                            config.company.clone(),
                            c,
                            &config.catalogue,
                        )
                        .revalidate(&purchase.witness, clock.now())
                        .await?
                        .require_allowed()?;
                        if clock.now().get() >= current.expires_at() {
                            return Err(denied().into());
                        }
                        Ok(reply)
                    })
                },
            )
            .await
    }
    pub async fn read_billing<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: String,
    ) -> Result<FieldServiceBillingReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.billings {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        let company = self.config.company.clone();
        let input = move || {
            let mut v = input()?;
            if v.company_id != company {
                return Err(denied());
            }
            v.mutation = false;
            Ok(v)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("field_service".into()),
                    destination: "service/orders".into(),
                    api: true,
                },
                BillingReadSources,
                move |c, current| {
                    let config = config.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &config.holding
                            || current.selection().workspace().company_id != config.company
                        {
                            return Err(denied().into());
                        }
                        let source = erpx_field_service_server::public::reservation_read::read_field_service_billing_by_key(c, current, &key).await?;
                        let mut caps = vec!["service.orders".into(), "service.billing".into(), "finance.service-invoice".into()];
                        if source.has_asset() { caps.push("service.parts-assets".into()); }
                        let purchase = PgCompanyPurchaseReader::new(
                            config.holding.clone(),
                            config.company.clone(),
                            c,
                            &config.catalogue,
                        )
                        .inspect(
                            &PurchaseRequest {
                                capabilities: caps,
                                purpose: CapabilityPurpose::History,
                                mode: PackageEnforcementMode::Enforced,
                            },
                            clock.now(),
                        )
                        .await?;
                        purchase.require_allowed()?;
                        let reply = FieldServiceBillingReadResponse {
                            context: context(current)?,
                            order: source.visit().order().clone(),
                            receipt: source.visit().receipt().clone(),
                            event: source.visit().event().clone(),
                            release: source.release().clone(),
                        };
                        let mut budget = ReplyBudget(0);
                        serde_json::to_writer(&mut budget, &reply).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "FIELD_SERVICE_READ_LIMIT",
                                "The Service source exceeds this bounded read.",
                            )
                        })?;
                        source.require_current(c, current).await?;
                        PgCompanyPurchaseReader::new(
                            config.holding.clone(),
                            config.company.clone(),
                            c,
                            &config.catalogue,
                        )
                        .revalidate(&purchase.witness, clock.now())
                        .await?
                        .require_allowed()?;
                        if clock.now().get() >= current.expires_at() {
                            return Err(denied().into());
                        }
                        Ok(reply)
                    })
                },
            )
            .await
    }
    pub async fn read_issue<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        order: String,
        key: String,
    ) -> Result<FieldServiceIssueReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        if !self.config.issues {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        let company = self.config.company.clone();
        let input = move || {
            let mut selection = input()?;
            if selection.company_id != company {
                return Err(denied());
            }
            selection.mutation = false;
            Ok(selection)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("field_service".into()),
                    destination: "service/orders".into(),
                    api: true,
                },
                ReadSources { issues: true },
                move |c, current| {
                    let config = config.clone();
                    let clock = clock.clone();
                    let order = order.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &config.holding
                            || current.selection().workspace().company_id != config.company
                        {
                            return Err(denied().into());
                        }
                        current.require_permission("records.read")?;
                        let purchase = PgCompanyPurchaseReader::new(
                            config.holding.clone(),
                            config.company.clone(),
                            c,
                            &config.catalogue,
                        )
                        .inspect(
                            &PurchaseRequest {
                                capabilities: vec![
                                    "service.orders".into(),
                                    "service.parts-assets".into(),
                                ],
                                purpose: CapabilityPurpose::History,
                                mode: PackageEnforcementMode::Enforced,
                            },
                            clock.now(),
                        )
                        .await?;
                        purchase.require_allowed()?;
                        let source = read_field_service_issue(c, current, &order, &key).await?;
                        let part = source.reservation().reservation();
                        let consumption = erpx_inventory_server::public::field_service_consumption_finance::read_field_service_consumption_finance(
                            c, &config.holding, &config.company, &source.event().consumption_id
                        ).await?.ok_or_else(denied)?;
                        let facts = consumption.facts();
                        let event = source.event();
                        if facts.order_id != order || facts.source_version != event.version || facts.creator_user_id != event.actor_id
                            || facts.journal_id != event.journal_id || facts.quantity_milli != event.quantity_milli
                            || facts.value_minor != event.cost_minor || facts.warehouse_id != part.warehouse_id
                            || facts.product_id != part.product_id || facts.branch_id != source.reservation().branch_id()
                        { return Err(denied().into()); }
                        let stock_scope = read_current_field_service_stock_scope(
                            c,
                            FieldServiceStockScopeRequest {
                                company_id: config.company.clone(),
                                branch_id: source.reservation().branch_id().to_owned(),
                                warehouse_id: part.warehouse_id.clone(),
                                product_id: part.product_id.clone(),
                            },
                        )
                        .await?
                        .ok_or_else(denied)?;
                        let stock =
                            read_field_service_stock(c, &part.warehouse_id, &part.product_id)
                                .await?
                                .ok_or_else(denied)?;
                        let s = stock.data();
                        let reply = FieldServiceIssueReadResponse {
                            context: context(current)?,
                            order: source.reservation().order().clone(),
                            receipt: source.receipt().clone(),
                            event: source.event().clone(),
                            reservation: part.clone(),
                            stock: FieldServiceStockSnapshot {
                                warehouse_id: s.warehouse_id.clone(),
                                product_id: s.product_id.clone(),
                                quantity_milli: s.quantity_milli,
                                version: s.version,
                            },
                        };
                        let mut reply_budget = ReplyBudget(0);
                        serde_json::to_writer(&mut reply_budget, &reply).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "FIELD_SERVICE_READ_LIMIT",
                                "The Service source exceeds this bounded read.",
                            )
                        })?;
                        source
                            .require_current(
                                c,
                                current,
                                (2 * 1024 * 1024_usize).saturating_sub(reply_budget.0),
                            )
                            .await?;
                        consumption.require_current(c).await?;
                        stock_scope.require_current(c).await?;
                        stock.require_current(c).await?;
                        PgCompanyPurchaseReader::new(
                            config.holding.clone(),
                            config.company.clone(),
                            c,
                            &config.catalogue,
                        )
                        .revalidate(&purchase.witness, clock.now())
                        .await?
                        .require_allowed()?;
                        if clock.now().get() >= current.expires_at() {
                            return Err(denied().into());
                        }
                        Ok(reply)
                    })
                },
            )
            .await
    }
    pub async fn read_request<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: String,
    ) -> Result<FieldServiceRequestReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        use erpx_assets_server::public::field_service_reference::read_current_field_service_physical_asset;
        use erpx_field_service_server::public::{
            request_agreement::read_service_request_agreement_history,
            request_order::read_service_request_order,
            reservation_read::{
                FieldServiceRequestEvent, FieldServiceRequestOrderRead, FieldServiceRequestResult,
                FieldServiceRequestTicketRead,
            },
        };
        use erpx_finance_server::public::field_service_customer::read_current_field_service_physical_customer;
        use erpx_support_server::public::field_service_request::read_service_intake;
        use erpx_workflow_server::public::record_origin::{
            RawRecordOriginRequest, read_raw_record_origin_result_with_limit,
            verify_raw_record_origin,
        };
        if !self.config.requests {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        erpx_platform_shared_server::public::CommandKey::new(key.clone())?;
        let company = self.config.company.clone();
        let input = move || {
            let mut selection = input()?;
            if selection.company_id != company {
                return Err(denied());
            }
            selection.mutation = false;
            Ok(selection)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("field_service".into()),
                    destination: "service/orders".into(),
                    api: true,
                },
                crate::field_service_parts::FieldServicePartsSourcePreparation,
                move |c, current| {
                    let config = config.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &config.holding
                            || current.selection().workspace().company_id != config.company
                        {
                            return Err(denied().into());
                        }
                        current.require_permission("records.read")?;
                        let order = read_service_request_order(c, current, &key)
                            .await?
                            .ok_or_else(denied)?;
                        let ticket = read_service_intake(c, &config.company, &key)
                            .await?
                            .ok_or_else(denied)?;
                        let o = order.facts();
                        let t = ticket.facts();
                        if o.order_id != t.order_id
                            || o.ticket_id != t.ticket_id
                            || o.agreement_id != t.agreement_id
                            || o.agreement_version != t.agreement_version
                            || o.actor_id != t.actor_id
                            || o.event_status != if o.scheduled_at.is_some() { "scheduled" } else { "open" }
                            || o.initial_at != t.initial_at || o.issue != t.initial_issue || o.technician_id != t.initial_owner
                        {
                            return Err(denied().into());
                        }
                        let agreement = read_service_request_agreement_history(
                            c,
                            current,
                            &o.agreement_id,
                        )
                        .await?
                        .ok_or_else(denied)?;
                        let a = agreement.facts();
                        if a.branch_id.as_str()!=o.branch_id || a.department_id.as_deref()!=o.department_id.as_deref() || a.customer_id.as_str() != t.customer_id || a.branch_id.as_str() != t.branch_id || a.department_id.as_deref() != t.department_id.as_deref() {
                            return Err(denied().into());
                        }
                        let customer =
                            read_current_field_service_physical_customer(c, &config.company, &a.customer_id)
                                .await?
                                .ok_or_else(denied)?;
                        let db_now: i64=sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint").fetch_one(&mut *c).await?;
                        let technician = erpx_identity_access_server::public::field_service_assignment::inspect_field_service_raw_assignment(c, erpx_identity_access_server::public::field_service_assignment::FieldServiceRawAssignmentRequest { company_id:config.company.clone(),user_id:o.current_technician_id.clone(),branch_id:a.branch_id.clone(),department_id:a.department_id.clone(),permission:erpx_identity_access_server::public::field_service_assignment::FieldServiceAssignmentPermission::Write },TimestampMillis::new(db_now)).await?;
                        let person = erpx_people_payroll_server::public::field_service_worker::inspect_field_service_people_reference(c,&config.company,&o.current_technician_id).await?;
                        let asset = if let Some(id) = &a.asset_id {
                            let v = read_current_field_service_physical_asset(
                                c,
                                &config.holding,
                                &config.company,
                                id,
                            )
                            .await?
                            .ok_or_else(denied)?;
                            if v.facts().branch_id != a.branch_id {
                                return Err(denied().into());
                            }
                            Some(v)
                        } else {
                            None
                        };
                        let mut caps =
                            vec!["service.orders".into(), "support.source-ticket".into()];
                        if asset.is_some() {
                            caps.push("service.parts-assets".into());
                        }
                        let mut purchases = PgCompanyPurchaseReader::new(
                            config.holding.clone(),
                            config.company.clone(),
                            c,
                            &config.catalogue,
                        );
                        let purchase = purchases
                            .inspect(
                                &PurchaseRequest {
                                    capabilities: caps,
                                    purpose: CapabilityPurpose::History,
                                    mode: PackageEnforcementMode::Enforced,
                                },
                                clock.now(),
                            )
                            .await?
                            .require_allowed()?
                            .clone();
                        let (origin, result) = read_raw_record_origin_result_with_limit(
                            c,
                            RawRecordOriginRequest {
                                command_key: key.clone(),
                                operation: "field.order.request".into(),
                                record_id: o.order_id.clone(),
                                creator_user_id: o.actor_id.clone(),
                                company_id: config.company.clone(),
                            },
                            1024 * 1024,
                        )
                        .await?
                        .ok_or_else(denied)?;
                        let result_id = result
                            .property("id")?
                            .and_then(|v| v.string_utf8_storage().ok().flatten())
                            .ok_or_else(denied)?;
                        let result_ticket = result
                            .property("ticketId")?
                            .and_then(|v| v.string_utf8_storage().ok().flatten())
                            .ok_or_else(denied)?;
                        let status = result
                            .property("status")?
                            .and_then(|v| v.string_utf8_storage().ok().flatten())
                            .ok_or_else(denied)?;
                        let version = result
                            .property("version")?
                            .and_then(|v| v.as_str().parse::<i64>().ok())
                            .ok_or_else(denied)?;
                        if result_id != o.order_id
                            || result_ticket != o.ticket_id
                            || status != o.event_status
                            || version != 1
                        {
                            return Err(denied().into());
                        }
                        let reply = FieldServiceRequestReadResponse {
                            context: context(current)?,
                            receipt: FieldServiceRequestResult {
                                id: result_id,
                                ticket_id: result_ticket,
                                status,
                                version,
                            },
                            order: FieldServiceRequestOrderRead {
                                id: o.order_id.clone(),
                                ticket_id: o.ticket_id.clone(),
                                agreement_id: o.agreement_id.clone(),
                                agreement_version: o.agreement_version,
                                customer_id: t.customer_id.clone(),
                                status: o.status.clone(),
                                version: o.version,
                            },
                            ticket: FieldServiceRequestTicketRead {
                                id: t.ticket_id.clone(),
                                status: t.status.clone(),
                                version: t.version,
                            },
                            event: FieldServiceRequestEvent {
                                actor_id: o.actor_id.clone(),
                                status: o.event_status.clone(),
                                version: 1,
                                issue: o.issue.clone(),
                                site: o.site.clone(),
                                technician_id: o.technician_id.clone(),
                                scheduled_at: o.scheduled_at,
                            },
                        };
                        let mut budget = ReplyBudget(0);
                        serde_json::to_writer(&mut budget, &reply).map_err(|_| {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "FIELD_SERVICE_READ_LIMIT",
                                "The Service source exceeds this bounded read.",
                            )
                        })?;
                        order.require_current(c, current, &key).await?;
                        ticket.require_current(c, &config.company, &key).await?;
                        ticket.require_initial_schedule(c,&key,o.scheduled_at,o.initial_at).await?;
                        agreement.require_current(c, current).await?;
                        customer.require_current(c).await?;
                        let db_now:i64=sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint").fetch_one(&mut *c).await?;
                        technician.require_current(c,TimestampMillis::new(db_now)).await?; person.require_current(c).await?;
                        if let Some(v) = asset {
                            v.require_current(c).await?;
                        }
                        verify_raw_record_origin(c, &origin).await?;
                        PgCompanyPurchaseReader::new(
                            config.holding.clone(),
                            config.company.clone(),
                            c,
                            &config.catalogue,
                        )
                        .revalidate(&purchase, clock.now())
                        .await?
                        .require_allowed()?;
                        if clock.now().get() >= current.expires_at() {
                            return Err(denied().into());
                        }
                        Ok(reply)
                    })
                },
            )
            .await
    }
    pub async fn read_created_order<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: String,
    ) -> Result<FieldServiceOrderCreateReadResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        use erpx_assets_server::public::field_service_reference::read_current_field_service_physical_asset;
        use erpx_field_service_server::public::{
            request_agreement::read_service_request_agreement_history,
            request_order::read_service_request_order,
            reservation_read::{
                FieldServiceCreatedOrderRead, FieldServiceRequestEvent,
                FieldServiceRequestTicketRead,
            },
        };
        use erpx_finance_server::public::field_service_customer::read_current_field_service_physical_customer;
        use erpx_support_server::public::field_service_existing_ticket::read_existing_service_ticket;
        use erpx_workflow_server::public::record_origin::{
            RawRecordOriginRequest, read_raw_record_origin_result_with_limit,
            verify_raw_record_origin,
        };
        if !self.config.order_creates {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        erpx_platform_shared_server::public::CommandKey::new(key.clone())?;
        let company = self.config.company.clone();
        let input = move || {
            let mut v = input()?;
            if v.company_id != company {
                return Err(denied());
            }
            v.mutation = false;
            Ok(v)
        };
        let config = self.config.clone();
        let clock = self.clock.clone();
        self.authorizer.execute_with_sources_deferred(host,proof,input,WorkAuthorizationRequest{permission:"records.read".into(),module:Some("field_service".into()),destination:"service/orders".into(),api:true},crate::field_service_parts::FieldServicePartsSourcePreparation,move|c,current|{let config=config.clone();let clock=clock.clone();let key=key.clone();Box::pin(async move{
   if current.holding_id()!=&config.holding||current.selection().workspace().company_id!=config.company{return Err(denied().into());}current.require_permission("records.read")?;
   let order=read_service_request_order(c,current,&key).await?.ok_or_else(denied)?;let o=order.facts();
   let ticket=read_existing_service_ticket(c,&config.company,&o.ticket_id).await?.ok_or_else(denied)?;let t=ticket.facts();
   let agreement=read_service_request_agreement_history(c,current,&o.agreement_id).await?.ok_or_else(denied)?;let a=agreement.facts();
   if o.branch_id!=t.branch_id.as_str()||o.department_id.as_deref()!=t.department_id.as_deref()||a.branch_id!=t.branch_id||a.department_id!=t.department_id||a.customer_id!=t.customer_id||t.version<o.ticket_version||a.asset_id.as_ref().is_some_and(|v|Some(v.as_str())!=o.asset_id.as_deref())||o.event_status!=if o.scheduled_at.is_some(){"scheduled"}else{"open"}{return Err(denied().into());}
   let customer=read_current_field_service_physical_customer(c,&config.company,&a.customer_id).await?.ok_or_else(denied)?;
   let asset=if let Some(id)=o.asset_id.as_ref().filter(|v|!v.is_empty()){let v=read_current_field_service_physical_asset(c,&config.holding,&config.company,id).await?.ok_or_else(denied)?;if v.facts().branch_id!=a.branch_id{return Err(denied().into());}Some(v)}else{None};
   let db_now:i64=sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint").fetch_one(&mut *c).await?;
   let technician=erpx_identity_access_server::public::field_service_assignment::inspect_field_service_raw_assignment(c,erpx_identity_access_server::public::field_service_assignment::FieldServiceRawAssignmentRequest{company_id:config.company.clone(),user_id:o.current_technician_id.clone(),branch_id:a.branch_id.clone(),department_id:a.department_id.clone(),permission:erpx_identity_access_server::public::field_service_assignment::FieldServiceAssignmentPermission::Write},TimestampMillis::new(db_now)).await?;
   let person=erpx_people_payroll_server::public::field_service_worker::inspect_field_service_people_reference(c,&config.company,&o.current_technician_id).await?;
   let mut caps=vec!["service.orders".into(),"support.source-ticket".into()];if asset.is_some()||a.asset_id.is_some(){caps.push("service.parts-assets".into());}let purchase=PgCompanyPurchaseReader::new(config.holding.clone(),config.company.clone(),c,&config.catalogue).inspect(&PurchaseRequest{capabilities:caps,purpose:CapabilityPurpose::History,mode:PackageEnforcementMode::Enforced},clock.now()).await?.require_allowed()?.clone();
   let (origin,result)=read_raw_record_origin_result_with_limit(c,RawRecordOriginRequest{command_key:key.clone(),operation:"field.order.create".into(),record_id:o.order_id.clone(),creator_user_id:o.actor_id.clone(),company_id:config.company.clone()},1024*1024).await?.ok_or_else(denied)?;
   let id=result.property("id")?.and_then(|v|v.string_utf8_storage().ok().flatten()).ok_or_else(denied)?;let status=result.property("status")?.and_then(|v|v.string_utf8_storage().ok().flatten()).ok_or_else(denied)?;let version=result.property("version")?.and_then(|v|v.as_str().parse::<i64>().ok()).ok_or_else(denied)?;if id!=o.order_id||status!=o.event_status||version!=1{return Err(denied().into());}
   let reply=FieldServiceOrderCreateReadResponse{context:context(current)?,receipt:FieldServiceReserveResult{id,status,version},order:FieldServiceCreatedOrderRead{id:o.order_id.clone(),ticket_id:o.ticket_id.clone(),ticket_version:o.ticket_version,agreement_id:o.agreement_id.clone(),agreement_version:o.agreement_version,customer_id:t.customer_id.as_str().into(),asset_id:o.asset_id.clone(),status:o.status.clone(),version:o.version},ticket:FieldServiceRequestTicketRead{id:t.id.clone(),status:t.status.clone(),version:t.version},event:FieldServiceRequestEvent{actor_id:o.actor_id.clone(),status:o.event_status.clone(),version:1,issue:o.issue.clone(),site:o.site.clone(),technician_id:o.technician_id.clone(),scheduled_at:o.scheduled_at}};
   let mut budget=ReplyBudget(0);serde_json::to_writer(&mut budget,&reply).map_err(|_|BusinessError::new(FailureKind::Unavailable,"FIELD_SERVICE_READ_LIMIT","The Service source exceeds this bounded read."))?;
   order.require_current(c,current,&key).await?;ticket.require_current(c).await?;agreement.require_current(c,current).await?;customer.require_current(c).await?;if let Some(v)=asset{v.require_current(c).await?;}let db_now:i64=sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint").fetch_one(&mut *c).await?;technician.require_current(c,TimestampMillis::new(db_now)).await?;person.require_current(c).await?;verify_raw_record_origin(c,&origin).await?;
   PgCompanyPurchaseReader::new(config.holding.clone(),config.company.clone(),c,&config.catalogue).revalidate(&purchase,clock.now()).await?.require_allowed()?;if clock.now().get()>=current.expires_at(){return Err(denied().into());}Ok(reply)
  })}).await
    }
}

/// Field source fences used by shared withdrawal, excluding the Commercial
/// and Files fences that the shared dispatcher acquires in its own lock order.
#[cfg(feature = "private-field-api")]
pub(crate) async fn lock_shared_withdraw_field_sources(c: &mut PgConnection) -> Result<(), Error> {
    erpx_finance_server::public::field_service_workspace::lock_service_workspace_customers(c)
        .await?;
    erpx_support_server::public::field_service_workspace::lock_service_workspace_tickets(c).await?;
    erpx_assets_server::public::field_service_workspace::lock_service_workspace_assets(c).await?;
    erpx_people_payroll_server::public::field_service_workspace::lock_service_workspace_people(c)
        .await?;
    erpx_identity_access_server::public::field_service_workspace::lock_service_workspace_authority_fenced(c).await?;
    erpx_field_service_server::public::file_source::lock_field_file_sources(c).await
}
