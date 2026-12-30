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
//! Composition binds [`AttachmentDispatchContext`] once per call,
//! grouping each owner fact port by its owning crate, and calls
//! [`authorize_attachment_target`] at the single dispatch site.
use crate::application::asset_descriptor_policy::{
    AssetDescriptorFactsReadPort,
    authorize_asset_descriptor_attachment_target,
};
use crate::application::brand_policy::{
    BrandFactsReadPort,
    authorize_brand_attachment_target,
};
use crate::application::commerce_fulfillment_policy::{
    CommerceFulfillmentFactsReadPort,
    authorize_commerce_fulfillment_attachment_target,
};
use crate::application::commerce_order_delivery_policy::{
    CommerceOrderDeliveryFactsReadPort,
    authorize_commerce_order_delivery_attachment_target,
};
use crate::application::crm_policy::{
    CrmAccountFactsReadPort,
    CrmOpportunityFactsReadPort,
    authorize_crm_attachment_target,
};
use crate::application::employee_request_policy::{
    EmployeeRequestFactsReadPort,
    authorize_employee_request_attachment_target,
};
use crate::application::expense_claim_policy::{
    ExpenseClaimFactsReadPort,
    authorize_expense_claim_attachment_target,
};
use crate::application::expense_payment_policy::{
    ExpensePaymentFactsReadPort,
    authorize_expense_payment_attachment_target,
};
use crate::application::finance_operations_policy::{
    FinanceOwnerFactsReadPort,
    PosOwnerFactsReadPort,
    PmsOwnerFactsReadPort,
    OvertimeFactsReadPort,
    TimeEntryOwnerFactsReadPort,
    OrganizationOwnerFactsReadPort,
    IamEvidenceOwnerFactsReadPort,
    CompanyReleaseOwnerFactsReadPort,
    PeopleProvisionOwnerFactsReadPort,
    CompanyProvisioningOwnerFactsReadPort,
    authorize_finance_operations_attachment_target,
};
use crate::application::generic_descriptor_policy::{
    GenericDescriptorFactsReadPort,
    authorize_generic_descriptor_attachment_target,
};
use crate::application::inventory_transit_policy::{
    InventoryTransitFactsReadPort,
    authorize_inventory_transit_attachment_target,
};
use crate::application::invoice_payment_policy::{
    InvoicePaymentFactsReadPort,
    authorize_invoice_payment_attachment_target,
};
use crate::application::leave_request_policy::{
    LeaveRequestFactsReadPort,
    authorize_leave_request_attachment_target,
};
use crate::application::legal_item_policy::{
    LegalItemFactsReadPort,
    authorize_legal_item_attachment_target,
};
use crate::application::marketing_campaign_policy::{
    MarketingCampaignFactsReadPort,
    authorize_marketing_campaign_attachment_target,
};
use crate::application::messaging_room_policy::{
    MessagingRoomFactsReadPort,
    authorize_messaging_room_attachment_target,
};
use crate::application::portal_collaboration_policy::{
    PortalBindingFactsReadPort,
    ReadableSocialPostReadPort,
    SupportIncidentFactsReadPort,
    authorize_portal_collaboration_attachment_target,
};
use crate::application::pos_product_image_policy::{
    PosProductImageFactsReadPort,
    authorize_pos_product_image_attachment_target,
};
use crate::application::product_policy::{
    ProductFactsReadPort,
    authorize_product_attachment_target,
};
use crate::application::project_policy::{
    ProjectFactsReadPort,
    authorize_project_attachment_target,
};
use crate::application::purchase_order_receipt_policy::{
    PurchaseOrderReceiptFactsReadPort,
    authorize_purchase_order_receipt_attachment_target,
};
use crate::application::purchase_receipt_policy::{
    PurchaseReceiptFactsReadPort,
    authorize_purchase_receipt_attachment_target,
};
use crate::application::quality_hold_policy::{
    QualityHoldFactsReadPort,
    authorize_quality_hold_attachment_target,
};
use crate::application::records_descriptor_policy::{
    RecordsDescriptorFactsReadPort,
    authorize_records_descriptor_attachment_target,
};
use crate::application::remaining_operational_policy::{
    InventoryTransferFactsReadPort,
    ModuleScopedFactsReadPort,
    CommerceOrderFactsReadPort,
    SupplierBillMatchFactsReadPort,
    InventoryQualitySpecFactsReadPort,
    EcommerceListingFactsReadPort,
    MarketingAssetFactsReadPort,
    ManufacturingSpecFactsReadPort,
    authorize_remaining_operational_attachment_target,
};
use crate::application::sensitive_policy::{
    PeoplePayrollSensitiveFactsReadPort,
    TalentSensitiveFactsReadPort,
    LearningSensitiveFactsReadPort,
    BenefitsSensitiveFactsReadPort,
    EvaluationSensitiveFactsReadPort,
    authorize_sensitive_attachment_target,
};
use crate::application::social_draft_policy::{
    SocialDraftFactsReadPort,
    authorize_social_draft_attachment_target,
};
use crate::application::staff_task_policy::{
    StaffTaskOwnerReadPort,
    authorize_staff_task_attachment_target,
};
use crate::application::support_ticket_policy::{
    SupportTicketFactsReadPort,
    authorize_support_ticket_attachment_target,
};
use crate::application::current_attachment_actor::{
    CurrentActor, CurrentAssignmentReadPort, current_attachment_actor,
};
use crate::domain::current_attachment_actor::AttachmentActorView;
use crate::domain::quality_hold_policy::Operation;
use crate::domain::records_descriptor_policy::field_files_native_required;
use erpx_platform_shared_server::public::BusinessError;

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

pub trait AttachmentDispatchContext<E>: Send + AssetDescriptorFactsReadPort<E> +
    BrandFactsReadPort<E> +
    CommerceFulfillmentFactsReadPort<E> +
    CommerceOrderDeliveryFactsReadPort<E> +
    CrmAccountFactsReadPort<E> +
    CrmOpportunityFactsReadPort<E> +
    EmployeeRequestFactsReadPort<E> +
    ExpenseClaimFactsReadPort<E> +
    ExpensePaymentFactsReadPort<E> +
    FinanceOwnerFactsReadPort<E> +
    PosOwnerFactsReadPort<E> +
    PmsOwnerFactsReadPort<E> +
    OvertimeFactsReadPort<E> +
    TimeEntryOwnerFactsReadPort<E> +
    OrganizationOwnerFactsReadPort<E> +
    IamEvidenceOwnerFactsReadPort<E> +
    CompanyReleaseOwnerFactsReadPort<E> +
    PeopleProvisionOwnerFactsReadPort<E> +
    CompanyProvisioningOwnerFactsReadPort<E> +
    GenericDescriptorFactsReadPort<E> +
    InventoryTransitFactsReadPort<E> +
    InvoicePaymentFactsReadPort<E> +
    LeaveRequestFactsReadPort<E> +
    LegalItemFactsReadPort<E> +
    MarketingCampaignFactsReadPort<E> +
    MessagingRoomFactsReadPort<E> +
    PortalBindingFactsReadPort<E> +
    ReadableSocialPostReadPort<E> +
    SupportIncidentFactsReadPort<E> +
    PosProductImageFactsReadPort<E> +
    ProductFactsReadPort<E> +
    ProjectFactsReadPort<E> +
    PurchaseOrderReceiptFactsReadPort<E> +
    PurchaseReceiptFactsReadPort<E> +
    QualityHoldFactsReadPort<E> +
    RecordsDescriptorFactsReadPort<E> +
    InventoryTransferFactsReadPort<E> +
    ModuleScopedFactsReadPort<E> +
    CommerceOrderFactsReadPort<E> +
    SupplierBillMatchFactsReadPort<E> +
    InventoryQualitySpecFactsReadPort<E> +
    EcommerceListingFactsReadPort<E> +
    MarketingAssetFactsReadPort<E> +
    ManufacturingSpecFactsReadPort<E> +
    PeoplePayrollSensitiveFactsReadPort<E> +
    TalentSensitiveFactsReadPort<E> +
    LearningSensitiveFactsReadPort<E> +
    BenefitsSensitiveFactsReadPort<E> +
    EvaluationSensitiveFactsReadPort<E> +
    SocialDraftFactsReadPort<E> +
    StaffTaskOwnerReadPort<E> +
    SupportTicketFactsReadPort<E> +
    CurrentAssignmentReadPort where E: From<BusinessError> {}

impl<T, E> AttachmentDispatchContext<E> for T
where
    E: From<BusinessError>,
    T: Send + AssetDescriptorFactsReadPort<E> +
    BrandFactsReadPort<E> +
    CommerceFulfillmentFactsReadPort<E> +
    CommerceOrderDeliveryFactsReadPort<E> +
    CrmAccountFactsReadPort<E> +
    CrmOpportunityFactsReadPort<E> +
    EmployeeRequestFactsReadPort<E> +
    ExpenseClaimFactsReadPort<E> +
    ExpensePaymentFactsReadPort<E> +
    FinanceOwnerFactsReadPort<E> +
    PosOwnerFactsReadPort<E> +
    PmsOwnerFactsReadPort<E> +
    OvertimeFactsReadPort<E> +
    TimeEntryOwnerFactsReadPort<E> +
    OrganizationOwnerFactsReadPort<E> +
    IamEvidenceOwnerFactsReadPort<E> +
    CompanyReleaseOwnerFactsReadPort<E> +
    PeopleProvisionOwnerFactsReadPort<E> +
    CompanyProvisioningOwnerFactsReadPort<E> +
    GenericDescriptorFactsReadPort<E> +
    InventoryTransitFactsReadPort<E> +
    InvoicePaymentFactsReadPort<E> +
    LeaveRequestFactsReadPort<E> +
    LegalItemFactsReadPort<E> +
    MarketingCampaignFactsReadPort<E> +
    MessagingRoomFactsReadPort<E> +
    PortalBindingFactsReadPort<E> +
    ReadableSocialPostReadPort<E> +
    SupportIncidentFactsReadPort<E> +
    PosProductImageFactsReadPort<E> +
    ProductFactsReadPort<E> +
    ProjectFactsReadPort<E> +
    PurchaseOrderReceiptFactsReadPort<E> +
    PurchaseReceiptFactsReadPort<E> +
    QualityHoldFactsReadPort<E> +
    RecordsDescriptorFactsReadPort<E> +
    InventoryTransferFactsReadPort<E> +
    ModuleScopedFactsReadPort<E> +
    CommerceOrderFactsReadPort<E> +
    SupplierBillMatchFactsReadPort<E> +
    InventoryQualitySpecFactsReadPort<E> +
    EcommerceListingFactsReadPort<E> +
    MarketingAssetFactsReadPort<E> +
    ManufacturingSpecFactsReadPort<E> +
    PeoplePayrollSensitiveFactsReadPort<E> +
    TalentSensitiveFactsReadPort<E> +
    LearningSensitiveFactsReadPort<E> +
    BenefitsSensitiveFactsReadPort<E> +
    EvaluationSensitiveFactsReadPort<E> +
    SocialDraftFactsReadPort<E> +
    StaffTaskOwnerReadPort<E> +
    SupportTicketFactsReadPort<E> +
    CurrentAssignmentReadPort,
{}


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
pub async fn authorize_attachment_target<E: From<BusinessError>, X: AttachmentDispatchContext<E>>(
    ctx: &mut X,
    actor: &AttachmentDispatchActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
    now: i64,
    catalogue: &[&str],
    role_modules: &[String],
) -> Result<DispatchedAttachmentScope, E> {
    let scope = authorize_attachment_target_inner(
        ctx,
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
        ).into());
    }
    Ok(scope)
}

#[allow(clippy::too_many_arguments)]
async fn authorize_attachment_target_inner<E: From<BusinessError>, X: AttachmentDispatchContext<E>>(
    ctx: &mut X,
    actor: &AttachmentDispatchActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
    now: i64,
    catalogue: &[&str],
    role_modules: &[String],
) -> Result<DispatchedAttachmentScope, E> {
    // Adapter-level guard (adapters/attachments/policy.ts): throws
    // before the dispatcher — and before actor assembly — runs.
    if target_type == "field_service_visit" {
        return Err(field_files_native_required().into());
    }
    let effective_view = current_attachment_actor(
        &mut *ctx,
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
    if let Some(scope) = authorize_portal_collaboration_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_sensitive_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_finance_operations_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_remaining_operational_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_messaging_room_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_legal_item_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_leave_request_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_pos_product_image_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_commerce_order_delivery_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_purchase_receipt_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_commerce_fulfillment_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_purchase_order_receipt_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_quality_hold_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_inventory_transit_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_product_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_project_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_crm_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_marketing_campaign_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_support_ticket_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_employee_request_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_expense_claim_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_expense_payment_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_invoice_payment_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_staff_task_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_social_draft_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_brand_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_asset_descriptor_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_records_descriptor_attachment_target(&mut *ctx,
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
    if let Some(scope) = authorize_generic_descriptor_attachment_target(&mut *ctx,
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
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;
    use crate::domain::current_attachment_actor::CurrentAssignmentFacts;
    use crate::application::asset_descriptor_policy::{AssetDescriptorFactsReadFuture};
    use crate::application::brand_policy::{BrandFactsReadFuture};
    use crate::application::commerce_fulfillment_policy::{CommerceFulfillmentFactsReadFuture};
    use crate::application::commerce_order_delivery_policy::{CommerceOrderDeliveryFactsReadFuture};
    use crate::application::crm_policy::{CrmAccountFactsReadFuture, CrmOpportunityFactsReadFuture};
    use crate::application::employee_request_policy::{EmployeeRequestFactsReadFuture};
    use crate::application::expense_claim_policy::{ExpenseClaimFactsReadFuture};
    use crate::application::expense_payment_policy::{ExpensePaymentFactsReadFuture};
    use crate::application::finance_operations_policy::{FinanceOwnerFactsReadFuture, PosOwnerFactsReadFuture, PmsOwnerFactsReadFuture, OvertimeFactsReadFuture, TimeEntryOwnerFactsReadFuture, OrganizationOwnerFactsReadFuture, IamEvidenceOwnerFactsReadFuture, CompanyReleaseOwnerFactsReadFuture, PeopleProvisionOwnerFactsReadFuture, CompanyProvisioningOwnerFactsReadFuture};
    use crate::application::generic_descriptor_policy::{GenericDescriptorFactsReadFuture};
    use crate::application::inventory_transit_policy::{InventoryTransitFactsReadFuture};
    use crate::application::invoice_payment_policy::{InvoicePaymentFactsReadFuture};
    use crate::application::leave_request_policy::{LeaveRequestFactsReadFuture};
    use crate::application::legal_item_policy::{LegalItemFactsReadFuture};
    use crate::application::marketing_campaign_policy::{MarketingCampaignFactsReadFuture};
    use crate::application::messaging_room_policy::{MessagingRoomFactsReadFuture};
    use crate::application::portal_collaboration_policy::{PortalBindingFactsReadFuture, ReadableSocialPostReadFuture, SupportIncidentFactsReadFuture};
    use crate::application::pos_product_image_policy::{PosProductImageFactsReadFuture};
    use crate::application::product_policy::{ProductFactsReadFuture};
    use crate::application::project_policy::{ProjectFactsReadFuture};
    use crate::application::purchase_order_receipt_policy::{PurchaseOrderReceiptFactsReadFuture};
    use crate::application::purchase_receipt_policy::{PurchaseReceiptFactsReadFuture};
    use crate::application::quality_hold_policy::{QualityHoldFactsReadFuture};
    use crate::application::records_descriptor_policy::{RecordsDescriptorFactsReadFuture};
    use crate::application::remaining_operational_policy::{InventoryTransferFactsReadFuture, ModuleScopedFactsReadFuture, CommerceOrderFactsReadFuture, SupplierBillMatchFactsReadFuture, InventoryQualitySpecFactsReadFuture, EcommerceListingFactsReadFuture, MarketingAssetFactsReadFuture, ManufacturingSpecFactsReadFuture};
    use crate::application::sensitive_policy::{PeoplePayrollSensitiveFactsReadFuture, TalentSensitiveFactsReadFuture, LearningSensitiveFactsReadFuture, BenefitsSensitiveFactsReadFuture, EvaluationSensitiveFactsReadFuture};
    use crate::application::social_draft_policy::{SocialDraftFactsReadFuture};
    use crate::application::staff_task_policy::{StaffTaskOwnerReadFuture};
    use crate::application::support_ticket_policy::{SupportTicketFactsReadFuture};
    use crate::application::current_attachment_actor::AttachmentActorFuture;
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



    // -- exercised stub ports -------------------------------------------

    impl CurrentAssignmentReadPort for Stub {
        fn read_current_assignment<'a>(
            &'a mut self,
            _actor: &'a AttachmentActorView,
            _now: i64,
        ) -> AttachmentActorFuture<'a, Option<CurrentAssignmentFacts>> {
            Box::pin(async move {
                self.record("current_assignment");
                Ok(self.current.clone())
            })
        }
    }

    impl PortalBindingFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_portal_binding<'a>(
            &'a mut self,
            _query: &'a crate::application::portal_collaboration_policy::PortalBindingQuery,
        ) -> PortalBindingFactsReadFuture<'a, Option<crate::domain::portal_collaboration_policy::PortalBindingFacts>, PgTransactionError<BusinessError>> {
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

    impl ModuleScopedFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_module_scoped<'a>(
            &'a mut self,
            _target_type: &'a str,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> ModuleScopedFactsReadFuture<'a, Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>, PgTransactionError<BusinessError>> {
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

    impl QualityHoldFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_quality_hold<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> QualityHoldFactsReadFuture<'a, Option<crate::domain::quality_hold_policy::QualityHoldFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move {
                self.record("quality_hold");
                Ok(Some(crate::domain::quality_hold_policy::QualityHoldFacts {
                    company_id: self.quality_company.clone(),
                    branch_id: Some("branch".into()),
                    version: 3,
                }))
            })
        }

        fn lock_quality_hold_sources<'a>(
            &'a mut self,
        ) -> QualityHoldFactsReadFuture<'a, (), PgTransactionError<BusinessError>> {
            Box::pin(async move { Ok(()) })
        }
}

    impl PurchaseOrderReceiptFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_purchase_order<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PurchaseOrderReceiptFactsReadFuture<'a, Option<crate::domain::purchase_order_receipt_policy::PurchaseOrderReceiptFacts>, PgTransactionError<BusinessError>> {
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

    impl GenericDescriptorFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_generic_descriptor<'a>(
            &'a mut self,
            _target_type: &'a str,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> GenericDescriptorFactsReadFuture<'a, Option<crate::domain::generic_descriptor_policy::GenericDescriptorFacts>, PgTransactionError<BusinessError>> {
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

    impl ReadableSocialPostReadPort<PgTransactionError<BusinessError>> for Stub {
        fn readable_post<'a>(
            &'a mut self,
            _actor: &'a crate::domain::portal_collaboration_policy::PortalCollaborationActor,
            _post_id: &'a str,
            _now: i64,
        ) -> ReadableSocialPostReadFuture<'a, crate::domain::portal_collaboration_policy::SocialPostFacts, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("ReadableSocialPostPort") })
        }
    }

    impl SupportIncidentFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn support_incident<'a>(
            &'a mut self,
            _actor: &'a crate::domain::portal_collaboration_policy::PortalCollaborationActor,
            _target_id: &'a str,
        ) -> SupportIncidentFactsReadFuture<'a, crate::domain::portal_collaboration_policy::SupportIncidentFacts, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("SupportIncidentFactsPort") })
        }
    }

    impl PeoplePayrollSensitiveFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_employee_person<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::EmployeePersonFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_lifecycle_case<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::LifecycleCaseFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_clearance_task<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::ClearanceTaskFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_payroll_run<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::PayrollRunFacts>, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_payroll_advance<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::PayrollAdvanceFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_final_pay<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::ClearanceTaskFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_benefit_plan<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::BenefitPlanFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
    }

    impl TalentSensitiveFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_talent_candidate<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> TalentSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::TalentCandidateFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("TalentSensitiveFactsPort") })
        }
        fn read_talent_offer<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> TalentSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::TalentOfferFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("TalentSensitiveFactsPort") })
        }
    }

    impl LearningSensitiveFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_learning_course<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> LearningSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::LearningCourseFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("LearningSensitiveFactsPort") })
        }
        fn read_learning_assignment<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> LearningSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::LearningAssignmentFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("LearningSensitiveFactsPort") })
        }
    }

    impl BenefitsSensitiveFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_benefit_dependent<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> BenefitsSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::BenefitDependentFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("BenefitsSensitiveFactsPort") })
        }
        fn read_benefit_election<'a>(
            &'a mut self,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> BenefitsSensitiveFactsReadFuture<'a, Option<crate::domain::sensitive_policy::BenefitElectionFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("BenefitsSensitiveFactsPort") })
        }
    }

    impl EvaluationSensitiveFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn evaluation_authority<'a>(
            &'a mut self,
            _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
            _permission: &'a str,
        ) -> EvaluationSensitiveFactsReadFuture<'a, crate::domain::sensitive_policy::SensitiveActor, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("EvaluationSensitiveFactsPort") })
        }
        fn evaluation_assessment<'a>(
            &'a mut self,
            _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
            _target_id: &'a str,
        ) -> EvaluationSensitiveFactsReadFuture<'a, crate::domain::sensitive_policy::EvaluationAssessmentFacts, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("EvaluationSensitiveFactsPort") })
        }
        fn evaluation_definition<'a>(
            &'a mut self,
            _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
            _definition_id: &'a str,
            _kind: &'a str,
        ) -> EvaluationSensitiveFactsReadFuture<'a, crate::domain::sensitive_policy::EvaluationDefinitionFacts, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("EvaluationSensitiveFactsPort") })
        }
    }

    impl FinanceOwnerFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_finance_owner<'a>(
            &'a mut self,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> FinanceOwnerFactsReadFuture<'a, Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("FinanceOwnerFactsPort") })
        }
    }

    impl PosOwnerFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_pos_owner<'a>(
            &'a mut self,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PosOwnerFactsReadFuture<'a, Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PosOwnerFactsPort") })
        }
    }

    impl PmsOwnerFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_pms_kind_owner<'a>(
            &'a mut self,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PmsOwnerFactsReadFuture<'a, Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PmsOwnerFactsPort") })
        }
        fn read_pms_property_owner<'a>(
            &'a mut self,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PmsOwnerFactsReadFuture<'a, Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PmsOwnerFactsPort") })
        }
    }

    impl OvertimeFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn overtime<'a>(
            &'a mut self,
            _actor: &'a crate::domain::finance_operations_policy::FinanceOperationsActor,
            _target_id: &'a str,
        ) -> OvertimeFactsReadFuture<'a, crate::domain::finance_operations_policy::OvertimeFacts, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("OvertimeFactsPort") })
        }
    }

    impl TimeEntryOwnerFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_time_entry_owner<'a>(
            &'a mut self,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> TimeEntryOwnerFactsReadFuture<'a, Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("TimeEntryOwnerFactsPort") })
        }
    }

    impl OrganizationOwnerFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_organization_node<'a>(
            &'a mut self,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> OrganizationOwnerFactsReadFuture<'a, Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("OrganizationOwnerFactsPort") })
        }
        fn read_organization_change<'a>(
            &'a mut self,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> OrganizationOwnerFactsReadFuture<'a, Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("OrganizationOwnerFactsPort") })
        }
    }

    impl IamEvidenceOwnerFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_iam_owner<'a>(
            &'a mut self,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> IamEvidenceOwnerFactsReadFuture<'a, Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("IamEvidenceOwnerFactsPort") })
        }
    }

    impl CompanyReleaseOwnerFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_company_release_owner<'a>(
            &'a mut self,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> CompanyReleaseOwnerFactsReadFuture<'a, Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("CompanyReleaseOwnerFactsPort") })
        }
    }

    impl PeopleProvisionOwnerFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_people_provision_owner<'a>(
            &'a mut self,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PeopleProvisionOwnerFactsReadFuture<'a, Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PeopleProvisionOwnerFactsPort") })
        }
    }

    impl CompanyProvisioningOwnerFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_company_provisioning_owner<'a>(
            &'a mut self,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> CompanyProvisioningOwnerFactsReadFuture<'a, Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("CompanyProvisioningOwnerFactsPort") })
        }
    }

    impl InventoryTransferFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_inventory_transfer<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> InventoryTransferFactsReadFuture<'a, Option<crate::domain::remaining_operational_policy::InventoryTransferFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("InventoryTransferFactsPort") })
        }
    }

    impl CommerceOrderFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_purchase_order<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> CommerceOrderFactsReadFuture<'a, Option<crate::domain::remaining_operational_policy::PurchaseOrderFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("CommerceOrderFactsPort") })
        }
        fn read_signed_quote_order<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> CommerceOrderFactsReadFuture<'a, Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("CommerceOrderFactsPort") })
        }
    }

    impl SupplierBillMatchFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_supplier_bill_match<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> SupplierBillMatchFactsReadFuture<'a, Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("SupplierBillMatchFactsPort") })
        }
    }

    impl InventoryQualitySpecFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_inventory_quality_spec<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> InventoryQualitySpecFactsReadFuture<'a, Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("InventoryQualitySpecFactsPort") })
        }
    }

    impl EcommerceListingFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_ecommerce_listing<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> EcommerceListingFactsReadFuture<'a, Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("EcommerceListingFactsPort") })
        }
    }

    impl MarketingAssetFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_marketing_asset<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> MarketingAssetFactsReadFuture<'a, Option<crate::domain::remaining_operational_policy::MarketingAssetFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("MarketingAssetFactsPort") })
        }
    }

    impl ManufacturingSpecFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_manufacturing_spec<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> ManufacturingSpecFactsReadFuture<'a, Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("ManufacturingSpecFactsPort") })
        }
    }

    impl MessagingRoomFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_messaging_room<'a>(
            &'a mut self,
            _query: &'a crate::application::messaging_room_policy::MessagingRoomQuery,
        ) -> MessagingRoomFactsReadFuture<'a, crate::domain::messaging_room_policy::MessagingRoomFacts, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("MessagingRoomFactsPort") })
        }
    }

    impl LegalItemFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_legal_item<'a>(
            &'a mut self,
            _query: &'a crate::application::legal_item_policy::LegalItemQuery,
        ) -> LegalItemFactsReadFuture<'a, crate::domain::legal_item_policy::LegalItemFacts, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("LegalItemFactsPort") })
        }
    }

    impl LeaveRequestFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_leave_access<'a>(
            &'a mut self,
            _query: &'a crate::application::leave_request_policy::LeaveRequestQuery,
        ) -> LeaveRequestFactsReadFuture<'a, crate::domain::leave_request_policy::LeaveRequestFacts, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("LeaveRequestFactsPort") })
        }
    }

    impl PosProductImageFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_pos_product<'a>(
            &'a mut self,
            _query: &'a crate::application::pos_product_image_policy::PosProductImageQuery,
        ) -> PosProductImageFactsReadFuture<'a, Option<crate::domain::pos_product_image_policy::PosProductImageFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PosProductImageFactsPort") })
        }
    }

    impl CommerceOrderDeliveryFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_sales_delivery<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> CommerceOrderDeliveryFactsReadFuture<'a, Option<crate::domain::commerce_order_delivery_policy::CommerceOrderDeliveryFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("CommerceOrderDeliveryFactsPort") })
        }
    }

    impl PurchaseReceiptFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_purchase_receipt<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PurchaseReceiptFactsReadFuture<'a, Option<crate::domain::purchase_receipt_policy::PurchaseReceiptFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("PurchaseReceiptFactsPort") })
        }
    }

    impl CommerceFulfillmentFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_fulfillment<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> CommerceFulfillmentFactsReadFuture<'a, Option<crate::domain::commerce_fulfillment_policy::CommerceFulfillmentFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("CommerceFulfillmentFactsPort") })
        }
    }

    impl InventoryTransitFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_inventory_transit<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> InventoryTransitFactsReadFuture<'a, Option<crate::domain::inventory_transit_policy::InventoryTransitFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("InventoryTransitFactsPort") })
        }
    }

    impl ProductFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_product<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> ProductFactsReadFuture<'a, Option<crate::domain::product_policy::ProductFacts>, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("ProductFactsPort") })
        }
    }

    impl ProjectFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_project<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
            _user_id: &'a str,
        ) -> ProjectFactsReadFuture<'a, Option<crate::domain::project_policy::ProjectFacts>, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("ProjectFactsPort") })
        }
    }

    impl CrmAccountFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_crm_account<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
            _user_id: &'a str,
            _department_id: Option<&'a str>,
        ) -> CrmAccountFactsReadFuture<'a, Option<crate::domain::crm_policy::CrmAccountFacts>, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("CrmAccountFactsPort") })
        }
    }

    impl CrmOpportunityFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_crm_opportunity<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
        ) -> CrmOpportunityFactsReadFuture<'a, Option<crate::domain::crm_policy::CrmOpportunityFacts>, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("CrmOpportunityFactsPort") })
        }
    }

    impl MarketingCampaignFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_marketing_campaign<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> MarketingCampaignFactsReadFuture<'a, Option<crate::domain::marketing_campaign_policy::MarketingCampaignFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("MarketingCampaignFactsPort") })
        }
    }

    impl SupportTicketFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_ticket<'a>(
            &'a mut self,
            _actor: &'a crate::domain::support_ticket_policy::SupportTicketActor,
            _target_id: &'a str,
        ) -> SupportTicketFactsReadFuture<'a, Option<crate::domain::support_ticket_policy::SupportTicketFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("SupportTicketFactsPort") })
        }
        fn evidence_eligible<'a>(
            &'a mut self,
            _target_id: &'a str,
            _user_id: &'a str,
        ) -> SupportTicketFactsReadFuture<'a, bool, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("SupportTicketFactsPort") })
        }
        fn evidence_guard<'a>(
            &'a mut self,
            _actor: &'a crate::domain::support_ticket_policy::SupportTicketActor,
            _target_id: &'a str,
            _expected_version: i64,
            _key: &'a str,
            _manager: bool,
        ) -> SupportTicketFactsReadFuture<'a, (), PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("SupportTicketFactsPort") })
        }
    }

    impl EmployeeRequestFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_employee_request<'a>(
            &'a mut self,
            _query: &'a crate::application::employee_request_policy::EmployeeRequestQuery,
        ) -> EmployeeRequestFactsReadFuture<'a, crate::domain::employee_request_policy::EmployeeRequestFacts, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("EmployeeRequestFactsPort") })
        }
        fn require_employee_request_upload<'a>(
            &'a mut self,
            _query: &'a crate::application::employee_request_policy::EmployeeRequestQuery,
        ) -> EmployeeRequestFactsReadFuture<'a, (), PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("EmployeeRequestFactsPort") })
        }
    }

    impl ExpenseClaimFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_expense_owner<'a>(
            &'a mut self,
            _actor: &'a crate::domain::expense_claim_policy::ExpenseClaimActor,
            _target_id: &'a str,
        ) -> ExpenseClaimFactsReadFuture<'a, crate::domain::expense_claim_policy::ExpenseClaimOwnerFacts, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("ExpenseClaimFactsPort") })
        }
    }

    impl ExpensePaymentFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_expense_payment_owner<'a>(
            &'a mut self,
            _query: &'a crate::application::expense_payment_policy::ExpensePaymentQuery,
        ) -> ExpensePaymentFactsReadFuture<'a, crate::domain::expense_payment_policy::ExpensePaymentOwnerFacts, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("ExpensePaymentFactsPort") })
        }
    }

    impl InvoicePaymentFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_invoice_payment_owner<'a>(
            &'a mut self,
            _actor: &'a crate::domain::invoice_payment_policy::InvoicePaymentActor,
            _target_id: &'a str,
            _editable: bool,
        ) -> InvoicePaymentFactsReadFuture<'a, crate::domain::invoice_payment_policy::InvoicePaymentOwnerFacts, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("InvoicePaymentFactsPort") })
        }
    }

    impl StaffTaskOwnerReadPort<PgTransactionError<BusinessError>> for Stub {
        fn staff_task_owner<'a>(
            &'a mut self,
            _actor: &'a crate::domain::staff_task_policy::StaffTaskActor,
            _target_id: &'a str,
        ) -> StaffTaskOwnerReadFuture<'a, crate::domain::staff_task_policy::StaffTaskOwnerFacts, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("StaffTaskOwnerPort") })
        }
    }

    impl SocialDraftFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_social_upload_owner<'a>(
            &'a mut self,
            _query: &'a crate::application::social_draft_policy::SocialDraftQuery,
        ) -> SocialDraftFactsReadFuture<'a, crate::domain::social_draft_policy::SocialDraftFacts, PgTransactionError<BusinessError>>
        {
            Box::pin(async move { self.err("SocialDraftFactsPort") })
        }
    }

    impl BrandFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_active_branch<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> BrandFactsReadFuture<'a, bool, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("BrandFactsPort") })
        }
        fn read_active_company<'a>(
            &'a mut self,
            _target_id: &'a str,
        ) -> BrandFactsReadFuture<'a, bool, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("BrandFactsPort") })
        }
    }

    impl AssetDescriptorFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_asset_descriptor<'a>(
            &'a mut self,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> AssetDescriptorFactsReadFuture<'a, Option<crate::domain::asset_descriptor_policy::AssetDescriptorFacts>, PgTransactionError<BusinessError>> {
            Box::pin(async move { self.err("AssetDescriptorFactsPort") })
        }
    }

    impl RecordsDescriptorFactsReadPort<PgTransactionError<BusinessError>> for Stub {
        fn read_records_descriptor<'a>(
            &'a mut self,
            _kind: crate::domain::records_descriptor_policy::RecordsTargetKind,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> RecordsDescriptorFactsReadFuture<'a, Option<crate::domain::records_descriptor_policy::RecordsDescriptorFacts>, PgTransactionError<BusinessError>> {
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
            let _connection = pool.raw().acquire().await.unwrap();
            let catalogue = &["records.read", "quality.read", "commerce.read"];
            let role_modules = &["finance".to_owned()];

            // Adapter guard: field_service_visit refuses 503 before
            // actor assembly or any family port.
            let stub = Stub::new(None);
            let mut ports = stub.clone();
            let error = authorize_attachment_target(
                &mut ports,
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
            let mut ports = stub.clone();
            let scope = authorize_attachment_target(
                &mut ports,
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
            let mut ports = stub.clone();
            let scope = authorize_attachment_target(
                &mut ports,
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
            let mut ports = stub.clone();
            let mut asset_actor = actor("employee", "a1", &["records.read"]);
            asset_actor.modules = vec!["assets".into()];
            let scope = authorize_attachment_target(
                &mut ports,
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
            let mut ports = stub.clone();
            let scope = authorize_attachment_target(
                &mut ports,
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
            let mut ports = stub.clone();
            let scope = authorize_attachment_target(
                &mut ports,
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
            let mut ports = stub.clone();
            let error = authorize_attachment_target(
                &mut ports,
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
            let mut ports = stub.clone();
            let error = authorize_attachment_target(
                &mut ports,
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
            let _connection = pool.raw().acquire().await.unwrap();
            let catalogue = &["quality.read"];
            let role_modules = &["finance".to_owned()];
            let mut stub = Stub::new(Some(current(&["quality.read"])));
            stub.quality_company = "other-company".into();
            let mut ports = stub.clone();
            for _ in 0..2 {
                let error = authorize_attachment_target(
                    &mut ports,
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
