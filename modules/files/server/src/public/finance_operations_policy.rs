//! Files-owned finance-operations attachment policy and composition ports.
//!
//! Pure decisions live in `domain::finance_operations_policy`; owner fact
//! reads are the application ports below, supplied by composition on the
//! caller's connection. Nothing here grants authority by itself: each
//! port implementation must retain its owner's visibility witness and
//! bind `(target_id, company_id)`, and the caller must still validate
//! the registered Files policy entry. The Finance purchase witness
//! (`authorizeFinanceAttachmentPurchase` in TypeScript) remains
//! composition's responsibility.
//! `authorize_finance_operations_attachment_target` returns `Ok(None)`
//! outside this policy's registry so composition can fall through to the
//! next internal policy, exactly as in TypeScript.
use crate::application::finance_operations_policy::{FinanceOwnerFactsReadPort, FinanceOwnerFactsReadFuture, PosOwnerFactsReadPort, PosOwnerFactsReadFuture, PmsOwnerFactsReadPort, PmsOwnerFactsReadFuture, OvertimeFactsReadPort, OvertimeFactsReadFuture, TimeEntryOwnerFactsReadPort, TimeEntryOwnerFactsReadFuture, OrganizationOwnerFactsReadPort, OrganizationOwnerFactsReadFuture, IamEvidenceOwnerFactsReadPort, IamEvidenceOwnerFactsReadFuture, CompanyReleaseOwnerFactsReadPort, CompanyReleaseOwnerFactsReadFuture, PeopleProvisionOwnerFactsReadPort, PeopleProvisionOwnerFactsReadFuture, CompanyProvisioningOwnerFactsReadPort, CompanyProvisioningOwnerFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::finance_operations_policy::{
    FinanceOperationsOwnerQuery,
    authorize_finance_operations_attachment_target,
    finance_operations_owner_query,
};
pub use crate::domain::finance_operations_policy::Operation as FinanceOperationsOperation;
pub use crate::domain::finance_operations_policy::{
    FORBIDDEN_ATTACHMENT_PURPOSE_KEYS, FinanceOperationsActor, FinanceOperationsOwnerFacts,
    FinanceOperationsPolicy, FinanceOperationsScope, FinanceOperationsTargetKind, FinanceRecord,
    IamEvidenceTarget, OvertimeFacts, PmsKindTarget, PosTarget, SANITIZED_EVIDENCE_TARGETS,
    assert_sanitized_evidence_metadata, company_provisioning_precheck, company_provisioning_scope,
    company_release_precheck, company_release_scope, finance_operations_policies, finance_precheck,
    finance_record, finance_required_permission, finance_scope, iam_evidence_precheck,
    iam_evidence_scope, organization_change_precheck, organization_change_scope,
    organization_node_precheck, organization_node_scope, overtime_scope, people_provision_precheck,
    people_provision_scope, pms_kind_precheck, pms_kind_scope, pms_kind_target,
    pms_property_precheck, pms_property_scope, pms_write_permission, pos_precheck, pos_scope,
    pos_target, requires_sanitized_evidence_attestation, target_kind, time_entry_scope,
};

pub struct BoundFinanceOperations<'c, A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> {
    finance_owner_facts: &'c A,
    pos_owner_facts: &'c B,
    pms_owner_facts: &'c C,
    overtime_facts: &'c D,
    time_entry_owner_facts: &'c E,
    organization_owner_facts: &'c F,
    iam_evidence_owner_facts: &'c G,
    company_release_owner_facts: &'c H,
    people_provision_owner_facts: &'c I,
    company_provisioning_owner_facts: &'c J,
    c: &'c mut PgConnection,
}

impl<'c, A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> BoundFinanceOperations<'c, A, B, C, D, E, F, G, H, I, J> {
    pub fn new(finance_owner_facts: &'c A, pos_owner_facts: &'c B, pms_owner_facts: &'c C, overtime_facts: &'c D, time_entry_owner_facts: &'c E, organization_owner_facts: &'c F, iam_evidence_owner_facts: &'c G, company_release_owner_facts: &'c H, people_provision_owner_facts: &'c I, company_provisioning_owner_facts: &'c J, c: &'c mut PgConnection) -> Self {
        Self { finance_owner_facts, pos_owner_facts, pms_owner_facts, overtime_facts, time_entry_owner_facts, organization_owner_facts, iam_evidence_owner_facts, company_release_owner_facts, people_provision_owner_facts, company_provisioning_owner_facts, c }
    }
}

impl<A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> FinanceOwnerFactsReadPort<PgTransactionError<BusinessError>> for BoundFinanceOperations<'_, A, B, C, D, E, F, G, H, I, J> {
    fn read_finance_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> FinanceOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.finance_owner_facts;
            let connection = &mut *self.c;
            port.read_finance_owner(connection, query)
                .await
        })
    }
}

impl<A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> PosOwnerFactsReadPort<PgTransactionError<BusinessError>> for BoundFinanceOperations<'_, A, B, C, D, E, F, G, H, I, J> {
    fn read_pos_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PosOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.pos_owner_facts;
            let connection = &mut *self.c;
            port.read_pos_owner(connection, query)
                .await
        })
    }
}

impl<A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> PmsOwnerFactsReadPort<PgTransactionError<BusinessError>> for BoundFinanceOperations<'_, A, B, C, D, E, F, G, H, I, J> {
    fn read_pms_kind_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PmsOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.pms_owner_facts;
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
            let port = self.pms_owner_facts;
            let connection = &mut *self.c;
            port.read_pms_property_owner(connection, query)
                .await
        })
    }
}

impl<A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> OvertimeFactsReadPort<PgTransactionError<BusinessError>> for BoundFinanceOperations<'_, A, B, C, D, E, F, G, H, I, J> {
    fn overtime<'a>(
        &'a mut self,
        actor: &'a FinanceOperationsActor,
        target_id: &'a str,
    ) -> OvertimeFactsReadFuture<'a, OvertimeFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.overtime_facts;
            let connection = &mut *self.c;
            port.overtime(connection, actor, target_id)
                .await
        })
    }
}

impl<A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> TimeEntryOwnerFactsReadPort<PgTransactionError<BusinessError>> for BoundFinanceOperations<'_, A, B, C, D, E, F, G, H, I, J> {
    fn read_time_entry_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> TimeEntryOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.time_entry_owner_facts;
            let connection = &mut *self.c;
            port.read_time_entry_owner(connection, query)
                .await
        })
    }
}

impl<A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> OrganizationOwnerFactsReadPort<PgTransactionError<BusinessError>> for BoundFinanceOperations<'_, A, B, C, D, E, F, G, H, I, J> {
    fn read_organization_node<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> OrganizationOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.organization_owner_facts;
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
            let port = self.organization_owner_facts;
            let connection = &mut *self.c;
            port.read_organization_change(connection, query)
                .await
        })
    }
}

impl<A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> IamEvidenceOwnerFactsReadPort<PgTransactionError<BusinessError>> for BoundFinanceOperations<'_, A, B, C, D, E, F, G, H, I, J> {
    fn read_iam_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> IamEvidenceOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.iam_evidence_owner_facts;
            let connection = &mut *self.c;
            port.read_iam_owner(connection, query)
                .await
        })
    }
}

impl<A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> CompanyReleaseOwnerFactsReadPort<PgTransactionError<BusinessError>> for BoundFinanceOperations<'_, A, B, C, D, E, F, G, H, I, J> {
    fn read_company_release_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> CompanyReleaseOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.company_release_owner_facts;
            let connection = &mut *self.c;
            port.read_company_release_owner(connection, query)
                .await
        })
    }
}

impl<A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> PeopleProvisionOwnerFactsReadPort<PgTransactionError<BusinessError>> for BoundFinanceOperations<'_, A, B, C, D, E, F, G, H, I, J> {
    fn read_people_provision_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PeopleProvisionOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.people_provision_owner_facts;
            let connection = &mut *self.c;
            port.read_people_provision_owner(connection, query)
                .await
        })
    }
}

impl<A: FinanceOwnerFactsPort, B: PosOwnerFactsPort, C: PmsOwnerFactsPort, D: OvertimeFactsPort, E: TimeEntryOwnerFactsPort, F: OrganizationOwnerFactsPort, G: IamEvidenceOwnerFactsPort, H: CompanyReleaseOwnerFactsPort, I: PeopleProvisionOwnerFactsPort, J: CompanyProvisioningOwnerFactsPort> CompanyProvisioningOwnerFactsReadPort<PgTransactionError<BusinessError>> for BoundFinanceOperations<'_, A, B, C, D, E, F, G, H, I, J> {
    fn read_company_provisioning_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> CompanyProvisioningOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.company_provisioning_owner_facts;
            let connection = &mut *self.c;
            port.read_company_provisioning_owner(connection, query)
                .await
        })
    }
}

pub trait FinanceOwnerFactsPort: Sync {
    fn read_finance_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError>;
}

pub trait PosOwnerFactsPort: Sync {
    fn read_pos_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError>;
}

pub trait PmsOwnerFactsPort: Sync {
    fn read_pms_kind_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError>;

    fn read_pms_property_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError>;
}

pub trait OvertimeFactsPort: Sync {
    fn overtime<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a FinanceOperationsActor,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, OvertimeFacts, BusinessError>;
}

pub trait TimeEntryOwnerFactsPort: Sync {
    fn read_time_entry_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError>;
}

pub trait OrganizationOwnerFactsPort: Sync {
    fn read_organization_node<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError>;

    fn read_organization_change<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError>;
}

pub trait IamEvidenceOwnerFactsPort: Sync {
    fn read_iam_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError>;
}

pub trait CompanyReleaseOwnerFactsPort: Sync {
    fn read_company_release_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError>;
}

pub trait PeopleProvisionOwnerFactsPort: Sync {
    fn read_people_provision_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError>;
}

pub trait CompanyProvisioningOwnerFactsPort: Sync {
    fn read_company_provisioning_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError>;
}
