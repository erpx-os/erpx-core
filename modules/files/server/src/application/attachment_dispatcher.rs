//! Single attachment-authorization dispatcher composing every
//! landed per-family authorize fn in exact retained TypeScript
//! dispatcher order (`authorizeAttachmentTarget` in
//! `application/attachments/policy.ts`, plus the production
//! adapter's pre-dispatch `field_service_visit` refusal).
//!
//! Order: field-visit 503 guard → `currentAttachmentActor`
//! assembly → portal-collaboration → sensitive → finance-
//! operations → remaining-operational → messaging_room →
//! legal_item → leave_request → product POS-image dual path →
//! commerce_order_delivery → purchase_receipt →
//! commerce_fulfillment → purchase-order receipt branch →
//! quality holds → inventory_transit → product → project → CRM
//! (account, opportunity) → marketing_campaign → support_ticket →
//! employee_request → expense_claim → expense_payment →
//! invoice_payment → staff_task → social_draft → brands → asset
//! descriptor → records-group descriptor → generic descriptor
//! fallback. First `Some` wins; `None` falls through exactly as
//! retained. A target no branch claims refuses
//! `422 ATTACHMENT_TARGET_UNSUPPORTED` (the fallback's terminal
//! refusal).
//!
//! Post-scope purchase witnesses (inventory-lot read, landed-cost,
//! count, transfer, finance document-history, and the adapter's
//! long purchase-hook chain) stay composition duties after this
//! fn returns a scope — documented per family in their modules;
//! nothing here grants by itself beyond the composed decisions.
//!
//! Composition implements [`AttachmentDispatcherPorts`] once,
//! grouping each owner fact port by its owning crate, and calls
//! [`authorize_attachment_target`] at the single dispatch site.
use crate::application::asset_descriptor_policy::{
    AssetDescriptorFactsPort, authorize_asset_descriptor_attachment_target,
};
use crate::application::brand_policy::{BrandFactsPort, authorize_brand_attachment_target};
use crate::application::commerce_fulfillment_policy::{
    CommerceFulfillmentFactsPort, authorize_commerce_fulfillment_attachment_target,
};
use crate::application::commerce_order_delivery_policy::{
    CommerceOrderDeliveryFactsPort, authorize_commerce_order_delivery_attachment_target,
};
use crate::application::crm_policy::{
    CrmAccountFactsPort, CrmOpportunityFactsPort, authorize_crm_attachment_target,
};
use crate::application::current_attachment_actor::{CurrentActor, current_attachment_actor};
use crate::application::employee_request_policy::{
    EmployeeRequestFactsPort, authorize_employee_request_attachment_target,
};
use crate::application::expense_claim_policy::{
    ExpenseClaimFactsPort, authorize_expense_claim_attachment_target,
};
use crate::application::expense_payment_policy::{
    ExpensePaymentFactsPort, authorize_expense_payment_attachment_target,
};
use crate::application::finance_operations_policy::{
    CompanyProvisioningOwnerFactsPort, CompanyReleaseOwnerFactsPort, FinanceOwnerFactsPort,
    IamEvidenceOwnerFactsPort, OrganizationOwnerFactsPort, OvertimeFactsPort,
    PeopleProvisionOwnerFactsPort, PmsOwnerFactsPort, PosOwnerFactsPort, TimeEntryOwnerFactsPort,
    authorize_finance_operations_attachment_target,
};
use crate::application::generic_descriptor_policy::{
    GenericDescriptorFactsPort, authorize_generic_descriptor_attachment_target,
};
use crate::application::inventory_transit_policy::{
    InventoryTransitFactsPort, authorize_inventory_transit_attachment_target,
};
use crate::application::invoice_payment_policy::{
    InvoicePaymentFactsPort, authorize_invoice_payment_attachment_target,
};
use crate::application::leave_request_policy::{
    LeaveRequestFactsPort, authorize_leave_request_attachment_target,
};
use crate::application::legal_item_policy::{
    LegalItemFactsPort, authorize_legal_item_attachment_target,
};
use crate::application::marketing_campaign_policy::{
    MarketingCampaignFactsPort, authorize_marketing_campaign_attachment_target,
};
use crate::application::messaging_room_policy::{
    MessagingRoomFactsPort, authorize_messaging_room_attachment_target,
};
use crate::application::portal_collaboration_policy::{
    PortalBindingFactsPort, ReadableSocialPostPort, SupportIncidentFactsPort,
    authorize_portal_collaboration_attachment_target,
};
use crate::application::pos_product_image_policy::{
    PosProductImageFactsPort, authorize_pos_product_image_attachment_target,
};
use crate::application::product_policy::{ProductFactsPort, authorize_product_attachment_target};
use crate::application::project_policy::{ProjectFactsPort, authorize_project_attachment_target};
use crate::application::purchase_order_receipt_policy::{
    PurchaseOrderReceiptFactsPort, authorize_purchase_order_receipt_attachment_target,
};
use crate::application::purchase_receipt_policy::{
    PurchaseReceiptFactsPort, authorize_purchase_receipt_attachment_target,
};
use crate::application::quality_hold_policy::{
    QualityHoldFactsPort, authorize_quality_hold_attachment_target,
};
use crate::application::records_descriptor_policy::{
    RecordsDescriptorFactsPort, authorize_records_descriptor_attachment_target,
};
use crate::application::remaining_operational_policy::{
    CommerceOrderFactsPort, EcommerceListingFactsPort, InventoryQualitySpecFactsPort,
    InventoryTransferFactsPort, ManufacturingSpecFactsPort, MarketingAssetFactsPort,
    ModuleScopedFactsPort, SupplierBillMatchFactsPort,
    authorize_remaining_operational_attachment_target,
};
use crate::application::sensitive_policy::{
    BenefitsSensitiveFactsPort, EvaluationSensitiveFactsPort, LearningSensitiveFactsPort,
    PeoplePayrollSensitiveFactsPort, TalentSensitiveFactsPort,
    authorize_sensitive_attachment_target,
};
use crate::application::social_draft_policy::{
    SocialDraftFactsPort, authorize_social_draft_attachment_target,
};
use crate::application::staff_task_policy::{
    StaffTaskOwnerPort, authorize_staff_task_attachment_target,
};
use crate::application::support_ticket_policy::{
    SupportTicketFactsPort, authorize_support_ticket_attachment_target,
};
use crate::domain::current_attachment_actor::AttachmentActorView;
use crate::domain::quality_hold_policy::Operation;
use crate::domain::records_descriptor_policy::field_files_native_required;
use crate::public::current_attachment_actor::CurrentAssignmentFactsPort;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

/// The superset actor the dispatcher accepts (post-assembly extras
/// ride along: portal email, brand holding, finance assignment
/// scope, remaining-operational person aliases). Composition
/// builds it from the retained work context; permissions/modules
/// are replaced by the effective actor inside the chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentDispatchActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub email: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub holding_id: String,
    pub assignment_scope: String,
    pub scope_kind: String,
    pub person_user_ids: Vec<String>,
    pub session_id: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub expires_at: i64,
}

impl AttachmentDispatchActor {
    fn view(&self) -> AttachmentActorView {
        AttachmentActorView {
            user_id: self.user_id.clone(),
            company_id: self.company_id.clone(),
            assignment_id: self.assignment_id.clone(),
            role: self.role.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
            permissions: self.permissions.clone(),
            modules: self.modules.clone(),
        }
    }

    fn with_effective(&self, effective: AttachmentActorView) -> Self {
        Self {
            user_id: effective.user_id,
            company_id: effective.company_id,
            assignment_id: effective.assignment_id,
            role: effective.role,
            email: self.email.clone(),
            branch_id: effective.branch_id,
            department_id: effective.department_id,
            permissions: effective.permissions,
            modules: effective.modules,
            holding_id: self.holding_id.clone(),
            assignment_scope: self.assignment_scope.clone(),
            scope_kind: self.scope_kind.clone(),
            person_user_ids: self.person_user_ids.clone(),
            session_id: self.session_id.clone(),
            branch_slug: self.branch_slug.clone(),
            department_slug: self.department_slug.clone(),
            expires_at: self.expires_at,
        }
    }

    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// The unified scope every family returns (identical field shape
/// across all landed family scopes; exact bigint version).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DispatchedAttachmentScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

macro_rules! scope_from {
    ($ty:ty) => {
        impl From<$ty> for DispatchedAttachmentScope {
            fn from(scope: $ty) -> Self {
                Self {
                    company_id: scope.company_id,
                    branch_id: scope.branch_id,
                    department_id: scope.department_id,
                    version: scope.version,
                    editable: scope.editable,
                }
            }
        }
    };
}

use crate::domain::asset_descriptor_policy::AssetDescriptorScope;
use crate::domain::brand_policy::BrandScope;
use crate::domain::commerce_fulfillment_policy::CommerceFulfillmentScope;
use crate::domain::commerce_order_delivery_policy::CommerceOrderDeliveryScope;
use crate::domain::crm_policy::CrmScope;
use crate::domain::employee_request_policy::EmployeeRequestScope;
use crate::domain::expense_claim_policy::ExpenseClaimScope;
use crate::domain::expense_payment_policy::ExpensePaymentScope;
use crate::domain::finance_operations_policy::FinanceOperationsScope;
use crate::domain::generic_descriptor_policy::GenericDescriptorScope;
use crate::domain::inventory_transit_policy::InventoryTransitScope;
use crate::domain::invoice_payment_policy::InvoicePaymentScope;
use crate::domain::leave_request_policy::LeaveRequestScope;
use crate::domain::legal_item_policy::LegalItemScope;
use crate::domain::marketing_campaign_policy::MarketingCampaignScope;
use crate::domain::messaging_room_policy::MessagingRoomScope;
use crate::domain::portal_collaboration_policy::PortalCollaborationScope;
use crate::domain::pos_product_image_policy::PosProductImageScope;
use crate::domain::product_policy::ProductScope;
use crate::domain::project_policy::ProjectScope;
use crate::domain::purchase_order_receipt_policy::PurchaseOrderReceiptScope;
use crate::domain::purchase_receipt_policy::PurchaseReceiptScope;
use crate::domain::quality_hold_policy::QualityHoldScope;
use crate::domain::records_descriptor_policy::RecordsDescriptorScope;
use crate::domain::remaining_operational_policy::RemainingOperationalScope;
use crate::domain::sensitive_policy::SensitiveAttachmentScope;
use crate::domain::social_draft_policy::SocialDraftScope;
use crate::domain::staff_task_policy::StaffTaskScope;
use crate::domain::support_ticket_policy::SupportTicketScope;

scope_from!(AssetDescriptorScope);
scope_from!(BrandScope);
scope_from!(CommerceFulfillmentScope);
scope_from!(CommerceOrderDeliveryScope);
scope_from!(CrmScope);
scope_from!(EmployeeRequestScope);
scope_from!(ExpenseClaimScope);
scope_from!(ExpensePaymentScope);
scope_from!(FinanceOperationsScope);
scope_from!(GenericDescriptorScope);
scope_from!(InventoryTransitScope);
scope_from!(InvoicePaymentScope);
scope_from!(LeaveRequestScope);
scope_from!(LegalItemScope);
scope_from!(MarketingCampaignScope);
scope_from!(MessagingRoomScope);
scope_from!(PortalCollaborationScope);
scope_from!(PosProductImageScope);
scope_from!(ProductScope);
scope_from!(ProjectScope);
scope_from!(PurchaseOrderReceiptScope);
scope_from!(PurchaseReceiptScope);
scope_from!(QualityHoldScope);
scope_from!(RecordsDescriptorScope);
scope_from!(RemainingOperationalScope);
scope_from!(SensitiveAttachmentScope);
scope_from!(SocialDraftScope);
scope_from!(StaffTaskScope);
scope_from!(SupportTicketScope);

/// Aggregate ports composition implements once, grouped by owning
/// crate per family. Each accessor returns the family's landed
/// facts-port trait object; the dispatcher never reads SQL itself.
pub trait AttachmentDispatcherPorts: Send + Sync {
    type CurrentAssignment: CurrentAssignmentFactsPort;
    type PortalBinding: PortalBindingFactsPort;
    type PortalSocial: ReadableSocialPostPort;
    type PortalIncident: SupportIncidentFactsPort;
    type SensitivePeoplePayroll: PeoplePayrollSensitiveFactsPort;
    type SensitiveTalent: TalentSensitiveFactsPort;
    type SensitiveLearning: LearningSensitiveFactsPort;
    type SensitiveBenefits: BenefitsSensitiveFactsPort;
    type SensitiveEvaluation: EvaluationSensitiveFactsPort;
    type Finance: FinanceOwnerFactsPort;
    type FinancePos: PosOwnerFactsPort;
    type FinancePms: PmsOwnerFactsPort;
    type FinanceOvertime: OvertimeFactsPort;
    type FinanceTimeEntry: TimeEntryOwnerFactsPort;
    type FinanceOrganization: OrganizationOwnerFactsPort;
    type FinanceIam: IamEvidenceOwnerFactsPort;
    type FinanceRelease: CompanyReleaseOwnerFactsPort;
    type FinanceProvision: PeopleProvisionOwnerFactsPort;
    type FinanceProvisioning: CompanyProvisioningOwnerFactsPort;
    type RemainingTransfer: InventoryTransferFactsPort;
    type RemainingModuleScoped: ModuleScopedFactsPort;
    type RemainingCommerce: CommerceOrderFactsPort;
    type RemainingBillMatch: SupplierBillMatchFactsPort;
    type RemainingQualitySpec: InventoryQualitySpecFactsPort;
    type RemainingEcommerce: EcommerceListingFactsPort;
    type RemainingMarketing: MarketingAssetFactsPort;
    type RemainingManufacturing: ManufacturingSpecFactsPort;
    type Messaging: MessagingRoomFactsPort;
    type Legal: LegalItemFactsPort;
    type Leave: LeaveRequestFactsPort;
    type PosProduct: PosProductImageFactsPort;
    type Delivery: CommerceOrderDeliveryFactsPort;
    type PurchaseReceipt: PurchaseReceiptFactsPort;
    type Fulfillment: CommerceFulfillmentFactsPort;
    type PurchaseOrderReceipt: PurchaseOrderReceiptFactsPort;
    type Quality: QualityHoldFactsPort;
    type Transit: InventoryTransitFactsPort;
    type Product: ProductFactsPort;
    type Project: ProjectFactsPort;
    type CrmAccount: CrmAccountFactsPort;
    type CrmOpportunity: CrmOpportunityFactsPort;
    type Marketing: MarketingCampaignFactsPort;
    type Support: SupportTicketFactsPort;
    type Employee: EmployeeRequestFactsPort;
    type ExpenseClaim: ExpenseClaimFactsPort;
    type ExpensePayment: ExpensePaymentFactsPort;
    type InvoicePayment: InvoicePaymentFactsPort;
    type StaffTask: StaffTaskOwnerPort;
    type Social: SocialDraftFactsPort;
    type Brand: BrandFactsPort;
    type Asset: AssetDescriptorFactsPort;
    type Records: RecordsDescriptorFactsPort;
    type Generic: GenericDescriptorFactsPort;
    fn current_assignment(&self) -> &Self::CurrentAssignment;
    fn portal_binding(&self) -> &Self::PortalBinding;
    fn portal_social(&self) -> &Self::PortalSocial;
    fn portal_incident(&self) -> &Self::PortalIncident;
    fn sensitive_people_payroll(&self) -> &Self::SensitivePeoplePayroll;
    fn sensitive_talent(&self) -> &Self::SensitiveTalent;
    fn sensitive_learning(&self) -> &Self::SensitiveLearning;
    fn sensitive_benefits(&self) -> &Self::SensitiveBenefits;
    fn sensitive_evaluation(&self) -> &Self::SensitiveEvaluation;
    fn finance(&self) -> &Self::Finance;
    fn finance_pos(&self) -> &Self::FinancePos;
    fn finance_pms(&self) -> &Self::FinancePms;
    fn finance_overtime(&self) -> &Self::FinanceOvertime;
    fn finance_time_entry(&self) -> &Self::FinanceTimeEntry;
    fn finance_organization(&self) -> &Self::FinanceOrganization;
    fn finance_iam(&self) -> &Self::FinanceIam;
    fn finance_release(&self) -> &Self::FinanceRelease;
    fn finance_provision(&self) -> &Self::FinanceProvision;
    fn finance_provisioning(&self) -> &Self::FinanceProvisioning;
    fn remaining_transfer(&self) -> &Self::RemainingTransfer;
    fn remaining_module_scoped(&self) -> &Self::RemainingModuleScoped;
    fn remaining_commerce(&self) -> &Self::RemainingCommerce;
    fn remaining_bill_match(&self) -> &Self::RemainingBillMatch;
    fn remaining_quality_spec(&self) -> &Self::RemainingQualitySpec;
    fn remaining_ecommerce(&self) -> &Self::RemainingEcommerce;
    fn remaining_marketing(&self) -> &Self::RemainingMarketing;
    fn remaining_manufacturing(&self) -> &Self::RemainingManufacturing;
    fn messaging(&self) -> &Self::Messaging;
    fn legal(&self) -> &Self::Legal;
    fn leave(&self) -> &Self::Leave;
    fn pos_product(&self) -> &Self::PosProduct;
    fn delivery(&self) -> &Self::Delivery;
    fn purchase_receipt(&self) -> &Self::PurchaseReceipt;
    fn fulfillment(&self) -> &Self::Fulfillment;
    fn purchase_order_receipt(&self) -> &Self::PurchaseOrderReceipt;
    fn quality(&self) -> &Self::Quality;
    fn transit(&self) -> &Self::Transit;
    fn product(&self) -> &Self::Product;
    fn project(&self) -> &Self::Project;
    fn crm_account(&self) -> &Self::CrmAccount;
    fn crm_opportunity(&self) -> &Self::CrmOpportunity;
    fn marketing(&self) -> &Self::Marketing;
    fn support(&self) -> &Self::Support;
    fn employee(&self) -> &Self::Employee;
    fn expense_claim(&self) -> &Self::ExpenseClaim;
    fn expense_payment(&self) -> &Self::ExpensePayment;
    fn invoice_payment(&self) -> &Self::InvoicePayment;
    fn staff_task(&self) -> &Self::StaffTask;
    fn social(&self) -> &Self::Social;
    fn brand(&self) -> &Self::Brand;
    fn asset(&self) -> &Self::Asset;
    fn records(&self) -> &Self::Records;
    fn generic(&self) -> &Self::Generic;
}

fn wire_name(operation: Operation) -> &'static str {
    match operation {
        Operation::Read => "read",
        Operation::Write => "write",
        Operation::Bind => "bind",
        Operation::Publish => "publish",
        Operation::Withdraw => "withdraw",
        Operation::Revoke => "revoke",
        Operation::RevokeHistory => "revoke-history",
    }
}

macro_rules! conv_op {
    ($ty:ty, $operation:expr) => {
        <$ty>::from_wire(wire_name($operation)).expect("known operation")
    };
}

/// The single dispatch entry point. `catalogue` and
/// `role_modules` are the identity-catalogue inputs of the
/// current-actor assembly (see `current_attachment_actor`).
/// Returns the first claiming family's scope, or the retained
/// terminal refusals: field-visit 503 before everything, missing
/// current assignment 404, and unsupported target 422.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_attachment_target<P: AttachmentDispatcherPorts>(
    c: &mut PgConnection,
    ports: &P,
    actor: &AttachmentDispatchActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
    now: i64,
    catalogue: &[&str],
    role_modules: &[String],
) -> Result<DispatchedAttachmentScope, PgTransactionError<BusinessError>> {
    let scope = authorize_attachment_target_inner(
        c,
        ports,
        actor,
        target_type,
        purpose_key,
        target_id,
        operation,
        now,
        catalogue,
        role_modules,
    )
    .await?;
    if scope.company_id.is_empty() || scope.company_id != actor.company_id {
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Forbidden,
            "ATTACHMENT_CROSS_COMPANY",
            "Files cannot cross Companies.",
        )
        .into());
    }
    Ok(scope)
}

#[allow(clippy::too_many_arguments)]
async fn authorize_attachment_target_inner<P: AttachmentDispatcherPorts>(
    c: &mut PgConnection,
    ports: &P,
    actor: &AttachmentDispatchActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
    now: i64,
    catalogue: &[&str],
    role_modules: &[String],
) -> Result<DispatchedAttachmentScope, PgTransactionError<BusinessError>> {
    // Adapter-level guard (adapters/attachments/policy.ts): throws
    // before the dispatcher — and before actor assembly — runs.
    if target_type == "field_service_visit" {
        return Err(field_files_native_required().into());
    }
    let mut bound_current = ports.current_assignment().bind_current(c);
    let effective_view = current_attachment_actor(
        &mut bound_current,
        &actor.view(),
        CurrentActor {
            target_type,
            target_id,
            now,
            catalogue,
            role_modules,
        },
    )
    .await?;
    let actor = actor.with_effective(effective_view);

    // 1. Portal collaboration (incl. synthetic customer actors).
    if let Some(scope) = authorize_portal_collaboration_attachment_target(
        c,
        ports.portal_binding(),
        ports.portal_social(),
        ports.portal_incident(),
        &crate::domain::portal_collaboration_policy::PortalCollaborationActor {
            user_id: actor.user_id.clone(),
            email: actor.email.clone(),
            company_id: actor.company_id.clone(),
            role: actor.role.clone(),
            assignment_id: actor.assignment_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            commerce_read: actor.has("commerce.read"),
            support_read: actor.has("support.read"),
            support_manage: actor.has("support.manage"),
            support_work: actor.has("support.work"),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(
            crate::domain::portal_collaboration_policy::Operation,
            operation
        ),
        now,
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 2. Sensitive internal policy.
    if let Some(scope) = authorize_sensitive_attachment_target(
        c,
        ports.sensitive_people_payroll(),
        ports.sensitive_talent(),
        ports.sensitive_learning(),
        ports.sensitive_benefits(),
        ports.sensitive_evaluation(),
        &crate::domain::sensitive_policy::SensitiveActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::sensitive_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 3. Finance operations.
    if let Some(scope) = authorize_finance_operations_attachment_target(
        c,
        ports.finance(),
        ports.finance_pos(),
        ports.finance_pms(),
        ports.finance_overtime(),
        ports.finance_time_entry(),
        ports.finance_organization(),
        ports.finance_iam(),
        ports.finance_release(),
        ports.finance_provision(),
        ports.finance_provisioning(),
        &crate::domain::finance_operations_policy::FinanceOperationsActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
            assignment_scope: actor.assignment_scope.clone(),
            scope_kind: actor.scope_kind.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(
            crate::domain::finance_operations_policy::Operation,
            operation
        ),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 4. Remaining operational (direct receipt, module-scoped,
    // supplier promise, signed quote, owned targets).
    if let Some(scope) = authorize_remaining_operational_attachment_target(
        c,
        ports.remaining_transfer(),
        ports.remaining_module_scoped(),
        ports.remaining_commerce(),
        ports.remaining_bill_match(),
        ports.remaining_quality_spec(),
        ports.remaining_ecommerce(),
        ports.remaining_marketing(),
        ports.remaining_manufacturing(),
        &crate::domain::remaining_operational_policy::RemainingOperationalActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
            modules: actor.modules.clone(),
            person_user_ids: actor.person_user_ids.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(
            crate::domain::remaining_operational_policy::Operation,
            operation
        ),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 5. Messaging room.
    if let Some(scope) = authorize_messaging_room_attachment_target(
        c,
        ports.messaging(),
        &crate::domain::messaging_room_policy::MessagingRoomActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
        },
        target_type,
        conv_op!(crate::domain::messaging_room_policy::Operation, operation),
        target_id,
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 6. Legal item (files-side permission precheck inside).
    if let Some(scope) = authorize_legal_item_attachment_target(
        c,
        ports.legal(),
        &crate::domain::legal_item_policy::LegalItemActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            role: actor.role.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::legal_item_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 7. Leave request (operation remap inside its authorize fn).
    if let Some(scope) = authorize_leave_request_attachment_target(
        c,
        ports.leave(),
        &crate::domain::leave_request_policy::LeaveRequestActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
        },
        target_type,
        purpose_key,
        conv_op!(crate::domain::leave_request_policy::Operation, operation),
        target_id,
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 8. Product POS-image dual path (self-gating).
    if let Some(scope) = authorize_pos_product_image_attachment_target(
        c,
        ports.pos_product(),
        &crate::domain::pos_product_image_policy::PosProductImageActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            role: actor.role.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(
            crate::domain::pos_product_image_policy::Operation,
            operation
        ),
        now,
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 9. Commerce order delivery.
    if let Some(scope) = authorize_commerce_order_delivery_attachment_target(
        c,
        ports.delivery(),
        &crate::domain::commerce_order_delivery_policy::CommerceOrderDeliveryActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
            modules: actor.modules.clone(),
        },
        target_type,
        conv_op!(
            crate::domain::commerce_order_delivery_policy::Operation,
            operation
        ),
        target_id,
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 10. Purchase receipt (target type).
    if let Some(scope) = authorize_purchase_receipt_attachment_target(
        c,
        ports.purchase_receipt(),
        &crate::domain::purchase_receipt_policy::PurchaseReceiptActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::purchase_receipt_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 11. Commerce fulfillment.
    if let Some(scope) = authorize_commerce_fulfillment_attachment_target(
        c,
        ports.fulfillment(),
        &crate::domain::commerce_fulfillment_policy::CommerceFulfillmentActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(
            crate::domain::commerce_fulfillment_policy::Operation,
            operation
        ),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 12. Dedicated purchase-order receipt purposes.
    if let Some(scope) = authorize_purchase_order_receipt_attachment_target(
        c,
        ports.purchase_order_receipt(),
        &crate::domain::purchase_order_receipt_policy::PurchaseOrderReceiptActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        operation,
        target_id,
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 13. Quality holds.
    if let Some(scope) = authorize_quality_hold_attachment_target(
        c,
        ports.quality(),
        &crate::domain::quality_hold_policy::QualityHoldActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::quality_hold_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 14. Inventory transit.
    if let Some(scope) = authorize_inventory_transit_attachment_target(
        c,
        ports.transit(),
        &crate::domain::inventory_transit_policy::InventoryTransitActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(
            crate::domain::inventory_transit_policy::Operation,
            operation
        ),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 15. Product.
    if let Some(scope) = authorize_product_attachment_target(
        c,
        ports.product(),
        &crate::domain::product_policy::ProductActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::product_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 16. Project.
    if let Some(scope) = authorize_project_attachment_target(
        c,
        ports.project(),
        &crate::domain::project_policy::ProjectActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::project_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 17. CRM accounts and opportunities.
    if let Some(scope) = authorize_crm_attachment_target(
        c,
        ports.crm_account(),
        ports.crm_opportunity(),
        &crate::domain::crm_policy::CrmActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::crm_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 18. Marketing campaign.
    if let Some(scope) = authorize_marketing_campaign_attachment_target(
        c,
        ports.marketing(),
        &crate::domain::marketing_campaign_policy::MarketingCampaignActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            permissions: actor.permissions.clone(),
            modules: actor.modules.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(
            crate::domain::marketing_campaign_policy::Operation,
            operation
        ),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 19. Support ticket.
    if let Some(scope) = authorize_support_ticket_attachment_target(
        c,
        ports.support(),
        &crate::domain::support_ticket_policy::SupportTicketActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::support_ticket_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 20. Employee request.
    if let Some(scope) = authorize_employee_request_attachment_target(
        c,
        ports.employee(),
        &crate::domain::employee_request_policy::EmployeeRequestActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            role: actor.role.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::employee_request_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 21. Expense claim.
    if let Some(scope) = authorize_expense_claim_attachment_target(
        c,
        ports.expense_claim(),
        &crate::domain::expense_claim_policy::ExpenseClaimActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::expense_claim_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 22. Expense payment.
    if let Some(scope) = authorize_expense_payment_attachment_target(
        c,
        ports.expense_payment(),
        &crate::domain::expense_payment_policy::ExpensePaymentActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            role: actor.role.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::expense_payment_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 23. Invoice payment.
    if let Some(scope) = authorize_invoice_payment_attachment_target(
        c,
        ports.invoice_payment(),
        &crate::domain::invoice_payment_policy::InvoicePaymentActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::invoice_payment_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 24. Staff task.
    if let Some(scope) = authorize_staff_task_attachment_target(
        c,
        ports.staff_task(),
        &crate::domain::staff_task_policy::StaffTaskActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            role: actor.role.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
            modules: actor.modules.clone(),
            holding_id: actor.holding_id.clone(),
            session_id: actor.session_id.clone(),
            branch_slug: actor.branch_slug.clone(),
            department_slug: actor.department_slug.clone(),
            expires_at: actor.expires_at,
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::staff_task_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 25. Social draft.
    if let Some(scope) = authorize_social_draft_attachment_target(
        c,
        ports.social(),
        &crate::domain::social_draft_policy::SocialDraftActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            role: actor.role.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::social_draft_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 26. Brands.
    if let Some(scope) = authorize_brand_attachment_target(
        c,
        ports.brand(),
        &crate::domain::brand_policy::BrandActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            holding_id: actor.holding_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        target_id,
        conv_op!(crate::domain::brand_policy::Operation, operation),
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 27. Asset descriptor fallback (records.read/write kinds are
    // pre-claimed by remaining-operational module-scoped branch #4;
    // this slot mirrors the retained fallback position).
    if let Some(scope) = authorize_asset_descriptor_attachment_target(
        c,
        ports.asset(),
        &crate::domain::asset_descriptor_policy::AssetActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        conv_op!(crate::domain::quality_hold_policy::Operation, operation),
        target_id,
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 28. Records-group descriptor fallback.
    if let Some(scope) = authorize_records_descriptor_attachment_target(
        c,
        ports.records(),
        &crate::domain::records_descriptor_policy::RecordsActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        conv_op!(crate::domain::quality_hold_policy::Operation, operation),
        target_id,
    )
    .await?
    {
        return Ok(scope.into());
    }

    // 29. Generic descriptor fallback (residual kinds).
    if let Some(scope) = authorize_generic_descriptor_attachment_target(
        c,
        ports.generic(),
        &crate::domain::generic_descriptor_policy::GenericDescriptorActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
        },
        target_type,
        purpose_key,
        conv_op!(crate::domain::quality_hold_policy::Operation, operation),
        target_id,
    )
    .await?
    {
        return Ok(scope.into());
    }

    // Terminal refusal: no branch claimed this target type
    // (retained descriptorScope 422).
    Err(BusinessError::invalid(
        "ATTACHMENT_TARGET_UNSUPPORTED",
        "This record does not have a live attachment adapter.",
    )
    .into())
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::current_attachment_actor::CurrentAssignmentFacts;
    use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
    use std::sync::{Arc, Mutex};

    fn unavailable() -> BusinessError {
        BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Unavailable,
            "STUB_UNAVAILABLE",
            "stub port",
        )
    }

    /// One stub type implementing every family port trait. Reads
    /// are recorded by family name; exercised families return
    /// canned rows, all others refuse loudly (their authorize fns
    /// route by target type before ever calling a port).
    #[derive(Clone)]
    struct Stub {
        calls: Arc<Mutex<Vec<&'static str>>>,
        current: Option<CurrentAssignmentFacts>,
        quality_company: String,
    }

    impl Stub {
        fn new(current: Option<CurrentAssignmentFacts>) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                current,
                quality_company: "company".into(),
            }
        }
        fn called(&self, name: &str) -> bool {
            self.calls.lock().unwrap().contains(&name)
        }
        fn record(&self, name: &'static str) {
            self.calls.lock().unwrap().push(name);
        }
        fn err<T>(&self, name: &'static str) -> Result<T, PgTransactionError<BusinessError>> {
            self.record(name);
            Err(PgTransactionError::Business(unavailable()))
        }
    }

    macro_rules! stub_option {
        ($trait:ty, $method:ident, $name:expr) => {
            fn $method<'a>(
                &'a self,
                _c: &'a mut PgConnection,
                _target_id: &'a str,
                _company_id: &'a str,
            ) -> PgWorkFuture<'a, Option<<Self as StubOut>::Out>, BusinessError> {
                unreachable!()
            }
        };
    }
    struct StubPorts {
        stub: Stub,
    }

    impl AttachmentDispatcherPorts for StubPorts {
        type CurrentAssignment = Stub;
        type PortalBinding = Stub;
        type PortalSocial = Stub;
        type PortalIncident = Stub;
        type SensitivePeoplePayroll = Stub;
        type SensitiveTalent = Stub;
        type SensitiveLearning = Stub;
        type SensitiveBenefits = Stub;
        type SensitiveEvaluation = Stub;
        type Finance = Stub;
        type FinancePos = Stub;
        type FinancePms = Stub;
        type FinanceOvertime = Stub;
        type FinanceTimeEntry = Stub;
        type FinanceOrganization = Stub;
        type FinanceIam = Stub;
        type FinanceRelease = Stub;
        type FinanceProvision = Stub;
        type FinanceProvisioning = Stub;
        type RemainingTransfer = Stub;
        type RemainingModuleScoped = Stub;
        type RemainingCommerce = Stub;
        type RemainingBillMatch = Stub;
        type RemainingQualitySpec = Stub;
        type RemainingEcommerce = Stub;
        type RemainingMarketing = Stub;
        type RemainingManufacturing = Stub;
        type Messaging = Stub;
        type Legal = Stub;
        type Leave = Stub;
        type PosProduct = Stub;
        type Delivery = Stub;
        type PurchaseReceipt = Stub;
        type Fulfillment = Stub;
        type PurchaseOrderReceipt = Stub;
        type Quality = Stub;
        type Transit = Stub;
        type Product = Stub;
        type Project = Stub;
        type CrmAccount = Stub;
        type CrmOpportunity = Stub;
        type Marketing = Stub;
        type Support = Stub;
        type Employee = Stub;
        type ExpenseClaim = Stub;
        type ExpensePayment = Stub;
        type InvoicePayment = Stub;
        type StaffTask = Stub;
        type Social = Stub;
        type Brand = Stub;
        type Asset = Stub;
        type Records = Stub;
        type Generic = Stub;

        fn current_assignment(&self) -> &Self::CurrentAssignment {
            &self.stub
        }
        fn portal_binding(&self) -> &Self::PortalBinding {
            &self.stub
        }
        fn portal_social(&self) -> &Self::PortalSocial {
            &self.stub
        }
        fn portal_incident(&self) -> &Self::PortalIncident {
            &self.stub
        }
        fn sensitive_people_payroll(&self) -> &Self::SensitivePeoplePayroll {
            &self.stub
        }
        fn sensitive_talent(&self) -> &Self::SensitiveTalent {
            &self.stub
        }
        fn sensitive_learning(&self) -> &Self::SensitiveLearning {
            &self.stub
        }
        fn sensitive_benefits(&self) -> &Self::SensitiveBenefits {
            &self.stub
        }
        fn sensitive_evaluation(&self) -> &Self::SensitiveEvaluation {
            &self.stub
        }
        fn finance(&self) -> &Self::Finance {
            &self.stub
        }
        fn finance_pos(&self) -> &Self::FinancePos {
            &self.stub
        }
        fn finance_pms(&self) -> &Self::FinancePms {
            &self.stub
        }
        fn finance_overtime(&self) -> &Self::FinanceOvertime {
            &self.stub
        }
        fn finance_time_entry(&self) -> &Self::FinanceTimeEntry {
            &self.stub
        }
        fn finance_organization(&self) -> &Self::FinanceOrganization {
            &self.stub
        }
        fn finance_iam(&self) -> &Self::FinanceIam {
            &self.stub
        }
        fn finance_release(&self) -> &Self::FinanceRelease {
            &self.stub
        }
        fn finance_provision(&self) -> &Self::FinanceProvision {
            &self.stub
        }
        fn finance_provisioning(&self) -> &Self::FinanceProvisioning {
            &self.stub
        }
        fn remaining_transfer(&self) -> &Self::RemainingTransfer {
            &self.stub
        }
        fn remaining_module_scoped(&self) -> &Self::RemainingModuleScoped {
            &self.stub
        }
        fn remaining_commerce(&self) -> &Self::RemainingCommerce {
            &self.stub
        }
        fn remaining_bill_match(&self) -> &Self::RemainingBillMatch {
            &self.stub
        }
        fn remaining_quality_spec(&self) -> &Self::RemainingQualitySpec {
            &self.stub
        }
        fn remaining_ecommerce(&self) -> &Self::RemainingEcommerce {
            &self.stub
        }
        fn remaining_marketing(&self) -> &Self::RemainingMarketing {
            &self.stub
        }
        fn remaining_manufacturing(&self) -> &Self::RemainingManufacturing {
            &self.stub
        }
        fn messaging(&self) -> &Self::Messaging {
            &self.stub
        }
        fn legal(&self) -> &Self::Legal {
            &self.stub
        }
        fn leave(&self) -> &Self::Leave {
            &self.stub
        }
        fn pos_product(&self) -> &Self::PosProduct {
            &self.stub
        }
        fn delivery(&self) -> &Self::Delivery {
            &self.stub
        }
        fn purchase_receipt(&self) -> &Self::PurchaseReceipt {
            &self.stub
        }
        fn fulfillment(&self) -> &Self::Fulfillment {
            &self.stub
        }
        fn purchase_order_receipt(&self) -> &Self::PurchaseOrderReceipt {
            &self.stub
        }
        fn quality(&self) -> &Self::Quality {
            &self.stub
        }
        fn transit(&self) -> &Self::Transit {
            &self.stub
        }
        fn product(&self) -> &Self::Product {
            &self.stub
        }
        fn project(&self) -> &Self::Project {
            &self.stub
        }
        fn crm_account(&self) -> &Self::CrmAccount {
            &self.stub
        }
        fn crm_opportunity(&self) -> &Self::CrmOpportunity {
            &self.stub
        }
        fn marketing(&self) -> &Self::Marketing {
            &self.stub
        }
        fn support(&self) -> &Self::Support {
            &self.stub
        }
        fn employee(&self) -> &Self::Employee {
            &self.stub
        }
        fn expense_claim(&self) -> &Self::ExpenseClaim {
            &self.stub
        }
        fn expense_payment(&self) -> &Self::ExpensePayment {
            &self.stub
        }
        fn invoice_payment(&self) -> &Self::InvoicePayment {
            &self.stub
        }
        fn staff_task(&self) -> &Self::StaffTask {
            &self.stub
        }
        fn social(&self) -> &Self::Social {
            &self.stub
        }
        fn brand(&self) -> &Self::Brand {
            &self.stub
        }
        fn asset(&self) -> &Self::Asset {
            &self.stub
        }
        fn records(&self) -> &Self::Records {
            &self.stub
        }
        fn generic(&self) -> &Self::Generic {
            &self.stub
        }
    }

    // -- exercised stub ports -------------------------------------------

    impl CurrentAssignmentFactsPort for Stub {
        fn read_current_assignment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a AttachmentActorView,
            _now: i64,
        ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError> {
            Box::pin(async move {
                self.record("current_assignment");
                Ok(self.current.clone())
            })
        }
    }

    impl PortalBindingFactsPort for Stub {
        fn read_portal_binding<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::portal_collaboration_policy::PortalBindingQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::portal_collaboration_policy::PortalBindingFacts>,
            BusinessError,
        > {
            Box::pin(async move {
                self.record("portal_binding");
                Ok(Some(
                    crate::domain::portal_collaboration_policy::PortalBindingFacts {
                        company_id: "company".into(),
                        branch_id: Some("branch".into()),
                        department_id: Some("dept".into()),
                        version: 4,
                    },
                ))
            })
        }
    }

    impl ModuleScopedFactsPort for Stub {
        fn read_module_scoped<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_type: &'a str,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move {
                self.record("module_scoped");
                Ok(Some(
                    crate::domain::remaining_operational_policy::OperationalTargetFacts {
                        company_id: "company".into(),
                        branch_id: Some("branch".into()),
                        department_id: Some("dept".into()),
                        version: 2,
                    },
                ))
            })
        }
    }

    impl QualityHoldFactsPort for Stub {
        fn read_quality_hold<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::quality_hold_policy::QualityHoldFacts>,
            BusinessError,
        > {
            Box::pin(async move {
                self.record("quality_hold");
                Ok(Some(crate::domain::quality_hold_policy::QualityHoldFacts {
                    company_id: self.quality_company.clone(),
                    branch_id: Some("branch".into()),
                    version: 3,
                }))
            })
        }
    }

    impl PurchaseOrderReceiptFactsPort for Stub {
        fn read_purchase_order<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::purchase_order_receipt_policy::PurchaseOrderReceiptFacts>,
            BusinessError,
        > {
            Box::pin(async move {
                self.record("purchase_order_receipt");
                Ok(Some(
                    crate::domain::purchase_order_receipt_policy::PurchaseOrderReceiptFacts {
                        company_id: "company".into(),
                        branch_id: Some("branch".into()),
                        department_id: Some("dept".into()),
                        version: 5,
                    },
                ))
            })
        }
    }

    impl GenericDescriptorFactsPort for Stub {
        fn read_generic_descriptor<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_type: &'a str,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::generic_descriptor_policy::GenericDescriptorFacts>,
            BusinessError,
        > {
            Box::pin(async move {
                self.record("generic_descriptor");
                Ok(Some(
                    crate::domain::generic_descriptor_policy::GenericDescriptorFacts {
                        company_id: "company".into(),
                        branch_id: Some("branch".into()),
                        department_id: Some("dept".into()),
                        version: 6,
                    },
                ))
            })
        }
    }

    impl ReadableSocialPostPort for Stub {
        fn readable_post<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::portal_collaboration_policy::PortalCollaborationActor,
            _post_id: &'a str,
            _now: i64,
        ) -> PgWorkFuture<
            'a,
            crate::domain::portal_collaboration_policy::SocialPostFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("ReadableSocialPostPort") })
        }
    }

    impl SupportIncidentFactsPort for Stub {
        fn support_incident<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::portal_collaboration_policy::PortalCollaborationActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            crate::domain::portal_collaboration_policy::SupportIncidentFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("SupportIncidentFactsPort") })
        }
    }

    impl PeoplePayrollSensitiveFactsPort for Stub {
        fn read_employee_person<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::EmployeePersonFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_lifecycle_case<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::LifecycleCaseFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_clearance_task<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::ClearanceTaskFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_payroll_run<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<'a, Option<crate::domain::sensitive_policy::PayrollRunFacts>, BusinessError>
        {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_payroll_advance<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::PayrollAdvanceFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_final_pay<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::ClearanceTaskFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_benefit_plan<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::BenefitPlanFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
    }

    impl TalentSensitiveFactsPort for Stub {
        fn read_talent_candidate<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::TalentCandidateFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("TalentSensitiveFactsPort") })
        }
        fn read_talent_offer<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::TalentOfferFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("TalentSensitiveFactsPort") })
        }
    }

    impl LearningSensitiveFactsPort for Stub {
        fn read_learning_course<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::LearningCourseFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("LearningSensitiveFactsPort") })
        }
        fn read_learning_assignment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::LearningAssignmentFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("LearningSensitiveFactsPort") })
        }
    }

    impl BenefitsSensitiveFactsPort for Stub {
        fn read_benefit_dependent<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::BenefitDependentFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("BenefitsSensitiveFactsPort") })
        }
        fn read_benefit_election<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::BenefitElectionFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("BenefitsSensitiveFactsPort") })
        }
    }

    impl EvaluationSensitiveFactsPort for Stub {
        fn evaluation_authority<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
            _permission: &'a str,
        ) -> PgWorkFuture<'a, crate::domain::sensitive_policy::SensitiveActor, BusinessError>
        {
            Box::pin(async move { self.err("EvaluationSensitiveFactsPort") })
        }
        fn evaluation_assessment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            crate::domain::sensitive_policy::EvaluationAssessmentFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("EvaluationSensitiveFactsPort") })
        }
        fn evaluation_definition<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
            _definition_id: &'a str,
            _kind: &'a str,
        ) -> PgWorkFuture<
            'a,
            crate::domain::sensitive_policy::EvaluationDefinitionFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("EvaluationSensitiveFactsPort") })
        }
    }

    impl FinanceOwnerFactsPort for Stub {
        fn read_finance_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("FinanceOwnerFactsPort") })
        }
    }

    impl PosOwnerFactsPort for Stub {
        fn read_pos_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PosOwnerFactsPort") })
        }
    }

    impl PmsOwnerFactsPort for Stub {
        fn read_pms_kind_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PmsOwnerFactsPort") })
        }
        fn read_pms_property_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PmsOwnerFactsPort") })
        }
    }

    impl OvertimeFactsPort for Stub {
        fn overtime<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::finance_operations_policy::FinanceOperationsActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<'a, crate::domain::finance_operations_policy::OvertimeFacts, BusinessError>
        {
            Box::pin(async move { self.err("OvertimeFactsPort") })
        }
    }

    impl TimeEntryOwnerFactsPort for Stub {
        fn read_time_entry_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("TimeEntryOwnerFactsPort") })
        }
    }

    impl OrganizationOwnerFactsPort for Stub {
        fn read_organization_node<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("OrganizationOwnerFactsPort") })
        }
        fn read_organization_change<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("OrganizationOwnerFactsPort") })
        }
    }

    impl IamEvidenceOwnerFactsPort for Stub {
        fn read_iam_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("IamEvidenceOwnerFactsPort") })
        }
    }

    impl CompanyReleaseOwnerFactsPort for Stub {
        fn read_company_release_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CompanyReleaseOwnerFactsPort") })
        }
    }

    impl PeopleProvisionOwnerFactsPort for Stub {
        fn read_people_provision_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeopleProvisionOwnerFactsPort") })
        }
    }

    impl CompanyProvisioningOwnerFactsPort for Stub {
        fn read_company_provisioning_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CompanyProvisioningOwnerFactsPort") })
        }
    }

    impl InventoryTransferFactsPort for Stub {
        fn read_inventory_transfer<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::InventoryTransferFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("InventoryTransferFactsPort") })
        }
    }

    impl CommerceOrderFactsPort for Stub {
        fn read_purchase_order<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::PurchaseOrderFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CommerceOrderFactsPort") })
        }
        fn read_signed_quote_order<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CommerceOrderFactsPort") })
        }
    }

    impl SupplierBillMatchFactsPort for Stub {
        fn read_supplier_bill_match<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("SupplierBillMatchFactsPort") })
        }
    }

    impl InventoryQualitySpecFactsPort for Stub {
        fn read_inventory_quality_spec<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("InventoryQualitySpecFactsPort") })
        }
    }

    impl EcommerceListingFactsPort for Stub {
        fn read_ecommerce_listing<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("EcommerceListingFactsPort") })
        }
    }

    impl MarketingAssetFactsPort for Stub {
        fn read_marketing_asset<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::MarketingAssetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("MarketingAssetFactsPort") })
        }
    }

    impl ManufacturingSpecFactsPort for Stub {
        fn read_manufacturing_spec<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("ManufacturingSpecFactsPort") })
        }
    }

    impl MessagingRoomFactsPort for Stub {
        fn read_messaging_room<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::messaging_room_policy::MessagingRoomQuery,
        ) -> PgWorkFuture<'a, crate::domain::messaging_room_policy::MessagingRoomFacts, BusinessError>
        {
            Box::pin(async move { self.err("MessagingRoomFactsPort") })
        }
    }

    impl LegalItemFactsPort for Stub {
        fn read_legal_item<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::legal_item_policy::LegalItemQuery,
        ) -> PgWorkFuture<'a, crate::domain::legal_item_policy::LegalItemFacts, BusinessError>
        {
            Box::pin(async move { self.err("LegalItemFactsPort") })
        }
    }

    impl LeaveRequestFactsPort for Stub {
        fn read_leave_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::leave_request_policy::LeaveRequestQuery,
        ) -> PgWorkFuture<'a, crate::domain::leave_request_policy::LeaveRequestFacts, BusinessError>
        {
            Box::pin(async move { self.err("LeaveRequestFactsPort") })
        }
    }

    impl PosProductImageFactsPort for Stub {
        fn read_pos_product<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::pos_product_image_policy::PosProductImageQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::pos_product_image_policy::PosProductImageFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PosProductImageFactsPort") })
        }
    }

    impl CommerceOrderDeliveryFactsPort for Stub {
        fn read_sales_delivery<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::commerce_order_delivery_policy::CommerceOrderDeliveryFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CommerceOrderDeliveryFactsPort") })
        }
    }

    impl PurchaseReceiptFactsPort for Stub {
        fn read_purchase_receipt<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::purchase_receipt_policy::PurchaseReceiptFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PurchaseReceiptFactsPort") })
        }
    }

    impl CommerceFulfillmentFactsPort for Stub {
        fn read_fulfillment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::commerce_fulfillment_policy::CommerceFulfillmentFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CommerceFulfillmentFactsPort") })
        }
    }

    impl InventoryTransitFactsPort for Stub {
        fn read_inventory_transit<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::inventory_transit_policy::InventoryTransitFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("InventoryTransitFactsPort") })
        }
    }

    impl ProductFactsPort for Stub {
        fn read_product<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<'a, Option<crate::domain::product_policy::ProductFacts>, BusinessError>
        {
            Box::pin(async move { self.err("ProductFactsPort") })
        }
    }

    impl ProjectFactsPort for Stub {
        fn read_project<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
            _user_id: &'a str,
        ) -> PgWorkFuture<'a, Option<crate::domain::project_policy::ProjectFacts>, BusinessError>
        {
            Box::pin(async move { self.err("ProjectFactsPort") })
        }
    }

    impl CrmAccountFactsPort for Stub {
        fn read_crm_account<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
            _user_id: &'a str,
            _department_id: Option<&'a str>,
        ) -> PgWorkFuture<'a, Option<crate::domain::crm_policy::CrmAccountFacts>, BusinessError>
        {
            Box::pin(async move { self.err("CrmAccountFactsPort") })
        }
    }

    impl CrmOpportunityFactsPort for Stub {
        fn read_crm_opportunity<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
        ) -> PgWorkFuture<'a, Option<crate::domain::crm_policy::CrmOpportunityFacts>, BusinessError>
        {
            Box::pin(async move { self.err("CrmOpportunityFactsPort") })
        }
    }

    impl MarketingCampaignFactsPort for Stub {
        fn read_marketing_campaign<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::marketing_campaign_policy::MarketingCampaignFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("MarketingCampaignFactsPort") })
        }
    }

    impl SupportTicketFactsPort for Stub {
        fn read_ticket<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::support_ticket_policy::SupportTicketActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::support_ticket_policy::SupportTicketFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("SupportTicketFactsPort") })
        }
        fn evidence_eligible<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _user_id: &'a str,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            Box::pin(async move { self.err("SupportTicketFactsPort") })
        }
        fn evidence_guard<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::support_ticket_policy::SupportTicketActor,
            _target_id: &'a str,
            _expected_version: i64,
            _key: &'a str,
            _manager: bool,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { self.err("SupportTicketFactsPort") })
        }
    }

    impl EmployeeRequestFactsPort for Stub {
        fn read_employee_request<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::employee_request_policy::EmployeeRequestQuery,
        ) -> PgWorkFuture<
            'a,
            crate::domain::employee_request_policy::EmployeeRequestFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("EmployeeRequestFactsPort") })
        }
        fn require_employee_request_upload<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::employee_request_policy::EmployeeRequestQuery,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { self.err("EmployeeRequestFactsPort") })
        }
    }

    impl ExpenseClaimFactsPort for Stub {
        fn read_expense_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::expense_claim_policy::ExpenseClaimActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            crate::domain::expense_claim_policy::ExpenseClaimOwnerFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("ExpenseClaimFactsPort") })
        }
    }

    impl ExpensePaymentFactsPort for Stub {
        fn read_expense_payment_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::expense_payment_policy::ExpensePaymentQuery,
        ) -> PgWorkFuture<
            'a,
            crate::domain::expense_payment_policy::ExpensePaymentOwnerFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("ExpensePaymentFactsPort") })
        }
    }

    impl InvoicePaymentFactsPort for Stub {
        fn read_invoice_payment_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::invoice_payment_policy::InvoicePaymentActor,
            _target_id: &'a str,
            _editable: bool,
        ) -> PgWorkFuture<
            'a,
            crate::domain::invoice_payment_policy::InvoicePaymentOwnerFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("InvoicePaymentFactsPort") })
        }
    }

    impl StaffTaskOwnerPort for Stub {
        fn staff_task_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::staff_task_policy::StaffTaskActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<'a, crate::domain::staff_task_policy::StaffTaskOwnerFacts, BusinessError>
        {
            Box::pin(async move { self.err("StaffTaskOwnerPort") })
        }
    }

    impl SocialDraftFactsPort for Stub {
        fn read_social_upload_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::social_draft_policy::SocialDraftQuery,
        ) -> PgWorkFuture<'a, crate::domain::social_draft_policy::SocialDraftFacts, BusinessError>
        {
            Box::pin(async move { self.err("SocialDraftFactsPort") })
        }
    }

    impl BrandFactsPort for Stub {
        fn read_active_branch<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            Box::pin(async move { self.err("BrandFactsPort") })
        }
        fn read_active_company<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            Box::pin(async move { self.err("BrandFactsPort") })
        }
    }

    impl AssetDescriptorFactsPort for Stub {
        fn read_asset_descriptor<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::asset_descriptor_policy::AssetDescriptorFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("AssetDescriptorFactsPort") })
        }
    }

    impl RecordsDescriptorFactsPort for Stub {
        fn read_records_descriptor<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _kind: crate::domain::records_descriptor_policy::RecordsTargetKind,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::records_descriptor_policy::RecordsDescriptorFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("RecordsDescriptorFactsPort") })
        }
    }

    fn actor(role: &str, assignment: &str, permissions: &[&str]) -> AttachmentDispatchActor {
        AttachmentDispatchActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            assignment_id: assignment.into(),
            role: role.into(),
            email: "user@example.com".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: vec!["finance".into()],
            holding_id: "holding".into(),
            assignment_scope: "holding".into(),
            scope_kind: "holding".into(),
            person_user_ids: vec!["user-1".into()],
            session_id: "session-1".into(),
            branch_slug: None,
            department_slug: None,
            expires_at: 9_999_999_999_999,
        }
    }

    fn current(permissions: &[&str]) -> CurrentAssignmentFacts {
        CurrentAssignmentFacts {
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            assigned_modules: vec!["finance".into()],
            role_permissions: Vec::new(),
        }
    }

    #[tokio::test]
    async fn dispatcher_precedence_field_guard_synthetic_and_fallbacks_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let catalogue = &["records.read", "quality.read", "commerce.read"];
            let role_modules = &["finance".to_owned()];

            // Adapter guard: field_service_visit refuses 503 before
            // actor assembly or any family port.
            let stub = Stub::new(None);
            let ports = StubPorts { stub: stub.clone() };
            let error = authorize_attachment_target(
                &mut connection,
                &ports,
                &actor("employee", "a1", &[]),
                "field_service_visit",
                "site_photo",
                "visit-1",
                Operation::Read,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FIELD_FILES_NATIVE_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business refusal expected"),
            }
            assert!(!stub.called("current_assignment"));

            // Synthetic customer: assignment port never consulted,
            // portal binding branch claims the target.
            let stub = Stub::new(None);
            let ports = StubPorts { stub: stub.clone() };
            let scope = authorize_attachment_target(
                &mut connection,
                &ports,
                &actor("external_customer", "customer-portal:binding-1", &[]),
                "customer_access_binding",
                "customer_support_evidence",
                "binding-1",
                Operation::Read,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap();
            assert_eq!(scope.version, 4);
            assert!(stub.called("portal_binding"));
            assert!(!stub.called("current_assignment"));

            // Quality hold intercepts before the generic fallback.
            let stub = Stub::new(Some(current(&["quality.read"])));
            let ports = StubPorts { stub: stub.clone() };
            let scope = authorize_attachment_target(
                &mut connection,
                &ports,
                &actor("employee", "a1", &["quality.read"]),
                "quality_hold",
                "defect_photo",
                "hold-1",
                Operation::Read,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap();
            assert_eq!(scope.version, 3);
            assert!(stub.called("quality_hold"));
            assert!(!stub.called("generic_descriptor"));

            // Asset is claimed by remaining-operational
            // module-scoped before the asset descriptor slot.
            let stub = Stub::new(Some(current(&["records.read"])));
            let ports = StubPorts { stub: stub.clone() };
            let mut asset_actor = actor("employee", "a1", &["records.read"]);
            asset_actor.modules = vec!["assets".into()];
            let scope = authorize_attachment_target(
                &mut connection,
                &ports,
                &asset_actor,
                "asset",
                "manual",
                "asset-1",
                Operation::Read,
                1,
                catalogue,
                &["assets".to_owned()],
            )
            .await
            .unwrap();
            assert_eq!(scope.version, 2);
            assert!(stub.called("module_scoped"));
            assert!(!stub.called("asset_descriptor"));

            // Purchase-order receipt purpose intercepts before generic.
            let stub = Stub::new(Some(current(&["commerce.read"])));
            let ports = StubPorts { stub: stub.clone() };
            let scope = authorize_attachment_target(
                &mut connection,
                &ports,
                &actor("employee", "a1", &["commerce.read"]),
                "purchase_order",
                "delivery_note",
                "po-1",
                Operation::Read,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap();
            assert_eq!(scope.version, 5);
            assert!(stub.called("purchase_order_receipt"));
            assert!(!stub.called("generic_descriptor"));

            // Non-receipt purpose falls through to generic.
            let stub = Stub::new(Some(current(&["commerce.read"])));
            let ports = StubPorts { stub: stub.clone() };
            let scope = authorize_attachment_target(
                &mut connection,
                &ports,
                &actor("employee", "a1", &["commerce.read"]),
                "purchase_order",
                "order_document",
                "po-1",
                Operation::Read,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap();
            assert_eq!(scope.version, 6);
            assert!(stub.called("generic_descriptor"));

            // Unknown target type: terminal unsupported refusal.
            let stub = Stub::new(Some(current(&[])));
            let ports = StubPorts { stub: stub.clone() };
            let error = authorize_attachment_target(
                &mut connection,
                &ports,
                &actor("employee", "a1", &[]),
                "unknown_kind",
                "purpose",
                "x-1",
                Operation::Read,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "ATTACHMENT_TARGET_UNSUPPORTED");
                }
                PgTransactionError::Persistence(_) => panic!("business refusal expected"),
            }

            // Missing current assignment refuses before any branch.
            let stub = Stub::new(None);
            let ports = StubPorts { stub: stub.clone() };
            let error = authorize_attachment_target(
                &mut connection,
                &ports,
                &actor("employee", "a1", &["records.read"]),
                "asset",
                "manual",
                "asset-1",
                Operation::Read,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business refusal expected"),
            }
            assert!(!stub.called("module_scoped"));
        })
        .await;
    }

    #[tokio::test]
    async fn dispatcher_refuses_cross_company_scope_idempotently_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let catalogue = &["quality.read"];
            let role_modules = &["finance".to_owned()];
            let mut stub = Stub::new(Some(current(&["quality.read"])));
            stub.quality_company = "other-company".into();
            let ports = StubPorts { stub: stub.clone() };
            for _ in 0..2 {
                let error = authorize_attachment_target(
                    &mut connection,
                    &ports,
                    &actor("employee", "a1", &["quality.read"]),
                    "quality_hold",
                    "defect_photo",
                    "hold-1",
                    Operation::Read,
                    1,
                    catalogue,
                    role_modules,
                )
                .await
                .unwrap_err();
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.code, "ATTACHMENT_CROSS_COMPANY");
                    }
                    PgTransactionError::Persistence(_) => panic!("business refusal expected"),
                }
            }
            assert!(stub.called("quality_hold"));
        })
        .await;
    }
}
