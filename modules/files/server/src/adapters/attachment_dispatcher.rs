use crate::adapters::current_attachment_actor::CurrentAssignmentFactsPort;
use crate::application::attachment_dispatcher::{
    AttachmentDispatchActor, DispatchedAttachmentScope,
};
use crate::application::current_attachment_actor::CurrentAssignmentReadPort;
use crate::domain::current_attachment_actor::{
    AttachmentActorView, CurrentAssignmentFacts,
};
use crate::domain::quality_hold_policy::Operation;
use crate::application::asset_descriptor_policy::{AssetDescriptorFactsReadPort, AssetDescriptorFactsReadFuture};
use crate::public::asset_descriptor_policy::{AssetDescriptorFacts, AssetDescriptorFactsPort};
use crate::application::brand_policy::{BrandFactsReadPort, BrandFactsReadFuture};
use crate::public::brand_policy::{BrandFactsPort};
use crate::application::commerce_fulfillment_policy::{CommerceFulfillmentFactsReadPort, CommerceFulfillmentFactsReadFuture};
use crate::public::commerce_fulfillment_policy::{CommerceFulfillmentFacts, CommerceFulfillmentFactsPort};
use crate::application::commerce_order_delivery_policy::{CommerceOrderDeliveryFactsReadPort, CommerceOrderDeliveryFactsReadFuture};
use crate::public::commerce_order_delivery_policy::{CommerceOrderDeliveryFacts, CommerceOrderDeliveryFactsPort};
use crate::application::crm_policy::{CrmAccountFactsReadPort, CrmOpportunityFactsReadPort, CrmAccountFactsReadFuture, CrmOpportunityFactsReadFuture};
use crate::public::crm_policy::{CrmAccountFacts, CrmAccountFactsPort, CrmOpportunityFacts, CrmOpportunityFactsPort};
use crate::application::employee_request_policy::{EmployeeRequestFactsReadPort, EmployeeRequestFactsReadFuture};
use crate::public::employee_request_policy::{EmployeeRequestFacts, EmployeeRequestFactsPort, EmployeeRequestQuery};
use crate::application::expense_claim_policy::{ExpenseClaimFactsReadPort, ExpenseClaimFactsReadFuture};
use crate::public::expense_claim_policy::{ExpenseClaimActor, ExpenseClaimFactsPort, ExpenseClaimOwnerFacts};
use crate::application::expense_payment_policy::{ExpensePaymentFactsReadPort, ExpensePaymentFactsReadFuture};
use crate::public::expense_payment_policy::{ExpensePaymentFactsPort, ExpensePaymentOwnerFacts, ExpensePaymentQuery};
use crate::application::finance_operations_policy::{FinanceOwnerFactsReadPort, PosOwnerFactsReadPort, PmsOwnerFactsReadPort, OvertimeFactsReadPort, TimeEntryOwnerFactsReadPort, OrganizationOwnerFactsReadPort, IamEvidenceOwnerFactsReadPort, CompanyReleaseOwnerFactsReadPort, PeopleProvisionOwnerFactsReadPort, CompanyProvisioningOwnerFactsReadPort, FinanceOwnerFactsReadFuture, PosOwnerFactsReadFuture, PmsOwnerFactsReadFuture, OvertimeFactsReadFuture, TimeEntryOwnerFactsReadFuture, OrganizationOwnerFactsReadFuture, IamEvidenceOwnerFactsReadFuture, CompanyReleaseOwnerFactsReadFuture, PeopleProvisionOwnerFactsReadFuture, CompanyProvisioningOwnerFactsReadFuture};
use crate::public::finance_operations_policy::{FinanceOwnerFactsPort, PosOwnerFactsPort, PmsOwnerFactsPort, OvertimeFactsPort, TimeEntryOwnerFactsPort, OrganizationOwnerFactsPort, IamEvidenceOwnerFactsPort, CompanyReleaseOwnerFactsPort, PeopleProvisionOwnerFactsPort, CompanyProvisioningOwnerFactsPort, FinanceOperationsActor, FinanceOperationsOwnerFacts, FinanceOperationsOwnerQuery, OvertimeFacts};
use crate::application::generic_descriptor_policy::{GenericDescriptorFactsReadPort, GenericDescriptorFactsReadFuture};
use crate::public::generic_descriptor_policy::{GenericDescriptorFacts, GenericDescriptorFactsPort};
use crate::application::inventory_transit_policy::{InventoryTransitFactsReadPort, InventoryTransitFactsReadFuture};
use crate::public::inventory_transit_policy::{InventoryTransitFacts, InventoryTransitFactsPort};
use crate::application::invoice_payment_policy::{InvoicePaymentFactsReadPort, InvoicePaymentFactsReadFuture};
use crate::public::invoice_payment_policy::{InvoicePaymentActor, InvoicePaymentFactsPort, InvoicePaymentOwnerFacts};
use crate::application::leave_request_policy::{LeaveRequestFactsReadPort, LeaveRequestFactsReadFuture};
use crate::public::leave_request_policy::{LeaveRequestFacts, LeaveRequestFactsPort, LeaveRequestQuery};
use crate::application::legal_item_policy::{LegalItemFactsReadPort, LegalItemFactsReadFuture};
use crate::public::legal_item_policy::{LegalItemFacts, LegalItemFactsPort, LegalItemQuery};
use crate::application::marketing_campaign_policy::{MarketingCampaignFactsReadPort, MarketingCampaignFactsReadFuture};
use crate::public::marketing_campaign_policy::{MarketingCampaignFacts, MarketingCampaignFactsPort};
use crate::application::messaging_room_policy::{MessagingRoomFactsReadPort, MessagingRoomFactsReadFuture};
use crate::public::messaging_room_policy::{MessagingRoomFacts, MessagingRoomFactsPort, MessagingRoomQuery};
use crate::application::portal_collaboration_policy::{PortalBindingFactsReadPort, ReadableSocialPostReadPort, SupportIncidentFactsReadPort, PortalBindingFactsReadFuture, ReadableSocialPostReadFuture, SupportIncidentFactsReadFuture};
use crate::public::portal_collaboration_policy::{PortalBindingFacts, PortalBindingFactsPort, PortalBindingQuery, PortalCollaborationActor, ReadableSocialPostPort, SocialPostFacts, SupportIncidentFacts, SupportIncidentFactsPort, PortalCollaborationVersionPort};
use crate::application::pos_product_image_policy::{PosProductImageFactsReadPort, PosProductImageFactsReadFuture};
use crate::public::pos_product_image_policy::{PosProductImageFacts, PosProductImageFactsPort, PosProductImageQuery};
use crate::application::product_policy::{ProductFactsReadPort, ProductFactsReadFuture};
use crate::public::product_policy::{ProductFacts, ProductFactsPort};
use crate::application::project_policy::{ProjectFactsReadPort, ProjectFactsReadFuture};
use crate::public::project_policy::{ProjectFacts, ProjectFactsPort};
use crate::application::purchase_order_receipt_policy::{PurchaseOrderReceiptFactsReadPort, PurchaseOrderReceiptFactsReadFuture};
use crate::public::purchase_order_receipt_policy::{PurchaseOrderReceiptFacts, PurchaseOrderReceiptFactsPort};
use crate::application::purchase_receipt_policy::{PurchaseReceiptFactsReadPort, PurchaseReceiptFactsReadFuture};
use crate::public::purchase_receipt_policy::{PurchaseReceiptFacts, PurchaseReceiptFactsPort};
use crate::application::quality_hold_policy::{QualityHoldFactsReadPort, QualityHoldFactsReadFuture};
use crate::public::quality_hold_policy::{QualityHoldFacts, QualityHoldFactsPort};
use crate::application::records_descriptor_policy::{RecordsDescriptorFactsReadPort, RecordsDescriptorFactsReadFuture};
use crate::public::records_descriptor_policy::{RecordsDescriptorFacts, RecordsDescriptorFactsPort, RecordsTargetKind};
use crate::application::remaining_operational_policy::{InventoryTransferFactsReadPort, ModuleScopedFactsReadPort, CommerceOrderFactsReadPort, SupplierBillMatchFactsReadPort, InventoryQualitySpecFactsReadPort, EcommerceListingFactsReadPort, MarketingAssetFactsReadPort, ManufacturingSpecFactsReadPort, InventoryTransferFactsReadFuture, ModuleScopedFactsReadFuture, CommerceOrderFactsReadFuture, SupplierBillMatchFactsReadFuture, InventoryQualitySpecFactsReadFuture, EcommerceListingFactsReadFuture, MarketingAssetFactsReadFuture, ManufacturingSpecFactsReadFuture};
use crate::public::remaining_operational_policy::{InventoryTransferFacts, InventoryTransferFactsPort, ModuleScopedFactsPort, CommerceOrderFactsPort, SupplierBillMatchFactsPort, InventoryQualitySpecFactsPort, EcommerceListingFactsPort, MarketingAssetFacts, MarketingAssetFactsPort, ManufacturingSpecFactsPort, OperationalTargetFacts, PurchaseOrderFacts, RemainingOperationalVersionPort};
use crate::application::sensitive_policy::{PeoplePayrollSensitiveFactsReadPort, TalentSensitiveFactsReadPort, LearningSensitiveFactsReadPort, BenefitsSensitiveFactsReadPort, EvaluationSensitiveFactsReadPort, PeoplePayrollSensitiveFactsReadFuture, TalentSensitiveFactsReadFuture, LearningSensitiveFactsReadFuture, BenefitsSensitiveFactsReadFuture, EvaluationSensitiveFactsReadFuture};
use crate::public::sensitive_policy::{PeoplePayrollSensitiveFactsPort, TalentSensitiveFactsPort, LearningSensitiveFactsPort, BenefitsSensitiveFactsPort, EvaluationSensitiveFactsPort, SensitiveVersionPort, BenefitDependentFacts, BenefitElectionFacts, BenefitPlanFacts, ClearanceTaskFacts, EmployeePersonFacts, EvaluationAssessmentFacts, EvaluationDefinitionFacts, LearningAssignmentFacts, LearningCourseFacts, LifecycleCaseFacts, PayrollAdvanceFacts, PayrollRunFacts, SensitiveActor, SensitiveOwnerQuery, TalentCandidateFacts, TalentOfferFacts};
use crate::application::social_draft_policy::{SocialDraftFactsReadPort, SocialDraftFactsReadFuture};
use crate::public::social_draft_policy::{SocialDraftFacts, SocialDraftFactsPort, SocialDraftQuery};
use crate::application::staff_task_policy::{StaffTaskOwnerReadPort, StaffTaskOwnerReadFuture};
use crate::public::staff_task_policy::{StaffTaskActor, StaffTaskOwnerFacts, StaffTaskOwnerPort};
use crate::application::support_ticket_policy::{SupportTicketFactsReadPort, SupportTicketFactsReadFuture};
use crate::public::support_ticket_policy::{SupportTicketActor, SupportTicketFacts, SupportTicketFactsPort};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;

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

pub struct PgDispatchContext<'c, P: AttachmentDispatcherPorts> {
    ports: &'c P,
    c: &'c mut PgConnection,
}

impl<'c, P: AttachmentDispatcherPorts> PgDispatchContext<'c, P> {
    pub fn new(ports: &'c P, c: &'c mut PgConnection) -> Self {
        Self { ports, c }
    }
}

impl<P: AttachmentDispatcherPorts> CurrentAssignmentReadPort for PgDispatchContext<'_, P> {
    fn read_current_assignment<'a>(
        &'a mut self,
        actor: &'a AttachmentActorView,
        now: i64,
    ) -> crate::application::current_attachment_actor::AttachmentActorFuture<'a, Option<CurrentAssignmentFacts>> {
        Box::pin(async move {
            let ports = self.ports;
            let connection = &mut *self.c;
            ports
                .current_assignment()
                .read_current_assignment(connection, actor, now)
                .await
                .map_err(crate::adapters::current_attachment_actor::current_assignment_error)
        })
    }
}

impl<P: AttachmentDispatcherPorts> AssetDescriptorFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_asset_descriptor<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> AssetDescriptorFactsReadFuture<'a, Option<AssetDescriptorFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.asset();
            let connection = &mut *self.c;
            port.read_asset_descriptor(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> BrandFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_active_branch<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> BrandFactsReadFuture<'a, bool, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.brand();
            let connection = &mut *self.c;
            port.read_active_branch(connection, target_id, company_id)
                .await
        })
    }
    fn read_active_company<'a>(
        &'a mut self,
        target_id: &'a str,
    ) -> BrandFactsReadFuture<'a, bool, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.brand();
            let connection = &mut *self.c;
            port.read_active_company(connection, target_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> CommerceFulfillmentFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_fulfillment<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceFulfillmentFactsReadFuture<'a, Option<CommerceFulfillmentFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.fulfillment();
            let connection = &mut *self.c;
            port.read_fulfillment(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> CommerceOrderDeliveryFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_sales_delivery<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceOrderDeliveryFactsReadFuture<'a, Option<CommerceOrderDeliveryFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.delivery();
            let connection = &mut *self.c;
            port.read_sales_delivery(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> CrmAccountFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_crm_account<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        user_id: &'a str,
        department_id: Option<&'a str>,
    ) -> CrmAccountFactsReadFuture<'a, Option<CrmAccountFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.crm_account();
            let connection = &mut *self.c;
            port.read_crm_account(connection, target_id, company_id, branch_id, user_id, department_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> CrmOpportunityFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_crm_opportunity<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmOpportunityFactsReadFuture<'a, Option<CrmOpportunityFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.crm_opportunity();
            let connection = &mut *self.c;
            port.read_crm_opportunity(connection, target_id, company_id, branch_id, department_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> EmployeeRequestFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_employee_request<'a>(
        &'a mut self,
        query: &'a EmployeeRequestQuery,
    ) -> EmployeeRequestFactsReadFuture<'a, EmployeeRequestFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.employee();
            let connection = &mut *self.c;
            port.read_employee_request(connection, query)
                .await
        })
    }
    fn require_employee_request_upload<'a>(
        &'a mut self,
        query: &'a EmployeeRequestQuery,
    ) -> EmployeeRequestFactsReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.employee();
            let connection = &mut *self.c;
            port.require_employee_request_upload(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> ExpenseClaimFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_expense_owner<'a>(
        &'a mut self,
        actor: &'a ExpenseClaimActor,
        target_id: &'a str,
    ) -> ExpenseClaimFactsReadFuture<'a, ExpenseClaimOwnerFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.expense_claim();
            let connection = &mut *self.c;
            port.read_expense_owner(connection, actor, target_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> ExpensePaymentFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_expense_payment_owner<'a>(
        &'a mut self,
        query: &'a ExpensePaymentQuery,
    ) -> ExpensePaymentFactsReadFuture<'a, ExpensePaymentOwnerFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.expense_payment();
            let connection = &mut *self.c;
            port.read_expense_payment_owner(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> FinanceOwnerFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_finance_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> FinanceOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance();
            let connection = &mut *self.c;
            port.read_finance_owner(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> PosOwnerFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_pos_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PosOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance_pos();
            let connection = &mut *self.c;
            port.read_pos_owner(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> PmsOwnerFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_pms_kind_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PmsOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance_pms();
            let connection = &mut *self.c;
            port.read_pms_kind_owner(connection, query)
                .await
        })
    }
    fn read_pms_property_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PmsOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance_pms();
            let connection = &mut *self.c;
            port.read_pms_property_owner(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> OvertimeFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn overtime<'a>(
        &'a mut self,
        actor: &'a FinanceOperationsActor,
        target_id: &'a str,
    ) -> OvertimeFactsReadFuture<'a, OvertimeFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance_overtime();
            let connection = &mut *self.c;
            port.overtime(connection, actor, target_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> TimeEntryOwnerFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_time_entry_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> TimeEntryOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance_time_entry();
            let connection = &mut *self.c;
            port.read_time_entry_owner(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> OrganizationOwnerFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_organization_node<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> OrganizationOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance_organization();
            let connection = &mut *self.c;
            port.read_organization_node(connection, query)
                .await
        })
    }
    fn read_organization_change<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> OrganizationOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance_organization();
            let connection = &mut *self.c;
            port.read_organization_change(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> IamEvidenceOwnerFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_iam_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> IamEvidenceOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance_iam();
            let connection = &mut *self.c;
            port.read_iam_owner(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> CompanyReleaseOwnerFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_company_release_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> CompanyReleaseOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance_release();
            let connection = &mut *self.c;
            port.read_company_release_owner(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> PeopleProvisionOwnerFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_people_provision_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PeopleProvisionOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance_provision();
            let connection = &mut *self.c;
            port.read_people_provision_owner(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> CompanyProvisioningOwnerFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_company_provisioning_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> CompanyProvisioningOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.finance_provisioning();
            let connection = &mut *self.c;
            port.read_company_provisioning_owner(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> GenericDescriptorFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_generic_descriptor<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        company_id: &'a str,
    ) -> GenericDescriptorFactsReadFuture<'a, Option<GenericDescriptorFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.generic();
            let connection = &mut *self.c;
            port.read_generic_descriptor(connection, target_type, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> InventoryTransitFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_inventory_transit<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> InventoryTransitFactsReadFuture<'a, Option<InventoryTransitFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.transit();
            let connection = &mut *self.c;
            port.read_inventory_transit(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> InvoicePaymentFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_invoice_payment_owner<'a>(
        &'a mut self,
        actor: &'a InvoicePaymentActor,
        target_id: &'a str,
        editable: bool,
    ) -> InvoicePaymentFactsReadFuture<'a, InvoicePaymentOwnerFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.invoice_payment();
            let connection = &mut *self.c;
            port.read_invoice_payment_owner(connection, actor, target_id, editable)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> LeaveRequestFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_leave_access<'a>(
        &'a mut self,
        query: &'a LeaveRequestQuery,
    ) -> LeaveRequestFactsReadFuture<'a, LeaveRequestFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.leave();
            let connection = &mut *self.c;
            port.read_leave_access(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> LegalItemFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_legal_item<'a>(
        &'a mut self,
        query: &'a LegalItemQuery,
    ) -> LegalItemFactsReadFuture<'a, LegalItemFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.legal();
            let connection = &mut *self.c;
            port.read_legal_item(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> MarketingCampaignFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_marketing_campaign<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> MarketingCampaignFactsReadFuture<'a, Option<MarketingCampaignFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.marketing();
            let connection = &mut *self.c;
            port.read_marketing_campaign(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> MessagingRoomFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_messaging_room<'a>(
        &'a mut self,
        query: &'a MessagingRoomQuery,
    ) -> MessagingRoomFactsReadFuture<'a, MessagingRoomFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.messaging();
            let connection = &mut *self.c;
            port.read_messaging_room(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> PortalBindingFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_portal_binding<'a>(
        &'a mut self,
        query: &'a PortalBindingQuery,
    ) -> PortalBindingFactsReadFuture<'a, Option<PortalBindingFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.portal_binding();
            let connection = &mut *self.c;
            port.read_portal_binding(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> ReadableSocialPostReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn readable_post<'a>(
        &'a mut self,
        actor: &'a PortalCollaborationActor,
        post_id: &'a str,
        now: i64,
    ) -> ReadableSocialPostReadFuture<'a, SocialPostFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.portal_social();
            let connection = &mut *self.c;
            port.readable_post(connection, actor, post_id, now)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> SupportIncidentFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn support_incident<'a>(
        &'a mut self,
        actor: &'a PortalCollaborationActor,
        target_id: &'a str,
    ) -> SupportIncidentFactsReadFuture<'a, SupportIncidentFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.portal_incident();
            let connection = &mut *self.c;
            port.support_incident(connection, actor, target_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> PosProductImageFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_pos_product<'a>(
        &'a mut self,
        query: &'a PosProductImageQuery,
    ) -> PosProductImageFactsReadFuture<'a, Option<PosProductImageFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.pos_product();
            let connection = &mut *self.c;
            port.read_pos_product(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> ProductFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_product<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> ProductFactsReadFuture<'a, Option<ProductFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.product();
            let connection = &mut *self.c;
            port.read_product(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> ProjectFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_project<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
    ) -> ProjectFactsReadFuture<'a, Option<ProjectFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.project();
            let connection = &mut *self.c;
            port.read_project(connection, target_id, company_id, user_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> PurchaseOrderReceiptFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_purchase_order<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PurchaseOrderReceiptFactsReadFuture<'a, Option<PurchaseOrderReceiptFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.purchase_order_receipt();
            let connection = &mut *self.c;
            port.read_purchase_order(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> PurchaseReceiptFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_purchase_receipt<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PurchaseReceiptFactsReadFuture<'a, Option<PurchaseReceiptFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.purchase_receipt();
            let connection = &mut *self.c;
            port.read_purchase_receipt(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> QualityHoldFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_quality_hold<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> QualityHoldFactsReadFuture<'a, Option<QualityHoldFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.quality();
            let connection = &mut *self.c;
            port.read_quality_hold(connection, target_id, company_id)
                .await
        })
    }
    fn lock_quality_hold_sources<'a>(
        &'a mut self,
    ) -> QualityHoldFactsReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.quality();
            let connection = &mut *self.c;
            port.lock_quality_hold_sources(connection)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> RecordsDescriptorFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_records_descriptor<'a>(
        &'a mut self,
        kind: RecordsTargetKind,
        target_id: &'a str,
        company_id: &'a str,
    ) -> RecordsDescriptorFactsReadFuture<'a, Option<RecordsDescriptorFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.records();
            let connection = &mut *self.c;
            port.read_records_descriptor(connection, kind, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> InventoryTransferFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_inventory_transfer<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> InventoryTransferFactsReadFuture<'a, Option<InventoryTransferFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.remaining_transfer();
            let connection = &mut *self.c;
            port.read_inventory_transfer(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> ModuleScopedFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_module_scoped<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        company_id: &'a str,
    ) -> ModuleScopedFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.remaining_module_scoped();
            let connection = &mut *self.c;
            port.read_module_scoped(connection, target_type, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> CommerceOrderFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_purchase_order<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceOrderFactsReadFuture<'a, Option<PurchaseOrderFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.remaining_commerce();
            let connection = &mut *self.c;
            port.read_purchase_order(connection, target_id, company_id)
                .await
        })
    }
    fn read_signed_quote_order<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceOrderFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.remaining_commerce();
            let connection = &mut *self.c;
            port.read_signed_quote_order(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> SupplierBillMatchFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_supplier_bill_match<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> SupplierBillMatchFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.remaining_bill_match();
            let connection = &mut *self.c;
            port.read_supplier_bill_match(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> InventoryQualitySpecFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_inventory_quality_spec<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> InventoryQualitySpecFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.remaining_quality_spec();
            let connection = &mut *self.c;
            port.read_inventory_quality_spec(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> EcommerceListingFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_ecommerce_listing<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> EcommerceListingFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.remaining_ecommerce();
            let connection = &mut *self.c;
            port.read_ecommerce_listing(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> MarketingAssetFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_marketing_asset<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> MarketingAssetFactsReadFuture<'a, Option<MarketingAssetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.remaining_marketing();
            let connection = &mut *self.c;
            port.read_marketing_asset(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> ManufacturingSpecFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_manufacturing_spec<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> ManufacturingSpecFactsReadFuture<'a, Option<OperationalTargetFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.remaining_manufacturing();
            let connection = &mut *self.c;
            port.read_manufacturing_spec(connection, target_id, company_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> PeoplePayrollSensitiveFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_employee_person<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<EmployeePersonFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_people_payroll();
            let connection = &mut *self.c;
            port.read_employee_person(connection, query)
                .await
        })
    }
    fn read_lifecycle_case<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<LifecycleCaseFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_people_payroll();
            let connection = &mut *self.c;
            port.read_lifecycle_case(connection, query)
                .await
        })
    }
    fn read_clearance_task<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<ClearanceTaskFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_people_payroll();
            let connection = &mut *self.c;
            port.read_clearance_task(connection, query)
                .await
        })
    }
    fn read_payroll_run<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<PayrollRunFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_people_payroll();
            let connection = &mut *self.c;
            port.read_payroll_run(connection, query)
                .await
        })
    }
    fn read_payroll_advance<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<PayrollAdvanceFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_people_payroll();
            let connection = &mut *self.c;
            port.read_payroll_advance(connection, query)
                .await
        })
    }
    fn read_final_pay<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<ClearanceTaskFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_people_payroll();
            let connection = &mut *self.c;
            port.read_final_pay(connection, query)
                .await
        })
    }
    fn read_benefit_plan<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<BenefitPlanFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_people_payroll();
            let connection = &mut *self.c;
            port.read_benefit_plan(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> TalentSensitiveFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_talent_candidate<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> TalentSensitiveFactsReadFuture<'a, Option<TalentCandidateFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_talent();
            let connection = &mut *self.c;
            port.read_talent_candidate(connection, query)
                .await
        })
    }
    fn read_talent_offer<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> TalentSensitiveFactsReadFuture<'a, Option<TalentOfferFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_talent();
            let connection = &mut *self.c;
            port.read_talent_offer(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> LearningSensitiveFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_learning_course<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> LearningSensitiveFactsReadFuture<'a, Option<LearningCourseFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_learning();
            let connection = &mut *self.c;
            port.read_learning_course(connection, query)
                .await
        })
    }
    fn read_learning_assignment<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> LearningSensitiveFactsReadFuture<'a, Option<LearningAssignmentFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_learning();
            let connection = &mut *self.c;
            port.read_learning_assignment(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> BenefitsSensitiveFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_benefit_dependent<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> BenefitsSensitiveFactsReadFuture<'a, Option<BenefitDependentFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_benefits();
            let connection = &mut *self.c;
            port.read_benefit_dependent(connection, query)
                .await
        })
    }
    fn read_benefit_election<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> BenefitsSensitiveFactsReadFuture<'a, Option<BenefitElectionFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_benefits();
            let connection = &mut *self.c;
            port.read_benefit_election(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> EvaluationSensitiveFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn evaluation_authority<'a>(
        &'a mut self,
        actor: &'a SensitiveActor,
        permission: &'a str,
    ) -> EvaluationSensitiveFactsReadFuture<'a, SensitiveActor, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_evaluation();
            let connection = &mut *self.c;
            port.evaluation_authority(connection, actor, permission)
                .await
        })
    }
    fn evaluation_assessment<'a>(
        &'a mut self,
        actor: &'a SensitiveActor,
        target_id: &'a str,
    ) -> EvaluationSensitiveFactsReadFuture<'a, EvaluationAssessmentFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_evaluation();
            let connection = &mut *self.c;
            port.evaluation_assessment(connection, actor, target_id)
                .await
        })
    }
    fn evaluation_definition<'a>(
        &'a mut self,
        actor: &'a SensitiveActor,
        definition_id: &'a str,
        kind: &'a str,
    ) -> EvaluationSensitiveFactsReadFuture<'a, EvaluationDefinitionFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.sensitive_evaluation();
            let connection = &mut *self.c;
            port.evaluation_definition(connection, actor, definition_id, kind)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> SocialDraftFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_social_upload_owner<'a>(
        &'a mut self,
        query: &'a SocialDraftQuery,
    ) -> SocialDraftFactsReadFuture<'a, SocialDraftFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.social();
            let connection = &mut *self.c;
            port.read_social_upload_owner(connection, query)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> StaffTaskOwnerReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn staff_task_owner<'a>(
        &'a mut self,
        actor: &'a StaffTaskActor,
        target_id: &'a str,
    ) -> StaffTaskOwnerReadFuture<'a, StaffTaskOwnerFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.staff_task();
            let connection = &mut *self.c;
            port.staff_task_owner(connection, actor, target_id)
                .await
        })
    }
}

impl<P: AttachmentDispatcherPorts> SupportTicketFactsReadPort<PgTransactionError<BusinessError>> for PgDispatchContext<'_, P> {
    fn read_ticket<'a>(
        &'a mut self,
        actor: &'a SupportTicketActor,
        target_id: &'a str,
    ) -> SupportTicketFactsReadFuture<'a, Option<SupportTicketFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.support();
            let connection = &mut *self.c;
            port.read_ticket(connection, actor, target_id)
                .await
        })
    }
    fn evidence_eligible<'a>(
        &'a mut self,
        target_id: &'a str,
        user_id: &'a str,
    ) -> SupportTicketFactsReadFuture<'a, bool, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.support();
            let connection = &mut *self.c;
            port.evidence_eligible(connection, target_id, user_id)
                .await
        })
    }
    fn evidence_guard<'a>(
        &'a mut self,
        actor: &'a SupportTicketActor,
        target_id: &'a str,
        expected_version: i64,
        key: &'a str,
        manager: bool,
    ) -> SupportTicketFactsReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let ports = self.ports;
            let port = ports.support();
            let connection = &mut *self.c;
            port.evidence_guard(connection, actor, target_id, expected_version, key, manager)
                .await
        })
    }
}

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
    let mut ctx = PgDispatchContext::new(ports, c);
    crate::application::attachment_dispatcher::authorize_attachment_target(
        &mut ctx, actor, target_type, purpose_key, target_id, operation, now, catalogue,
        role_modules,
    )
    .await
}
