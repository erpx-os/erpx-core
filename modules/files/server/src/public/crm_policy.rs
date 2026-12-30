//! Files-owned CRM attachment policy and composition ports.
//!
//! Pure decisions live in `domain::crm_policy`; the owner fact reads
//! are the application ports below, supplied by composition on the
//! caller's connection. Nothing here grants authority by itself: each
//! port implementation must execute the registered CRM workspace read
//! (`CRM_RD_ATTACHMENT_ACCOUNT_POLICY` /
//! `CRM_RD_ATTACHMENT_OPPORTUNITY_POLICY`) with its exact binds and
//! retain the Sales-scope visibility predicate, and the caller must
//! still validate the registered Files policy entry.
//! `authorize_crm_attachment_target` returns `Ok(None)` outside
//! `crm_account` / `crm_opportunity` so composition can fall through
//! to the next branch, exactly as in TypeScript.
use crate::application::crm_policy::{CrmAccountFactsReadPort, CrmAccountFactsReadFuture, CrmOpportunityFactsReadPort, CrmOpportunityFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::crm_policy::{
    authorize_crm_attachment_target,
};
pub use crate::domain::crm_policy::Operation as CrmOperation;
pub use crate::domain::crm_policy::{
    CrmAccountFacts, CrmActor, CrmOpportunityFacts, CrmScope, CrmTargetKind,
    crm_account_scope, crm_opportunity_scope, crm_permission_precheck, crm_required_permission,
    target_kind,
};

pub struct BoundCrm<'c, A: CrmAccountFactsPort, B: CrmOpportunityFactsPort> {
    crm_account_facts: &'c A,
    crm_opportunity_facts: &'c B,
    c: &'c mut PgConnection,
}

impl<'c, A: CrmAccountFactsPort, B: CrmOpportunityFactsPort> BoundCrm<'c, A, B> {
    pub fn new(crm_account_facts: &'c A, crm_opportunity_facts: &'c B, c: &'c mut PgConnection) -> Self {
        Self { crm_account_facts, crm_opportunity_facts, c }
    }
}

impl<A: CrmAccountFactsPort, B: CrmOpportunityFactsPort> CrmAccountFactsReadPort<PgTransactionError<BusinessError>> for BoundCrm<'_, A, B> {
    fn read_crm_account<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        user_id: &'a str,
        department_id: Option<&'a str>,
    ) -> CrmAccountFactsReadFuture<'a, Option<CrmAccountFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.crm_account_facts;
            let connection = &mut *self.c;
            port.read_crm_account(connection, target_id, company_id, branch_id, user_id, department_id)
                .await
        })
    }
}

impl<A: CrmAccountFactsPort, B: CrmOpportunityFactsPort> CrmOpportunityFactsReadPort<PgTransactionError<BusinessError>> for BoundCrm<'_, A, B> {
    fn read_crm_opportunity<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmOpportunityFactsReadFuture<'a, Option<CrmOpportunityFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.crm_opportunity_facts;
            let connection = &mut *self.c;
            port.read_crm_opportunity(connection, target_id, company_id, branch_id, department_id)
                .await
        })
    }
}

pub trait CrmAccountFactsPort: Sync {
    fn read_crm_account<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        user_id: &'a str,
        department_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, Option<CrmAccountFacts>, BusinessError>;
}

pub trait CrmOpportunityFactsPort: Sync {
    fn read_crm_opportunity<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, Option<CrmOpportunityFacts>, BusinessError>;
}
