//! Composition binding for the Work Projection expense-creation probe.
//!
//! The probe reads the Commercial `people.expenses` purchased-access
//! observation on the caller's own Holding transaction. Work Projection
//! owns the mode parsing and gap semantics; this binding only supplies the
//! catalogue decision so composition keeps the cross-owner edge.
use std::sync::Arc;

use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{CommercialCatalogue, PackageEnforcementMode};
use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use erpx_work_projection_server::public::work_capability_probes::{
    EXPENSE_CREATION_CAPABILITY, ExpenseCreationProbe, PeopleEnforcementMode,
};
use sqlx::PgConnection;

pub(crate) struct CommercialExpenseProbe {
    catalogue: Arc<CommercialCatalogue>,
}

impl CommercialExpenseProbe {
    pub(crate) fn new(catalogue: Arc<CommercialCatalogue>) -> Self {
        Self { catalogue }
    }
}

impl ExpenseCreationProbe for CommercialExpenseProbe {
    fn expense_new_work_allowed<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        mode: PeopleEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let package_mode = match mode {
                PeopleEnforcementMode::Disabled => PackageEnforcementMode::Disabled,
                PeopleEnforcementMode::Shadow => PackageEnforcementMode::Shadow,
                PeopleEnforcementMode::Enforced => PackageEnforcementMode::Enforced,
            };
            let company = CompanyId::new(company_id.to_owned())?;
            PgCapabilityDecisionReader::new(company, connection, &self.catalogue)
                .access(EXPENSE_CREATION_CAPABILITY, package_mode, now)
                .await
                .map(|access| access.new_work)
        })
    }
}
