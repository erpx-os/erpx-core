//! Descriptor-driven CRM identity and lead-create intake commands.
//!
//! One Workflow executor serves the five identity actions and lead create:
//! the owner-frozen [`IntakeDescriptor`] supplies operation, record,
//! purpose, capabilities, permissions, canonical input and receipt; this
//! file owns Account session/scope resolution, authority, purchase
//! admission, the retained owner transaction and the ledger call, exactly
//! like the mounted lead/activity commands in `crm.rs`.
use crate::business_http::BusinessScopeSlugs;
use crate::crm::CrmConfiguration;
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
    command_metadata::project_command_iam,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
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
    IdentifierSource, RecordId, UserId,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandField, CommandJson, CommandOutcome,
    PgCommandAuthority, PgCommandLedger, PgOwnerCommandEffects, WorkAuthority, WorkflowOutput,
    WorkflowRequest,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::BTreeSet;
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
    registration: CrmConfiguration,
}

impl CrmIntakeConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self {
            registration: CrmConfiguration::new(holding, company),
        }
    }

    pub fn with_companies(holding: HoldingId, companies: BTreeSet<CompanyId>) -> Self {
        Self {
            registration: CrmConfiguration::with_companies(holding, companies),
        }
    }

    pub fn holding(&self) -> &HoldingId {
        self.registration.holding()
    }

    pub fn companies(&self) -> &BTreeSet<CompanyId> {
        self.registration.companies()
    }

    pub fn company(&self) -> Option<&CompanyId> {
        self.registration.company()
    }

    pub fn allows(&self, holding: &HoldingId, company: &CompanyId) -> bool {
        self.registration.allows(holding, company)
    }

    fn verify_request(
        &self,
        request: &HoldingWorkspaceRequest,
    ) -> Result<(), BusinessError> {
        self.registration.verify_request(request)
    }

    fn resolve(&self, current: &AuthorizedWorkContext) -> Result<CompanyId, BusinessError> {
        self.registration.resolve(current)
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

#[derive(Clone, Debug)]
struct IntakeFacts {
    user_id: UserId,
    holding_id: HoldingId,
    company_id: CompanyId,
    branch_id: Option<RecordId>,
    department_id: Option<RecordId>,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    assignment_id: AssignmentId,
    assignment_version: i64,
    revision: i64,
    role: String,
    scope_kind: WorkScopeKind,
    scope_node_id: Option<RecordId>,
    session_id: String,
    modules: Vec<String>,
    permissions: Vec<String>,
    expires_at: i64,
    iam: CommandField<CommandJson>,
}

impl IntakeFacts {
    fn from_authorized(current: &AuthorizedWorkContext) -> Result<Self, BusinessError> {
        let selected = current.selection();
        let workspace = selected.workspace();
        let assignment = selected.assignment();
        Ok(Self {
            user_id: current.user_id().clone(),
            holding_id: current.holding_id().clone(),
            company_id: workspace.company_id.clone(),
            branch_id: workspace.branch_id.clone(),
            department_id: workspace.department_id.clone(),
            branch_slug: workspace.branch_slug.clone(),
            department_slug: workspace.department_slug.clone(),
            assignment_id: assignment.id.clone(),
            assignment_version: assignment.version,
            revision: selected.revision(),
            role: assignment.role.clone(),
            scope_kind: assignment.scope_kind,
            scope_node_id: assignment.scope_node_id.clone(),
            session_id: current.session_id().as_str().to_owned(),
            modules: current.modules().to_vec(),
            permissions: current.command_iam_metadata().permissions.clone(),
            expires_at: current.expires_at(),
            iam: CommandField::Value(CommandJson::from_serializable(&project_command_iam(
                current,
            )?)?),
        })
    }

    fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    fn require_permission(&self, permission: &str) -> Result<(), BusinessError> {
        if self.has_permission(permission) {
            Ok(())
        } else {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ))
        }
    }

    fn lead_actor(&self) -> LeadActor {
        LeadActor {
            user_id: self.user_id.as_str().to_owned(),
            company_id: self.company_id.as_str().to_owned(),
            can_read: self.has_permission("commerce.read"),
            can_sales: self.has_permission("commerce.sales"),
            can_manage: self.has_permission("commerce.approve"),
            can_pms: self.has_permission("pms.read"),
            can_support: self.has_permission("support.read"),
            same_person_ids: Vec::new(),
        }
    }

    fn link_finance_actor(&self) -> AccountLinkFinanceActor {
        AccountLinkFinanceActor {
            user_id: self.user_id.as_str().to_owned(),
            company_id: self.company_id.as_str().to_owned(),
            branch_id: self
                .branch_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            department_id: self
                .department_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            can_review: self.has_permission("commerce.approve"),
        }
    }

    fn selected_scope(&self) -> (Option<String>, Option<String>) {
        (
            self.branch_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            self.department_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
        )
    }

    fn command_actor(&self) -> Result<CommandActor, BusinessError> {
        Ok(CommandActor {
            user_id: self.user_id.clone(),
            assignment_id: self.assignment_id.clone(),
            role: self.role.clone(),
            company_id: self.company_id.clone(),
            branch_id: self
                .branch_id
                .as_ref()
                .map(|id| CommandField::Value(id.as_str().into()))
                .unwrap_or(CommandField::Null),
            department_id: self
                .department_id
                .as_ref()
                .map(|id| CommandField::Value(id.as_str().into()))
                .unwrap_or(CommandField::Null),
            authority: CommandField::Value(WorkAuthority {
                session_id: self.session_id.clone(),
                revision: self.revision,
                assignment_version: self.assignment_version,
            }),
            iam: self.iam.clone(),
            assignment_scope_kind: self.scope_kind.as_str().into(),
            assignment_scope_node_id: self
                .scope_node_id
                .as_ref()
                .map(|id| id.as_str().into()),
        })
    }
}

fn context(facts: &IntakeFacts) -> Value {
    serde_json::json!({
        "userId": facts.user_id.as_str(),
        "holdingId": facts.holding_id.as_str(),
        "companyId": facts.company_id.as_str(),
        "branchId": facts.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": facts.department_id.as_ref().map(|value| value.as_str()),
        "branchSlug": facts.branch_slug,
        "departmentSlug": facts.department_slug,
        "assignmentId": facts.assignment_id.as_str(),
        "assignmentVersion": facts.assignment_version,
        "revision": facts.revision,
        "role": facts.role,
        "assignmentScopeKind": match facts.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": facts.modules,
        "permissions": facts.permissions,
        "expiresAt": facts.expires_at,
    })
}

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");

fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "CRM_SESSION_REQUIRED",
        "Use a current CRM work session.",
    )
}

fn has_product_session_cookie(headers: &HeaderMap) -> bool {
    const NAME: &str = "__Host-erpx-product";
    headers.get_all("cookie").iter().any(|value| {
        let Ok(cookie) = value.to_str() else {
            return true;
        };
        cookie.split(';').any(|part| {
            let part = part.trim();
            part.trim_matches('"') == NAME
                || part
                    .split_once('=')
                    .is_some_and(|(name, _)| name.trim().trim_matches('"').trim() == NAME)
                || part.strip_prefix(NAME).is_some_and(|rest| {
                    rest.chars().next().is_some_and(|c| {
                        !c.is_ascii_alphanumeric() && !"!#$%&'*+-.^_`|~".contains(c)
                    })
                })
        })
    })
}

fn seeded_header(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .map(str::to_owned);
    if values.next().is_some() {
        return Err(session_required());
    }
    value.ok_or_else(session_required)
}

fn development_intake_facts(
    enabled: bool,
    headers: &HeaderMap,
    holding: &HoldingId,
    companies: &BTreeSet<CompanyId>,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    now: i64,
) -> Result<IntakeFacts, BusinessError> {
    if !enabled {
        return Err(session_required());
    }
    let user = seeded_header(headers, CONTEXT_USER)?;
    let company = seeded_header(headers, CONTEXT_COMPANY)?;
    let assignment = seeded_header(headers, CONTEXT_ASSIGNMENT)?;
    let revision = seeded_header(headers, CONTEXT_REVISION)?
        .parse::<i64>()
        .map_err(|_| session_required())?;
    let assignment_version = seeded_header(headers, CONTEXT_ASSIGNMENT_VERSION)?
        .parse::<i64>()
        .map_err(|_| session_required())?;
    if revision < 1 || assignment_version < 1 {
        return Err(session_required());
    }
    let scope_kind = if department_slug.is_some() {
        WorkScopeKind::Department
    } else if branch_slug.is_some() {
        WorkScopeKind::Branch
    } else {
        WorkScopeKind::Holding
    };
    let company_id = CompanyId::new(&company).map_err(|_| session_required())?;
    if !companies.contains(&company_id) {
        return Err(session_required());
    }
    Ok(IntakeFacts {
        user_id: UserId::new(&user).map_err(|_| session_required())?,
        holding_id: holding.clone(),
        company_id,
        branch_id: None,
        department_id: None,
        branch_slug,
        department_slug,
        assignment_id: AssignmentId::new(&assignment).map_err(|_| session_required())?,
        assignment_version,
        revision,
        role: "development_seed".to_owned(),
        scope_kind,
        scope_node_id: None,
        session_id: "development-seed".to_owned(),
        modules: vec!["crm".to_owned()],
        permissions: vec![
            "commerce.read".to_owned(),
            "commerce.sales".to_owned(),
            "commerce.approve".to_owned(),
            "pms.read".to_owned(),
            "support.read".to_owned(),
        ],
        expires_at: now.saturating_add(3_600_000),
        iam: CommandField::Omitted,
    })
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
        facts: &IntakeFacts,
    ) -> Result<IntakeDescriptor, BusinessError> {
        Ok(match self {
            Self::CreateLead { key, input } => IntakeDescriptor::lead_create(
                key.as_str(),
                &validate_lead_create(&facts.lead_actor(), input)?,
            ),
            Self::QualifyLead { key, lead_id, input } => IntakeDescriptor::lead_qualify(
                key.as_str(),
                lead_id,
                &validate_lead_change(&facts.lead_actor(), input)?,
                input,
            )?,
            Self::CreateAccount { key, input } => {
                IntakeDescriptor::create_account(key.as_str(), &validate_account_create(input)?)
            }
            Self::LinkFinance { input, .. } => IntakeDescriptor::link_finance(
                &validate_account_link_finance(&facts.link_finance_actor(), input)?,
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

    fn request(&self, facts: &IntakeFacts) -> Result<WorkflowRequest, BusinessError> {
        let descriptor = self.descriptor(facts)?;
        Ok(WorkflowRequest {
            key: self.key().as_str().to_owned(),
            operation: descriptor.operation.clone(),
            record_id: descriptor.record_id.clone(),
            input: CommandJson::parse(&descriptor.canonical_input)?,
        })
    }
}

struct Authority<'a, G> {
    current: &'a IntakeFacts,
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
        if !self.current.modules.iter().any(|module| module == "crm")
            || self.clock.now().get() >= self.current.expires_at
            || request.key != expected.key
            || request.operation != expected.operation
            || request.record_id != expected.record_id
            || request.input.as_str() != expected.input.as_str()
        {
            return Err(command_changed());
        }
        self.current.command_actor()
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
            self.current.holding_id.clone(),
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
    current: &'a IntakeFacts,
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
                    company_id: self.current.company_id.clone(),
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
        let company = self.current.company_id.clone();
        let user_id = self.current.user_id.as_str().to_owned();
        let (branch, department) = self.current.selected_scope();
        match self.command {
            CrmIntakeCommand::CreateLead { key, input } => {
                let plan = validate_lead_create(&self.current.lead_actor(), input)?;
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
                let actor = self.current.lead_actor();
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
                let actor = self.current.link_finance_actor();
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
        let company = self.current.company_id.clone();
        let user_id = self.current.user_id.as_str().to_owned();
        let (_, department) = self.current.selected_scope();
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
                let actor = self.current.lead_actor();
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
        let company = self.current.company_id.clone();
        let user_id = self.current.user_id.as_str().to_owned();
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
    let facts = IntakeFacts::from_authorized(current).map_err(Error::from)?;
    execute_intake_facts(
        c,
        &facts,
        command,
        mode,
        write_clock,
        guard_clock,
        identifiers,
        recipient_port,
    )
    .await
}

async fn execute_intake_facts<W: Clock + Sync, G: Clock + Sync, I: IdentifierSource>(
    c: &mut PgConnection,
    facts: &IntakeFacts,
    command: &CrmIntakeCommand,
    mode: PackageEnforcementMode,
    write_clock: &W,
    guard_clock: &G,
    identifiers: &mut I,
    recipient_port: Arc<dyn CrmSalesRecipientPort>,
) -> Result<CommandOutcome, Error> {
    let request = command.request(facts)?;
    let mut authority = Authority {
        current: facts,
        command,
        mode,
        clock: guard_clock,
        catalogue: current_package_catalogue()?,
        purchase: None,
    };
    let mut effects = Effects {
        current: facts,
        command,
        write_clock,
        recipient_port,
        recipient_locks: None,
        prepared: None,
        written: None,
    };
    PgCommandLedger::new(
        facts.company_id.clone(),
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
    pool: Option<DatabasePool>,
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
            pool: None,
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
            pool: None,
        }
    }

    pub fn with_pool(mut self, pool: DatabasePool) -> Self {
        self.pool = Some(pool);
        self
    }

    pub fn with_recipient_port(mut self, recipient_port: Arc<dyn CrmSalesRecipientPort>) -> Self {
        self.recipient_port = recipient_port;
        self
    }

    pub fn company(&self) -> Option<&CompanyId> {
        self.configuration.company()
    }

    pub fn holding_id(&self) -> &HoldingId {
        self.configuration.holding()
    }

    pub fn now(&self) -> i64 {
        self.clock.now().get()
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
        self.configuration.verify_request(selection)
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
        let configuration = self.configuration.clone();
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
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let recipient_port = recipient_port.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        configuration.resolve(current)?;
                        current.require_permission("commerce.read")?;
                        let facts =
                            IntakeFacts::from_authorized(current).map_err(Error::from)?;
                        let mut identifiers = CrmIntakeIds;
                        let outcome = execute_intake_facts(
                            connection,
                            &facts,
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
                            context: context(&facts),
                        })
                    })
                },
            )
            .await
    }

    pub async fn execute_dev(
        &self,
        facts: IntakeFacts,
        command: CrmIntakeCommand,
    ) -> Result<CrmCommandHttpReply, Error> {
        if facts.holding_id != *self.configuration.holding()
            || !self.configuration.companies().contains(&facts.company_id)
        {
            return Err(Error::from(scope()));
        }
        let pool = self
            .pool
            .clone()
            .ok_or_else(|| Error::from(unavailable()))?;
        let clock = self.clock.clone();
        let recipient_port = self.recipient_port.clone();
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let facts = facts.clone();
                let command = command.clone();
                let clock = clock.clone();
                let recipient_port = recipient_port.clone();
                Box::pin(async move {
                    facts.require_permission("commerce.read")?;
                    let mut identifiers = CrmIntakeIds;
                    let outcome = execute_intake_facts(
                        connection,
                        &facts,
                        &command,
                        PackageEnforcementMode::Disabled,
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
                        context: context(&facts),
                    })
                })
            })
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
    development: bool,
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
            development: false,
        }
    }

    pub fn with_development(mut self, development: bool) -> Self {
        self.development = development;
        self
    }

    fn use_development(&self, headers: &HeaderMap) -> bool {
        self.development && !has_product_session_cookie(headers)
    }

    fn development_facts(&self, headers: &HeaderMap) -> Result<IntakeFacts, BusinessError> {
        let (branch, department) = self.scopes.slugs(headers)?;
        development_intake_facts(
            self.development,
            headers,
            self.service.holding_id(),
            self.service.configuration.companies(),
            branch,
            department,
            self.service.now(),
        )
    }

    fn command_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        command_context(
            self.policy.as_ref(),
            self.scopes.as_ref(),
            &self.service.configuration,
            headers,
        )
    }
}

fn command_context(
    policy: &AccountPolicy,
    scopes: &dyn BusinessScopeSlugs,
    configuration: &CrmIntakeConfiguration,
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
    let company_id = match configuration.company() {
        Some(company) => company.clone(),
        None => {
            let company = CompanyId::new(field("x-erpx-context-company")?).map_err(|_| {
                BusinessError::invalid(
                    "CRM_CONTEXT_REQUIRED",
                    "Use the current work company.",
                )
            })?;
            if !configuration.companies().contains(&company) {
                return Err(scope());
            }
            company
        }
    };
    Ok((
        inbound.into_proof(),
        HoldingWorkspaceRequest {
            company_id,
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
            if self.use_development(request.headers) {
                let facts = self.development_facts(request.headers)?;
                let input: AccountCreateInput = serde_json::from_value(request.body.clone())
                    .map_err(|_| command_request_invalid())?;
                return self
                    .service
                    .execute_dev(facts, CrmIntakeCommand::CreateAccount { key: request.key.clone(), input })
                    .await
                    .map_err(business);
            }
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
            if self.use_development(request.headers) {
                let facts = self.development_facts(request.headers)?;
                let input: AccountLinkFinanceInput = serde_json::from_value(request.body.clone())
                    .map_err(|_| command_request_invalid())?;
                return self
                    .service
                    .execute_dev(facts, CrmIntakeCommand::LinkFinance { key: request.key.clone(), input })
                    .await
                    .map_err(business);
            }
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
            if self.use_development(request.headers) {
                let facts = self.development_facts(request.headers)?;
                let input: ContactCreateInput = serde_json::from_value(request.body.clone())
                    .map_err(|_| command_request_invalid())?;
                return self
                    .service
                    .execute_dev(facts, CrmIntakeCommand::CreateContact { key: request.key.clone(), input })
                    .await
                    .map_err(business);
            }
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
            if self.use_development(request.headers) {
                let facts = self.development_facts(request.headers)?;
                let input: GuestLinkInput = serde_json::from_value(request.body.clone())
                    .map_err(|_| command_request_invalid())?;
                return self
                    .service
                    .execute_dev(facts, CrmIntakeCommand::LinkGuest { key: request.key.clone(), input })
                    .await
                    .map_err(business);
            }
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
            if self.use_development(request.headers) {
                let facts = self.development_facts(request.headers)?;
                let input: GuestSharingInput = serde_json::from_value(request.body.clone())
                    .map_err(|_| command_request_invalid())?;
                return self
                    .service
                    .execute_dev(facts, CrmIntakeCommand::GuestSharing { key: request.key.clone(), input })
                    .await
                    .map_err(business);
            }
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
            if self.use_development(request.headers) {
                let facts = self.development_facts(request.headers)?;
                let input: LeadCreateInput = serde_json::from_value(request.body.clone())
                    .map_err(|_| command_request_invalid())?;
                return self
                    .service
                    .execute_dev(facts, CrmIntakeCommand::CreateLead { key: request.key.clone(), input })
                    .await
                    .map_err(business);
            }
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
            if self.use_development(request.headers) {
                let facts = self.development_facts(request.headers)?;
                let input: LeadChangeInput = serde_json::from_value(request.body.clone())
                    .map_err(|_| command_request_invalid())?;
                let lead_id = request
                    .lead_id
                    .ok_or_else(command_request_invalid)?
                    .to_owned();
                return self
                    .service
                    .execute_dev(facts, CrmIntakeCommand::QualifyLead { key: request.key.clone(), lead_id, input })
                    .await
                    .map_err(business);
            }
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
        let holding = HoldingId::new("holding-1").unwrap();
        let configuration = CrmIntakeConfiguration::new(
            holding.clone(),
            CompanyId::new("company-1").unwrap(),
        );
        assert_eq!(configuration.holding().as_str(), "holding-1");
        assert_eq!(
            configuration.company().map(CompanyId::as_str),
            Some("company-1")
        );
        assert!(configuration.allows(&holding, &CompanyId::new("company-1").unwrap()));
        assert!(!configuration.allows(&holding, &CompanyId::new("company-2").unwrap()));
        let multi = CrmIntakeConfiguration::with_companies(
            holding.clone(),
            BTreeSet::from([
                CompanyId::new("company-1").unwrap(),
                CompanyId::new("company-2").unwrap(),
            ]),
        );
        assert_eq!(multi.company(), None);
        assert_eq!(multi.companies().len(), 2);
        assert!(multi.allows(&holding, &CompanyId::new("company-2").unwrap()));
        assert!(!multi.allows(&holding, &CompanyId::new("company-3").unwrap()));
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

    fn seeded_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            CONTEXT_USER,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "user-1",
            ),
        );
        headers.insert(
            CONTEXT_COMPANY,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "company-1",
            ),
        );
        headers.insert(
            CONTEXT_ASSIGNMENT,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "assignment-1",
            ),
        );
        headers.insert(
            CONTEXT_REVISION,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static("1"),
        );
        headers.insert(
            CONTEXT_ASSIGNMENT_VERSION,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static("1"),
        );
        headers
    }

    fn seeded_companies() -> BTreeSet<CompanyId> {
        BTreeSet::from([CompanyId::new("company-1").unwrap()])
    }

    #[test]
    fn development_intake_facts_resolve_seeded_context() {
        let facts = development_intake_facts(
            true,
            &seeded_headers(),
            &HoldingId::new("holding-1").unwrap(),
            &seeded_companies(),
            Some("branch-1".into()),
            None,
            1_700_000_000_000,
        )
        .unwrap();
        assert_eq!(facts.user_id.as_str(), "user-1");
        assert_eq!(facts.company_id.as_str(), "company-1");
        assert_eq!(facts.assignment_id.as_str(), "assignment-1");
        assert_eq!(facts.revision, 1);
        assert_eq!(facts.assignment_version, 1);
        assert_eq!(facts.scope_kind, WorkScopeKind::Branch);
        assert!(facts.has_permission("commerce.read"));
        assert!(facts.has_permission("commerce.sales"));
        assert_eq!(facts.lead_actor().company_id, "company-1");
    }

    #[test]
    fn development_intake_facts_deny_missing_duplicate_and_stale_headers() {
        let holding = HoldingId::new("holding-1").unwrap();
        let mut missing = seeded_headers();
        missing.remove(CONTEXT_USER);
        assert_eq!(
            development_intake_facts(true, &missing, &holding, &seeded_companies(), None, None, 1).unwrap_err().code,
            "CRM_SESSION_REQUIRED"
        );
        let mut duplicate = seeded_headers();
        duplicate.append(
            CONTEXT_USER,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "user-2",
            ),
        );
        assert_eq!(
            development_intake_facts(true, &duplicate, &holding, &seeded_companies(), None, None, 1).unwrap_err().code,
            "CRM_SESSION_REQUIRED"
        );
        let mut stale = seeded_headers();
        stale.insert(
            CONTEXT_REVISION,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static("0"),
        );
        assert_eq!(
            development_intake_facts(true, &stale, &holding, &seeded_companies(), None, None, 1).unwrap_err().code,
            "CRM_SESSION_REQUIRED"
        );
    }

    #[test]
    fn development_intake_facts_selector_denies_outside_test_and_development() {
        let denied = development_intake_facts(
            false,
            &seeded_headers(),
            &HoldingId::new("holding-1").unwrap(),
            &seeded_companies(),
            None,
            None,
            1,
        )
        .unwrap_err();
        assert_eq!(denied.code, "CRM_SESSION_REQUIRED");
    }

    #[test]
    fn development_intake_facts_reject_unregistered_company() {
        let denied = development_intake_facts(
            true,
            &seeded_headers(),
            &HoldingId::new("holding-1").unwrap(),
            &BTreeSet::from([CompanyId::new("company-2").unwrap()]),
            None,
            None,
            1,
        )
        .unwrap_err();
        assert_eq!(denied.code, "CRM_SESSION_REQUIRED");
    }

    #[test]
    fn product_session_cookie_presence_blocks_development_route() {
        assert!(!has_product_session_cookie(&seeded_headers()));
        let mut other = seeded_headers();
        other.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "theme=dark",
            ),
        );
        assert!(!has_product_session_cookie(&other));
        let mut similar = seeded_headers();
        similar.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "__Host-erpx-productx=abc",
            ),
        );
        assert!(!has_product_session_cookie(&similar));
        let mut present = seeded_headers();
        present.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "theme=dark; __Host-erpx-product=abc",
            ),
        );
        assert!(has_product_session_cookie(&present));
        let mut empty = seeded_headers();
        empty.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "__Host-erpx-product=",
            ),
        );
        assert!(has_product_session_cookie(&empty));
        let mut duplicated = seeded_headers();
        duplicated.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "__Host-erpx-product=abc; __Host-erpx-product=def",
            ),
        );
        assert!(has_product_session_cookie(&duplicated));
        let mut bare = seeded_headers();
        bare.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "__Host-erpx-product",
            ),
        );
        assert!(has_product_session_cookie(&bare));
        let mut bare_mixed = seeded_headers();
        bare_mixed.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "theme=dark; __Host-erpx-product",
            ),
        );
        assert!(has_product_session_cookie(&bare_mixed));
        let mut malformed_field = seeded_headers();
        malformed_field.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "__Host-erpx-product abc",
            ),
        );
        assert!(has_product_session_cookie(&malformed_field));
        let mut quoted = seeded_headers();
        quoted.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "\"__Host-erpx-product\"=abc",
            ),
        );
        assert!(has_product_session_cookie(&quoted));
        let mut non_utf8 = seeded_headers();
        non_utf8.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_bytes(
                b"__Host-erpx-product=\xc3\xa9",
            )
            .unwrap(),
        );
        assert!(has_product_session_cookie(&non_utf8));
        let mut non_utf8_bare = seeded_headers();
        non_utf8_bare.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_bytes(
                b"__Host-erpx-product\xff",
            )
            .unwrap(),
        );
        assert!(has_product_session_cookie(&non_utf8_bare));
        let mut duplicated_headers = seeded_headers();
        duplicated_headers.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "__Host-erpx-product=abc",
            ),
        );
        duplicated_headers.append(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "__Host-erpx-product=def",
            ),
        );
        assert!(has_product_session_cookie(&duplicated_headers));
        let mut hyphen_similar = seeded_headers();
        hyphen_similar.insert(
            "cookie",
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "__Host-erpx-product-foo=abc",
            ),
        );
        assert!(!has_product_session_cookie(&hyphen_similar));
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
