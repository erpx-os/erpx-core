//! Descriptor-driven CRM identity and lead-create intake commands.
//!
//! One Workflow executor serves the five identity actions and lead create:
//! the owner-frozen [`IntakeDescriptor`] supplies operation, record,
//! purpose, capabilities, permissions, canonical input and receipt; this
//! file owns Account session/scope resolution, authority, purchase
//! admission, the retained owner transaction and the ledger call, exactly
//! like the mounted lead/activity commands in `crm.rs`.
use crate::business_http::BusinessScopeSlugs;
use erpx_collaboration_server::public::crm_activity_notification::{
    CrmLeadNotificationFacts, PgCrmLeadNotificationSource, RetainedCrmLeadNotification,
    lock_crm_activity_notifications, prepare_crm_lead_notification,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, PurchaseWitness, current_package_catalogue, lock_commercial_authority_sources,
};
use erpx_crm_server::public::accounts::{
    AccountCreateInput, AccountCreatePlan, AccountLinkFinanceActor, AccountLinkFinanceInput,
    AccountLinkFinancePlan, ContactCreateInput, ContactCreatePlan, GuestLinkInput, GuestLinkPlan,
    GuestSharingInput, GuestSharingPlan, PgCrmAccountCreate, PgCrmIdentityFamily,
    contact_record_id_for_key, guest_link_record_id_for_key, record_id_for_key,
    sharing_event_id_for_key, validate_account_create, validate_account_link_finance,
    validate_contact_create, validate_guest_link, validate_guest_sharing,
};
use erpx_crm_server::public::activity_source::{
    CrmReviewedAccountLinkRequest, CurrentCrmReviewedAccountLink,
    inspect_crm_reviewed_account_link, lock_crm_activity_sources,
    lock_crm_reviewed_account_link_sources,
};
use erpx_crm_server::public::accounts_http::{
    CrmAccountCommandHttpBackend, CrmAccountCommandHttpRequest, CrmAccountCommandHttpTarget,
};
use erpx_crm_server::public::commands_http::{CommandHttpFuture, CrmCommandHttpReply};
use erpx_crm_server::public::intake::{
    CrmPurpose, IntakeDescriptor, require_account_source, require_contact_source,
    require_guest_link_source,
};
use erpx_crm_server::public::leads_intake_http::{
    CrmLeadIntakeHttpBackend, CrmLeadIntakeHttpRequest, CrmLeadIntakeHttpTarget,
};
use erpx_crm_server::public::leads_native::{
    CrmQualificationArgs, LeadActor, LeadChangeInput, LeadCreateInput, LeadCreatePlan,
    OwnedCrmQualificationRetention, PgCrmLeadCommands, QualifiedCrmLeadFacts,
    RetainedCrmLeadCreate, apply_crm_qualification_retained, lead_record_id,
    validate_lead_change, validate_lead_create,
};
use erpx_finance_server::public::field_service_customer::{
    lock_field_service_customer_sources, read_current_field_service_customer,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_identity_access_server::public::sales_recipient::{
    SalesRecipientLockPreparation, SalesRecipientSourceLocks,
};
#[cfg(feature = "existing-business")]
use erpx_sales_server::public::sales_recipient::{
    SalesRecipientRequest as SalesServerRecipientRequest, inspect_sales_recipient,
    prepare_sales_recipient_sources,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    IdentifierSource, RecordId,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandJson, CommandOutcome, PgCommandAuthority,
    PgCommandLedger, PgOwnerCommandEffects, WorkflowOutput, WorkflowRequest,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CRM_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_UNAVAILABLE",
        "The CRM intake command is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn command_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CRM_COMMAND_CHANGED",
        "The CRM command changed. Reload and review before submitting.",
    )
}

fn customer_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CRM_SOURCE_CHANGED",
        "The reviewed customer changed. Reload and review before submitting.",
    )
}

fn source_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CRM_SOURCE_NOT_FOUND",
        "The original CRM source is unavailable in this workspace.",
    )
}

fn command_request_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_COMMAND_REQUEST_INVALID",
        "Use one bounded CRM command.",
    )
}

fn currency_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CRM_CURRENCY_REQUIRED",
        "Configure Company currency before forecasting opportunities.",
    )
}

fn recipient_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CRM_RECIPIENT_REQUIRED",
        "The selected salesperson is not an eligible Sales recipient.",
    )
}

pub struct CrmSalesRecipientRequest {
    pub company_id: CompanyId,
    pub user_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
}

pub trait CrmSalesRecipientPort: Send + Sync {
    fn available(&self) -> bool {
        true
    }
    fn prepare<'a>(
        &'a self,
        c: &'a mut PgConnection,
    ) -> Pin<Box<dyn Future<Output = Result<SalesRecipientLockPreparation<'a>, Error>> + Send + 'a>>;
    fn inspect<'a>(
        &'a self,
        c: &'a mut PgConnection,
        locks: &'a SalesRecipientSourceLocks,
        request: CrmSalesRecipientRequest,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>>;
}

pub struct UnavailableCrmSalesRecipientPort;

impl CrmSalesRecipientPort for UnavailableCrmSalesRecipientPort {
    fn available(&self) -> bool {
        false
    }
    fn prepare<'a>(
        &self,
        _: &'a mut PgConnection,
    ) -> Pin<Box<dyn Future<Output = Result<SalesRecipientLockPreparation<'a>, Error>> + Send + 'a>>
    {
        Box::pin(async { Err(unavailable().into()) })
    }
    fn inspect<'a>(
        &self,
        _: &'a mut PgConnection,
        _: &'a SalesRecipientSourceLocks,
        _: CrmSalesRecipientRequest,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

#[cfg(feature = "existing-business")]
struct SalesServerCrmRecipientPort;

#[cfg(feature = "existing-business")]
impl CrmSalesRecipientPort for SalesServerCrmRecipientPort {
    fn prepare<'a>(
        &self,
        c: &'a mut PgConnection,
    ) -> Pin<Box<dyn Future<Output = Result<SalesRecipientLockPreparation<'a>, Error>> + Send + 'a>>
    {
        Box::pin(async move { prepare_sales_recipient_sources(c).await })
    }
    fn inspect<'a>(
        &self,
        c: &'a mut PgConnection,
        locks: &'a SalesRecipientSourceLocks,
        request: CrmSalesRecipientRequest,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>> {
        Box::pin(async move {
            let recipient = inspect_sales_recipient(
                c,
                locks,
                SalesServerRecipientRequest {
                    company_id: request.company_id,
                    user_id: request.user_id,
                    branch_id: request.branch_id,
                    department_id: request.department_id,
                },
            )
            .await?;
            Ok(recipient.is_eligible())
        })
    }
}

fn default_recipient_port() -> Arc<dyn CrmSalesRecipientPort> {
    #[cfg(feature = "existing-business")]
    {
        Arc::new(SalesServerCrmRecipientPort)
    }
    #[cfg(not(feature = "existing-business"))]
    {
        Arc::new(UnavailableCrmSalesRecipientPort)
    }
}

fn requires_recipient(command: &CrmIntakeCommand) -> bool {
    matches!(command, CrmIntakeCommand::QualifyLead { .. })
}

fn recipient_gate(command: &CrmIntakeCommand, available: bool) -> Result<(), BusinessError> {
    if requires_recipient(command) && !available {
        return Err(unavailable());
    }
    Ok(())
}

async fn lock_intake_sources(c: &mut PgConnection) -> Result<(), Error> {
    lock_field_service_customer_sources(&mut *c).await?;
    sqlx::query("LOCK TABLE public.commerce_settings IN SHARE MODE")
        .execute(&mut *c)
        .await?;
    sqlx::query("LOCK TABLE public.pms_properties,public.pms_records IN SHARE MODE")
        .execute(&mut *c)
        .await?;
    lock_crm_activity_sources(&mut *c).await?;
    lock_crm_activity_notifications(&mut *c).await?;
    lock_crm_reviewed_account_link_sources(&mut *c).await?;
    sqlx::query(INTAKE_LOCK_SQL).execute(&mut *c).await?;
    Ok(())
}

const CRM_LEAD_NOTICE: &str = "CRM handoff changed: review the source and next action";

struct LeadNotificationSource {
    facts: CrmLeadNotificationFacts,
}

impl PgCrmLeadNotificationSource for LeadNotificationSource {
    fn facts(&self) -> &CrmLeadNotificationFacts {
        &self.facts
    }
    async fn require_before(&self, c: &mut PgConnection) -> Result<(), Error> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM staff_notifications WHERE id=$1 OR (user_id=$2 AND record_type='crm_lead' AND record_id=$3 AND record_version=$4 AND message=$5))",
        )
        .bind(format!("crm-notice-{}", self.facts.command_key))
        .bind(&self.facts.recipient)
        .bind(&self.facts.lead_id)
        .bind(self.facts.version)
        .bind(CRM_LEAD_NOTICE)
        .fetch_one(&mut *c)
        .await?;
        if exists {
            return Err(command_changed().into());
        }
        Ok(())
    }
    async fn require_after(&self, c: &mut PgConnection) -> Result<(), Error> {
        let row: Option<(String, String, i64, i64)> = sqlx::query_as(
            "SELECT owner_id,status,version,updated_at FROM crm_leads WHERE id=$1 AND company_id=$2",
        )
        .bind(&self.facts.lead_id)
        .bind(&self.facts.company_id)
        .fetch_optional(&mut *c)
        .await?;
        if row.as_ref().is_none_or(|(owner, _, version, updated_at)| {
            owner != &self.facts.recipient
                || *version != self.facts.version
                || *updated_at != self.facts.updated_at
        }) {
            return Err(command_changed().into());
        }
        Ok(())
    }
}

fn qualified_lead_notification_facts(facts: &QualifiedCrmLeadFacts) -> CrmLeadNotificationFacts {
    CrmLeadNotificationFacts {
        command_key: facts.command_key.clone(),
        company_id: facts.company_id.clone(),
        recipient: facts.owner_id.clone(),
        lead_id: facts.lead_id.clone(),
        version: facts.version,
        updated_at: facts.updated_at,
    }
}

#[derive(Clone)]
pub struct CrmIntakeConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl CrmIntakeConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

const INTAKE_LOCK_SQL: &str = "LOCK TABLE public.crm_accounts,public.crm_contacts,\
public.crm_guest_links,public.crm_guest_sharing_events,public.crm_leads,\
public.crm_opportunities,public.crm_case_events,public.finance_parties,\
public.pms_records,public.pms_properties,public.marketing_campaigns,\
public.marketing_lead_candidates,public.marketing_assets,\
public.marketing_asset_events,public.marketing_engagement_events IN SHARE MODE";

#[derive(Clone, Copy)]
struct CrmIntakeSources;

impl HoldingWorkSourcePreparation for CrmIntakeSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c).await?;
            sqlx::query(INTAKE_LOCK_SQL).execute(&mut *c).await?;
            Ok(())
        })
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

fn actor_for(current: &AuthorizedWorkContext) -> Result<LeadActor, BusinessError> {
    let workspace = current.selection().workspace();
    Ok(LeadActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        can_read: current.has_permission("commerce.read"),
        can_sales: current.has_permission("commerce.sales"),
        can_manage: current.has_permission("commerce.approve"),
        can_pms: current.has_permission("pms.read"),
        can_support: current.has_permission("support.read"),
        same_person_ids: Vec::new(),
    })
}

fn link_finance_actor(current: &AuthorizedWorkContext) -> AccountLinkFinanceActor {
    let workspace = current.selection().workspace();
    AccountLinkFinanceActor {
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
        can_review: current.has_permission("commerce.approve"),
    }
}

fn selected_scope(current: &AuthorizedWorkContext) -> (Option<String>, Option<String>) {
    let workspace = current.selection().workspace();
    (
        workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
    )
}

fn capability_purpose(purpose: CrmPurpose) -> CapabilityPurpose {
    match purpose {
        CrmPurpose::NewWork => CapabilityPurpose::NewWork,
        CrmPurpose::SettleExisting => CapabilityPurpose::SettleExisting,
        CrmPurpose::History => CapabilityPurpose::History,
    }
}

fn sharing_state(plan: &GuestLinkPlan) -> &'static str {
    if plan.sharing_evidence.is_some() {
        "granted"
    } else {
        "pending"
    }
}

fn receipt_output(descriptor: &IntakeDescriptor) -> Result<WorkflowOutput, BusinessError> {
    let text = descriptor.receipt_text();
    Ok(WorkflowOutput {
        version: descriptor.receipt_version,
        result: CommandJson::parse(&text)?,
        event_scope: None,
    })
}

#[derive(Clone)]
pub enum CrmIntakeCommand {
    CreateLead {
        key: CommandKey,
        input: LeadCreateInput,
    },
    QualifyLead {
        key: CommandKey,
        lead_id: String,
        input: LeadChangeInput,
    },
    CreateAccount {
        key: CommandKey,
        input: AccountCreateInput,
    },
    LinkFinance {
        key: CommandKey,
        input: AccountLinkFinanceInput,
    },
    CreateContact {
        key: CommandKey,
        input: ContactCreateInput,
    },
    LinkGuest {
        key: CommandKey,
        input: GuestLinkInput,
    },
    GuestSharing {
        key: CommandKey,
        input: GuestSharingInput,
    },
}

impl CrmIntakeCommand {
    fn key(&self) -> &CommandKey {
        match self {
            Self::CreateLead { key, .. }
            | Self::QualifyLead { key, .. }
            | Self::CreateAccount { key, .. }
            | Self::LinkFinance { key, .. }
            | Self::CreateContact { key, .. }
            | Self::LinkGuest { key, .. }
            | Self::GuestSharing { key, .. } => key,
        }
    }

    fn descriptor(
        &self,
        current: &AuthorizedWorkContext,
    ) -> Result<IntakeDescriptor, BusinessError> {
        Ok(match self {
            Self::CreateLead { key, input } => IntakeDescriptor::lead_create(
                key.as_str(),
                &validate_lead_create(&actor_for(current)?, input)?,
            ),
            Self::QualifyLead { key, lead_id, input } => IntakeDescriptor::lead_qualify(
                key.as_str(),
                lead_id,
                &validate_lead_change(&actor_for(current)?, input)?,
                input,
            )?,
            Self::CreateAccount { key, input } => {
                IntakeDescriptor::create_account(key.as_str(), &validate_account_create(input)?)
            }
            Self::LinkFinance { input, .. } => IntakeDescriptor::link_finance(
                &validate_account_link_finance(&link_finance_actor(current), input)?,
            ),
            Self::CreateContact { key, input } => {
                IntakeDescriptor::create_contact(key.as_str(), &validate_contact_create(input)?)
            }
            Self::LinkGuest { key, input } => {
                IntakeDescriptor::link_guest(key.as_str(), &validate_guest_link(input)?)
            }
            Self::GuestSharing { input, .. } => {
                IntakeDescriptor::guest_sharing(&validate_guest_sharing(input)?)
            }
        })
    }

    fn request(&self, current: &AuthorizedWorkContext) -> Result<WorkflowRequest, BusinessError> {
        let descriptor = self.descriptor(current)?;
        Ok(WorkflowRequest {
            key: self.key().as_str().to_owned(),
            operation: descriptor.operation.clone(),
            record_id: descriptor.record_id.clone(),
            input: CommandJson::parse(&descriptor.canonical_input)?,
        })
    }
}

struct Authority<'a, G> {
    current: &'a AuthorizedWorkContext,
    command: &'a CrmIntakeCommand,
    mode: PackageEnforcementMode,
    clock: &'a G,
    catalogue: CommercialCatalogue,
    purchase: Option<PurchaseWitness>,
}

impl<G: Clock + Sync> Authority<'_, G> {
    fn bind(&self, request: &WorkflowRequest) -> Result<CommandActor, BusinessError> {
        let descriptor = self.command.descriptor(self.current)?;
        for permission in &descriptor.permissions {
            self.current.require_permission(permission)?;
        }
        let expected = self.command.request(self.current)?;
        if !self.current.modules().iter().any(|module| module == "crm")
            || self.clock.now().get() >= self.current.expires_at()
            || request.key != expected.key
            || request.operation != expected.operation
            || request.record_id != expected.record_id
            || request.input.as_str() != expected.input.as_str()
        {
            return Err(command_changed());
        }
        crate::maintenance_parts::command_actor(self.current)
    }
}

impl<G: Clock + Sync> PgCommandAuthority for Authority<'_, G> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_commercial_authority_sources(c).await
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        Ok(self.bind(request)?)
    }

    async fn verify_command(
        &mut self,
        c: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
        disposition: CommandDisposition,
    ) -> Result<(), Error> {
        if &self.bind(request)? != actor {
            return Err(command_changed().into());
        }
        let descriptor = self.command.descriptor(self.current)?;
        let now = self.clock.now();
        let mut purchases = PgCompanyPurchaseReader::new(
            self.current.holding_id().clone(),
            actor.company_id.clone(),
            c,
            &self.catalogue,
        );
        let purpose = match disposition {
            CommandDisposition::Execute => capability_purpose(descriptor.purpose),
            CommandDisposition::Replay => CapabilityPurpose::History,
        };
        if let Some(witness) = &self.purchase {
            purchases
                .revalidate(witness, now)
                .await?
                .require_allowed()?;
        } else {
            self.purchase = Some(
                purchases
                    .inspect(
                        &PurchaseRequest {
                            capabilities: descriptor
                                .capabilities
                                .iter()
                                .map(|capability| capability.to_string())
                                .collect(),
                            purpose,
                            mode: self.mode,
                        },
                        now,
                    )
                    .await?
                    .require_allowed()?
                    .clone(),
            );
        }
        Ok(())
    }
}

enum Prepared {
    LeadCreate {
        input: Box<LeadCreateInput>,
        plan: Box<LeadCreatePlan>,
    },
    Qualification {
        input: LeadChangeInput,
        currency: String,
        link: CurrentCrmReviewedAccountLink,
    },
    CreateAccount {
        plan: AccountCreatePlan,
    },
    LinkFinance {
        actor: AccountLinkFinanceActor,
        plan: AccountLinkFinancePlan,
    },
    CreateContact {
        plan: ContactCreatePlan,
    },
    LinkGuest {
        plan: GuestLinkPlan,
    },
    GuestSharing {
        plan: GuestSharingPlan,
    },
}

enum Written {
    LeadCreate {
        retained: RetainedCrmLeadCreate,
    },
    Qualification {
        retained: OwnedCrmQualificationRetention,
        link: CurrentCrmReviewedAccountLink,
        notification: RetainedCrmLeadNotification,
    },
    CreateAccount {
        plan: AccountCreatePlan,
    },
    LinkFinance {
        actor: AccountLinkFinanceActor,
        plan: AccountLinkFinancePlan,
    },
    CreateContact {
        plan: ContactCreatePlan,
    },
    LinkGuest {
        plan: GuestLinkPlan,
    },
    GuestSharing {
        plan: GuestSharingPlan,
    },
}

struct Effects<'a, W> {
    current: &'a AuthorizedWorkContext,
    command: &'a CrmIntakeCommand,
    write_clock: &'a W,
    recipient_port: Arc<dyn CrmSalesRecipientPort>,
    recipient_locks: Option<SalesRecipientSourceLocks>,
    prepared: Option<Prepared>,
    written: Option<Written>,
}

impl<W: Clock + Sync> Effects<'_, W> {
    async fn inspect_recipient(
        &mut self,
        c: &mut PgConnection,
        user_id: &str,
        branch_id: &str,
        department_id: Option<&str>,
    ) -> Result<(), Error> {
        recipient_gate(self.command, self.recipient_port.available())?;
        let locks = self
            .recipient_locks
            .as_ref()
            .ok_or_else(command_changed)?;
        let eligible = self
            .recipient_port
            .inspect(
                c,
                locks,
                CrmSalesRecipientRequest {
                    company_id: self.current.selection().workspace().company_id.clone(),
                    user_id: user_id.to_owned(),
                    branch_id: branch_id.to_owned(),
                    department_id: department_id.map(str::to_owned),
                },
            )
            .await?;
        if !eligible {
            return Err(recipient_required().into());
        }
        Ok(())
    }
}

impl<W: Clock + Sync> PgOwnerCommandEffects for Effects<'_, W> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_commercial_authority_sources(c).await?;
        if !requires_recipient(self.command) {
            return lock_intake_sources(c).await;
        }
        recipient_gate(self.command, self.recipient_port.available())?;
        let mut preparation = self.recipient_port.prepare(c).await?;
        lock_intake_sources(preparation.connection()).await?;
        self.recipient_locks = Some(preparation.bind().await?);
        Ok(())
    }

    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let company = self.current.selection().workspace().company_id.clone();
        let user_id = self.current.user_id().as_str().to_owned();
        let (branch, department) = selected_scope(self.current);
        match self.command {
            CrmIntakeCommand::CreateLead { key, input } => {
                let plan = validate_lead_create(&actor_for(self.current)?, input)?;
                let descriptor = IntakeDescriptor::lead_create(key.as_str(), &plan);
                PgCrmLeadCommands::new(c)
                    .prepare_lead_create(
                        company.as_str(),
                        branch.as_deref(),
                        department.as_deref(),
                        &plan,
                    )
                    .await?;
                self.prepared = Some(Prepared::LeadCreate {
                    input: Box::new(input.clone()),
                    plan: Box::new(plan),
                });
                Ok(receipt_output(&descriptor)?)
            }
            CrmIntakeCommand::QualifyLead { lead_id, input, .. } => {
                let actor = actor_for(self.current)?;
                let prepared = PgCrmLeadCommands::new(c)
                    .prepare_crm_qualification(&actor, lead_id, input)
                    .await?;
                if branch
                    .as_deref()
                    .is_some_and(|value| value != prepared.record.branch_id.as_str())
                    || department
                        .as_deref()
                        .is_some_and(|value| Some(value) != prepared.record.department_id.as_deref())
                {
                    return Err(source_not_found().into());
                }
                self.inspect_recipient(
                    c,
                    &prepared.record.owner_id,
                    &prepared.record.branch_id,
                    prepared.record.department_id.as_deref(),
                )
                .await?;
                let party = prepared.plan.customer_id.as_deref().ok_or_else(|| {
                    BusinessError::invalid("CRM_LEAD_INPUT_INVALID", "Use a customer.")
                })?;
                let link = inspect_crm_reviewed_account_link(
                    c,
                    CrmReviewedAccountLinkRequest {
                        company_id: company.clone(),
                        branch_id: Some(prepared.record.branch_id.clone()),
                        department_id: prepared.record.department_id.clone(),
                        lead_id: lead_id.clone(),
                        finance_party_id: party.to_owned(),
                    },
                )
                .await?;
                link.require_current(c).await?;
                let customer = read_current_field_service_customer(
                    c,
                    &company,
                    &RecordId::new(party.to_owned())?,
                )
                .await?
                .ok_or_else(customer_changed)?;
                if customer.facts().status != "active" {
                    return Err(customer_changed().into());
                }
                let currency: Option<String> = sqlx::query_scalar(
                    "SELECT currency FROM public.commerce_settings WHERE company_id=$1 FOR SHARE",
                )
                .bind(company.as_str())
                .fetch_optional(&mut *c)
                .await?;
                let currency = currency.ok_or_else(currency_required)?;
                let descriptor = self.command.descriptor(self.current)?;
                self.prepared = Some(Prepared::Qualification {
                    input: input.clone(),
                    currency,
                    link,
                });
                Ok(receipt_output(&descriptor)?)
            }
            CrmIntakeCommand::CreateAccount { key, input } => {
                let plan = validate_account_create(input)?;
                let descriptor = IntakeDescriptor::create_account(key.as_str(), &plan);
                self.prepared = Some(Prepared::CreateAccount { plan });
                Ok(receipt_output(&descriptor)?)
            }
            CrmIntakeCommand::LinkFinance { input, .. } => {
                let actor = link_finance_actor(self.current);
                let plan = PgCrmAccountCreate::new(c)
                    .prepare_link_finance(&actor, input)
                    .await?;
                let customer = read_current_field_service_customer(
                    c,
                    &company,
                    &RecordId::new(plan.customer_id.clone())?,
                )
                .await?
                .ok_or_else(customer_changed)?;
                if customer.facts().status != "active" {
                    return Err(customer_changed().into());
                }
                let descriptor = IntakeDescriptor::link_finance(&plan);
                self.prepared = Some(Prepared::LinkFinance { actor, plan });
                Ok(receipt_output(&descriptor)?)
            }
            CrmIntakeCommand::CreateContact { key, input } => {
                let plan = validate_contact_create(input)?;
                require_account_source(
                    c,
                    company.as_str(),
                    &user_id,
                    branch.as_deref(),
                    department.as_deref(),
                    &plan.account_id,
                )
                .await?;
                let descriptor = IntakeDescriptor::create_contact(key.as_str(), &plan);
                self.prepared = Some(Prepared::CreateContact { plan });
                Ok(receipt_output(&descriptor)?)
            }
            CrmIntakeCommand::LinkGuest { key, input } => {
                let plan = validate_guest_link(input)?;
                require_contact_source(
                    c,
                    company.as_str(),
                    &user_id,
                    branch.as_deref(),
                    department.as_deref(),
                    &plan.contact_id,
                )
                .await?;
                let guest: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM public.pms_records guest \
                     JOIN public.pms_properties property ON property.id=guest.property_id \
                     AND property.id=$3 AND property.company_id=$2 \
                     WHERE guest.id=$1 AND guest.kind='guest' \
                     AND ($4::text IS NULL OR property.branch_id=$4))",
                )
                .bind(&plan.guest_id)
                .bind(company.as_str())
                .bind(&plan.property_id)
                .bind(branch.as_deref())
                .fetch_one(&mut *c)
                .await?;
                if !guest {
                    return Err(source_not_found().into());
                }
                let descriptor = IntakeDescriptor::link_guest(key.as_str(), &plan);
                self.prepared = Some(Prepared::LinkGuest { plan });
                Ok(receipt_output(&descriptor)?)
            }
            CrmIntakeCommand::GuestSharing { input, .. } => {
                let plan = validate_guest_sharing(input)?;
                require_guest_link_source(
                    c,
                    company.as_str(),
                    &user_id,
                    branch.as_deref(),
                    department.as_deref(),
                    &plan.link_id,
                )
                .await?;
                let descriptor = IntakeDescriptor::guest_sharing(&plan);
                self.prepared = Some(Prepared::GuestSharing { plan });
                Ok(receipt_output(&descriptor)?)
            }
        }
    }

    async fn apply(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let now = self.write_clock.now().get();
        let company = self.current.selection().workspace().company_id.clone();
        let user_id = self.current.user_id().as_str().to_owned();
        let (_, department) = selected_scope(self.current);
        let key = self.command.key().as_str().to_owned();
        match self.prepared.take().ok_or_else(command_changed)? {
            Prepared::LeadCreate { input, plan } => {
                let account_id = plan
                    .account_id
                    .clone()
                    .unwrap_or_else(|| format!("account-{key}"));
                let contact_id = plan
                    .contact_id
                    .clone()
                    .unwrap_or_else(|| format!("contact-{key}"));
                let retained = PgCrmLeadCommands::new(c)
                    .apply_lead_create_retained(
                        company.as_str(),
                        &lead_record_id(&key),
                        &key,
                        &user_id,
                        &plan,
                        &input,
                        &account_id,
                        &contact_id,
                        department.as_deref(),
                        now,
                    )
                    .await?;
                self.written = Some(Written::LeadCreate { retained });
            }
            Prepared::Qualification {
                input,
                currency,
                link,
            } => {
                let CrmIntakeCommand::QualifyLead { lead_id, .. } = self.command else {
                    return Err(command_changed().into());
                };
                let actor = actor_for(self.current)?;
                let retained = apply_crm_qualification_retained(
                    c,
                    CrmQualificationArgs {
                        actor: &actor,
                        lead_id: lead_id.as_str(),
                        command_key: &key,
                        input: &input,
                        currency: &currency,
                        link: &link,
                        now,
                    },
                )
                .await?;
                let facts = qualified_lead_notification_facts(retained.facts());
                let source = LeadNotificationSource { facts };
                let notification = prepare_crm_lead_notification(c, &source)
                    .await?
                    .persist(c)
                    .await?;
                let retained = retained.retain_owned();
                self.written = Some(Written::Qualification {
                    retained,
                    link,
                    notification,
                });
            }
            Prepared::CreateAccount { plan } => {
                PgCrmAccountCreate::new(c)
                    .insert(
                        company.as_str(),
                        &record_id_for_key(&key),
                        &user_id,
                        &plan,
                        now,
                    )
                    .await?;
                self.written = Some(Written::CreateAccount { plan });
            }
            Prepared::LinkFinance { actor, plan } => {
                PgCrmAccountCreate::new(c)
                    .apply_link_finance(&actor, &plan, now)
                    .await?;
                self.written = Some(Written::LinkFinance { actor, plan });
            }
            Prepared::CreateContact { plan } => {
                PgCrmIdentityFamily::new(c)
                    .insert_contact(
                        company.as_str(),
                        &contact_record_id_for_key(&key),
                        &user_id,
                        &plan,
                        now,
                    )
                    .await?;
                self.written = Some(Written::CreateContact { plan });
            }
            Prepared::LinkGuest { plan } => {
                PgCrmIdentityFamily::new(c)
                    .link_guest(
                        company.as_str(),
                        &guest_link_record_id_for_key(&key),
                        &sharing_event_id_for_key(&key),
                        &user_id,
                        &plan,
                        now,
                    )
                    .await?;
                self.written = Some(Written::LinkGuest { plan });
            }
            Prepared::GuestSharing { plan } => {
                PgCrmIdentityFamily::new(c)
                    .change_guest_sharing(
                        company.as_str(),
                        &sharing_event_id_for_key(&key),
                        &user_id,
                        &plan,
                        now,
                    )
                    .await?;
                self.written = Some(Written::GuestSharing { plan });
            }
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *c)
            .await?;
        let company = self.current.selection().workspace().company_id.clone();
        let user_id = self.current.user_id().as_str().to_owned();
        let key = self.command.key().as_str().to_owned();
        match self.written.as_ref().ok_or_else(command_changed)? {
            Written::LeadCreate { retained } => {
                retained.require_current(c).await?;
            }
            Written::Qualification {
                retained,
                link,
                notification,
            } => {
                retained.require_current(c, link).await?;
                let source = LeadNotificationSource {
                    facts: qualified_lead_notification_facts(retained.facts()),
                };
                notification.require_current(c, &source).await?;
            }
            Written::CreateAccount { plan } => {
                let loaded = PgCrmAccountCreate::new(c)
                    .load(company.as_str(), &record_id_for_key(&key))
                    .await?;
                if loaded.as_ref() != Some(plan) {
                    return Err(command_changed().into());
                }
            }
            Written::LinkFinance { actor, plan } => {
                let linked: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM public.crm_accounts \
                     WHERE id=$1 AND company_id=$2 AND finance_party_id=$3 \
                     AND reviewed_by=$4 AND version=$5)",
                )
                .bind(&plan.account_id)
                .bind(&actor.company_id)
                .bind(&plan.customer_id)
                .bind(&actor.user_id)
                .bind(plan.expected_version + 1)
                .fetch_one(&mut *c)
                .await?;
                if !linked {
                    return Err(command_changed().into());
                }
            }
            Written::CreateContact { plan } => {
                let written: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM public.crm_contacts \
                     WHERE id=$1 AND company_id=$2 AND account_id=$3 AND created_by=$4)",
                )
                .bind(contact_record_id_for_key(&key))
                .bind(company.as_str())
                .bind(&plan.account_id)
                .bind(&user_id)
                .fetch_one(&mut *c)
                .await?;
                if !written {
                    return Err(command_changed().into());
                }
            }
            Written::LinkGuest { plan } => {
                let written: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM public.crm_guest_links \
                     WHERE id=$1 AND company_id=$2 AND contact_id=$3 AND guest_id=$4 \
                     AND property_id=$5 AND sharing_state=$6)",
                )
                .bind(guest_link_record_id_for_key(&key))
                .bind(company.as_str())
                .bind(&plan.contact_id)
                .bind(&plan.guest_id)
                .bind(&plan.property_id)
                .bind(sharing_state(plan))
                .fetch_one(&mut *c)
                .await?;
                if !written {
                    return Err(command_changed().into());
                }
            }
            Written::GuestSharing { plan } => {
                let written: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM public.crm_guest_sharing_events \
                     WHERE id=$1 AND link_id=$2 AND company_id=$3 AND state=$4 AND version=$5)",
                )
                .bind(sharing_event_id_for_key(&key))
                .bind(&plan.link_id)
                .bind(company.as_str())
                .bind(&plan.state)
                .bind(plan.version)
                .fetch_one(&mut *c)
                .await?;
                if !written {
                    return Err(command_changed().into());
                }
            }
        }
        Ok(())
    }
}

/// Execute one descriptor-driven CRM intake command in the caller's
/// retained unit.
pub async fn execute_crm_intake_command<W: Clock + Sync, G: Clock + Sync, I: IdentifierSource>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    command: &CrmIntakeCommand,
    mode: PackageEnforcementMode,
    write_clock: &W,
    guard_clock: &G,
    identifiers: &mut I,
) -> Result<CommandOutcome, Error> {
    execute_crm_intake_command_with_recipient_port(
        c,
        current,
        command,
        mode,
        write_clock,
        guard_clock,
        identifiers,
        default_recipient_port(),
    )
    .await
}

pub async fn execute_crm_intake_command_with_recipient_port<
    W: Clock + Sync,
    G: Clock + Sync,
    I: IdentifierSource,
>(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    command: &CrmIntakeCommand,
    mode: PackageEnforcementMode,
    write_clock: &W,
    guard_clock: &G,
    identifiers: &mut I,
    recipient_port: Arc<dyn CrmSalesRecipientPort>,
) -> Result<CommandOutcome, Error> {
    let request = command.request(current)?;
    let mut authority = Authority {
        current,
        command,
        mode,
        clock: guard_clock,
        catalogue: current_package_catalogue()?,
        purchase: None,
    };
    let mut effects = Effects {
        current,
        command,
        write_clock,
        recipient_port,
        recipient_locks: None,
        prepared: None,
        written: None,
    };
    PgCommandLedger::new(
        current.selection().workspace().company_id.clone(),
        c,
        &mut authority,
        write_clock,
        identifiers,
    )
    .execute(&request, &mut effects)
    .await
}

struct CrmIntakeIds;

impl IdentifierSource for CrmIntakeIds {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}

pub struct CrmIntakeService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: CrmIntakeConfiguration,
    clock: Arc<C>,
    recipient_port: Arc<dyn CrmSalesRecipientPort>,
}

impl<C: Clock + Send + Sync + 'static> CrmIntakeService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: CrmIntakeConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            recipient_port: default_recipient_port(),
        }
    }

    pub fn new_with_recipient_port(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: CrmIntakeConfiguration,
        clock: Arc<C>,
        recipient_port: Arc<dyn CrmSalesRecipientPort>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            recipient_port,
        }
    }

    pub fn with_recipient_port(mut self, recipient_port: Arc<dyn CrmSalesRecipientPort>) -> Self {
        self.recipient_port = recipient_port;
        self
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "commerce.sales".into(),
            module: Some("crm".into()),
            destination: "crm".into(),
            api: true,
        }
    }

    fn verify(&self, selection: &HoldingWorkspaceRequest) -> Result<(), BusinessError> {
        if selection.company_id != self.configuration.company {
            return Err(scope());
        }
        Ok(())
    }

    async fn execute(
        &self,
        host: &str,
        proof: DeviceProof,
        mut selection: HoldingWorkspaceRequest,
        command: CrmIntakeCommand,
    ) -> Result<CrmCommandHttpReply, Error> {
        self.verify(&selection)?;
        selection.mutation = true;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let recipient_port = self.recipient_port.clone();
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                selection,
                Self::access(),
                CrmIntakeSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let recipient_port = recipient_port.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let mut identifiers = CrmIntakeIds;
                        let outcome = execute_crm_intake_command_with_recipient_port(
                            connection,
                            current,
                            &command,
                            PackageEnforcementMode::Enforced,
                            clock.as_ref(),
                            clock.as_ref(),
                            &mut identifiers,
                            recipient_port,
                        )
                        .await?;
                        let data: Value =
                            serde_json::from_str(outcome.result.as_str()).map_err(|_| {
                                Error::from(BusinessError::new(
                                    FailureKind::Unavailable,
                                    "CRM_COMMAND_RESULT_INVALID",
                                    "The CRM command result is unavailable.",
                                ))
                            })?;
                        Ok(CrmCommandHttpReply {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn create_lead(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        input: LeadCreateInput,
    ) -> Result<CrmCommandHttpReply, Error> {
        self.execute(
            host,
            proof,
            selection,
            CrmIntakeCommand::CreateLead { key, input },
        )
        .await
    }

    pub async fn qualify_lead(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        lead_id: String,
        input: LeadChangeInput,
    ) -> Result<CrmCommandHttpReply, Error> {
        self.execute(
            host,
            proof,
            selection,
            CrmIntakeCommand::QualifyLead { key, lead_id, input },
        )
        .await
    }

    pub async fn create_account(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        input: AccountCreateInput,
    ) -> Result<CrmCommandHttpReply, Error> {
        self.execute(
            host,
            proof,
            selection,
            CrmIntakeCommand::CreateAccount { key, input },
        )
        .await
    }

    pub async fn link_finance(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        input: AccountLinkFinanceInput,
    ) -> Result<CrmCommandHttpReply, Error> {
        self.execute(
            host,
            proof,
            selection,
            CrmIntakeCommand::LinkFinance { key, input },
        )
        .await
    }

    pub async fn create_contact(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        input: ContactCreateInput,
    ) -> Result<CrmCommandHttpReply, Error> {
        self.execute(
            host,
            proof,
            selection,
            CrmIntakeCommand::CreateContact { key, input },
        )
        .await
    }

    pub async fn link_guest(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        input: GuestLinkInput,
    ) -> Result<CrmCommandHttpReply, Error> {
        self.execute(
            host,
            proof,
            selection,
            CrmIntakeCommand::LinkGuest { key, input },
        )
        .await
    }

    pub async fn guest_sharing(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: CommandKey,
        input: GuestSharingInput,
    ) -> Result<CrmCommandHttpReply, Error> {
        self.execute(
            host,
            proof,
            selection,
            CrmIntakeCommand::GuestSharing { key, input },
        )
        .await
    }
}

pub struct CrmIntakeBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<CrmIntakeService<C>>,
}

impl<C: Clock + Send + Sync + 'static> CrmIntakeBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<CrmIntakeService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn command_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        command_context(
            self.policy.as_ref(),
            self.scopes.as_ref(),
            self.service.company(),
            headers,
        )
    }
}

fn command_context(
    policy: &AccountPolicy,
    scopes: &dyn BusinessScopeSlugs,
    company: &CompanyId,
    headers: &HeaderMap,
) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
    let inbound = parse_inbound_account_request(policy, headers)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(not_found());
    }
    let (branch, department) = scopes.slugs(headers)?;
    let field = |name: &'static str| -> Result<&str, BusinessError> {
        let mut values = headers.get_all(name).iter();
        let first = values.next();
        if values.next().is_some() {
            return Err(BusinessError::invalid(
                "CRM_CONTEXT_REQUIRED",
                "Use one current work context.",
            ));
        }
        first
            .and_then(|value| value.to_str().ok())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid(
                    "CRM_CONTEXT_REQUIRED",
                    "Use the current work revision and assignment.",
                )
            })
    };
    let revision = field("x-erpx-context-revision")?
        .parse::<i64>()
        .map_err(|_| {
            BusinessError::invalid("CRM_CONTEXT_REQUIRED", "Use the current work revision.")
        })?;
    if revision < 0 {
        return Err(BusinessError::invalid(
            "CRM_CONTEXT_REQUIRED",
            "Use the current work revision.",
        ));
    }
    let assignment_id = AssignmentId::new(field("x-erpx-context-assignment")?)?;
    let assignment_version = field("x-erpx-context-assignment-version")?
        .parse::<i64>()
        .map_err(|_| {
            BusinessError::invalid(
                "CRM_CONTEXT_REQUIRED",
                "Use the current assignment version.",
            )
        })?;
    if assignment_version < 1 {
        return Err(BusinessError::invalid(
            "CRM_CONTEXT_REQUIRED",
            "Use the current assignment version.",
        ));
    }
    Ok((
        inbound.into_proof(),
        HoldingWorkspaceRequest {
            company_id: company.clone(),
            branch_slug: branch,
            department_slug: department,
            expected: Some(ExpectedWorkSelection {
                revision,
                assignment_id,
                assignment_version,
            }),
            mutation: false,
        },
    ))
}

impl<C: Clock + Send + Sync + 'static> CrmAccountCommandHttpBackend for CrmIntakeBackend<C> {
    fn create_account<'a>(
        &'a self,
        request: CrmAccountCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: AccountCreateInput = serde_json::from_value(request.body.clone())
                .map_err(|_| command_request_invalid())?;
            self.service
                .create_account(request.host, proof, selection, request.key.clone(), input)
                .await
                .map_err(business)
        })
    }

    fn link_finance<'a>(
        &'a self,
        request: CrmAccountCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: AccountLinkFinanceInput = serde_json::from_value(request.body.clone())
                .map_err(|_| command_request_invalid())?;
            self.service
                .link_finance(request.host, proof, selection, request.key.clone(), input)
                .await
                .map_err(business)
        })
    }

    fn create_contact<'a>(
        &'a self,
        request: CrmAccountCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: ContactCreateInput = serde_json::from_value(request.body.clone())
                .map_err(|_| command_request_invalid())?;
            self.service
                .create_contact(request.host, proof, selection, request.key.clone(), input)
                .await
                .map_err(business)
        })
    }

    fn link_guest<'a>(
        &'a self,
        request: CrmAccountCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: GuestLinkInput = serde_json::from_value(request.body.clone())
                .map_err(|_| command_request_invalid())?;
            self.service
                .link_guest(request.host, proof, selection, request.key.clone(), input)
                .await
                .map_err(business)
        })
    }

    fn guest_sharing<'a>(
        &'a self,
        request: CrmAccountCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: GuestSharingInput = serde_json::from_value(request.body.clone())
                .map_err(|_| command_request_invalid())?;
            self.service
                .guest_sharing(request.host, proof, selection, request.key.clone(), input)
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> CrmLeadIntakeHttpBackend for CrmIntakeBackend<C> {
    fn create_lead<'a>(&'a self, request: CrmLeadIntakeHttpRequest<'a>) -> CommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: LeadCreateInput = serde_json::from_value(request.body.clone())
                .map_err(|_| command_request_invalid())?;
            self.service
                .create_lead(request.host, proof, selection, request.key.clone(), input)
                .await
                .map_err(business)
        })
    }

    fn qualify_lead<'a>(&'a self, request: CrmLeadIntakeHttpRequest<'a>) -> CommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: LeadChangeInput = serde_json::from_value(request.body.clone())
                .map_err(|_| command_request_invalid())?;
            let lead_id = request
                .lead_id
                .ok_or_else(command_request_invalid)?
                .to_owned();
            self.service
                .qualify_lead(request.host, proof, selection, request.key.clone(), lead_id, input)
                .await
                .map_err(business)
        })
    }
}

/// Build the owner identity command router for registered Holding targets.
#[allow(dead_code)]
pub fn crm_account_command_router(
    targets: Vec<CrmAccountCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    erpx_crm_server::public::accounts_http::crm_account_command_http_router(targets)
}

/// Build the owner lead intake router for registered Holding targets.
#[allow(dead_code)]
pub fn crm_lead_intake_router(
    targets: Vec<CrmLeadIntakeHttpTarget>,
) -> Result<Router, BusinessError> {
    erpx_crm_server::public::leads_intake_http::crm_lead_intake_http_router(targets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn router_wrappers_reject_empty_targets() {
        let identity = crm_account_command_router(vec![]).unwrap_err();
        assert_eq!(identity.code, "CRM_IDENTITY_CONFIGURATION_INVALID");
        let intake = crm_lead_intake_router(vec![]).unwrap_err();
        assert_eq!(intake.code, "CRM_LEAD_INTAKE_CONFIGURATION_INVALID");
    }

    #[test]
    fn purpose_maps_to_purchase_purpose_and_replays_to_history() {
        assert_eq!(
            capability_purpose(CrmPurpose::NewWork),
            CapabilityPurpose::NewWork
        );
        assert_eq!(
            capability_purpose(CrmPurpose::SettleExisting),
            CapabilityPurpose::SettleExisting
        );
        assert_eq!(
            capability_purpose(CrmPurpose::History),
            CapabilityPurpose::History
        );
        assert_eq!(CrmPurpose::NewWork.replay(), CrmPurpose::History);
        assert_eq!(CrmPurpose::SettleExisting.replay(), CrmPurpose::History);
    }

    #[test]
    fn receipt_output_carries_descriptor_version_and_receipt() {
        let descriptor = IntakeDescriptor::create_account(
            "key-1",
            &AccountCreatePlan {
                kind: "business".into(),
                name: "Acme Pty Ltd".into(),
            },
        );
        let output = receipt_output(&descriptor).unwrap();
        assert_eq!(output.version, 1);
        assert_eq!(
            serde_json::from_str::<Value>(output.result.as_str()).unwrap(),
            serde_json::json!({"id": "account-key-1", "version": 1})
        );
    }

    #[test]
    fn descriptor_permissions_and_capabilities_cover_link_guest_extras() {
        let plan = GuestLinkPlan {
            contact_id: "contact-1".into(),
            guest_id: "guest-1".into(),
            property_id: "property-1".into(),
            evidence: "Confirmed stay".into(),
            sharing_evidence: None,
        };
        let descriptor = IntakeDescriptor::link_guest("key-1", &plan);
        assert_eq!(descriptor.operation, "crm.identity.link-guest");
        assert_eq!(descriptor.record_id, "contact-1");
        assert_eq!(descriptor.capabilities, ["sales.crm", "pms.reservations"]);
        assert_eq!(
            descriptor.permissions,
            [
                "commerce.read",
                "commerce.sales",
                "commerce.approve",
                "pms.read"
            ]
        );
        assert_eq!(sharing_state(&plan), "pending");
        let granted = GuestLinkPlan {
            sharing_evidence: Some("Granted".into()),
            ..plan
        };
        assert_eq!(sharing_state(&granted), "granted");
    }

    #[test]
    fn qualify_descriptor_fingerprints_raw_input_and_receipt_bytes_match_mounted() {
        let input = LeadChangeInput {
            action: "qualify".into(),
            expected_version: 1,
            owner_id: None,
            due_date: None,
            reason: "  Confirmed customer  ".into(),
            customer_id: Some("customer".into()),
            expected_value: Some("100.00".into()),
            close_date: Some("2026-12-01".into()),
        };
        let actor = LeadActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            can_read: true,
            can_sales: true,
            can_manage: true,
            can_pms: false,
            can_support: false,
            same_person_ids: Vec::new(),
        };
        let plan = validate_lead_change(&actor, &input).unwrap();
        let descriptor =
            IntakeDescriptor::lead_qualify("key-1", "lead-1", &plan, &input).unwrap();
        assert_eq!(
            descriptor.canonical_input,
            serde_json::to_string(&input).unwrap()
        );
        assert!(descriptor
            .canonical_input
            .contains(r#""reason":"  Confirmed customer  ""#));
        let output = receipt_output(&descriptor).unwrap();
        assert_eq!(
            output.result.as_str(),
            r#"{"id":"lead-1","version":2,"opportunityId":"opportunity-key-1"}"#
        );
    }

    #[test]
    fn configuration_keeps_holding_and_company() {
        let configuration = CrmIntakeConfiguration::new(
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        );
        assert_eq!(configuration.holding.as_str(), "holding-1");
        assert_eq!(configuration.company().as_str(), "company-1");
    }

    #[test]
    fn recipient_gate_blocks_qualify_without_port_but_not_other_commands() {
        let qualify = CrmIntakeCommand::QualifyLead {
            key: CommandKey::new("key-0001").unwrap(),
            lead_id: "lead-1".into(),
            input: LeadChangeInput {
                action: "qualify".into(),
                expected_version: 1,
                owner_id: None,
                due_date: None,
                reason: "Confirmed customer".into(),
                customer_id: Some("customer".into()),
                expected_value: Some("100.00".into()),
                close_date: Some("2026-12-01".into()),
            },
        };
        let create = CrmIntakeCommand::CreateAccount {
            key: CommandKey::new("key-0002").unwrap(),
            input: AccountCreateInput {
                action: "create-account".into(),
                kind: "business".into(),
                name: "Acme Pty Ltd".into(),
            },
        };
        assert!(requires_recipient(&qualify));
        assert!(!requires_recipient(&create));
        let blocked = recipient_gate(&qualify, false).unwrap_err();
        assert_eq!(blocked.code, "CRM_UNAVAILABLE");
        assert!(recipient_gate(&qualify, true).is_ok());
        assert!(recipient_gate(&create, false).is_ok());
        assert!(recipient_gate(&create, true).is_ok());
        assert!(!UnavailableCrmSalesRecipientPort.available());
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn default_recipient_port_is_available_when_sales_server_wired() {
        assert!(default_recipient_port().available());
    }

    #[cfg(not(feature = "existing-business"))]
    #[test]
    fn default_recipient_port_is_unavailable_without_sales_server() {
        assert!(!default_recipient_port().available());
    }
}
