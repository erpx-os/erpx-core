//! PostgreSQL adapter for the Benefits election and dependent work reads.
//!
//! The workspace reader itself implements the work port: its
//! `work_elections` list read is the one shared Company-scoped elections
//! query (joined plan name, workspace order, per-election
//! `acknowledged_by`) on the caller's retained serializable Holding
//! transaction — the same statement the workspace list runs, with no SQL
//! duplicated here. This module only erases the transaction error into
//! the port's `BusinessError` contract: business refusals keep their
//! exact error, persistence failures arrive as the owner source-invalid
//! error so the Work Projection snapshot degrades by its own policy.
use crate::adapters::workspace::PgBenefitsWorkspaceRead;
use crate::application::benefit_work::{BenefitsDependentWorkRepository, BenefitsWorkRepository};
use crate::application::workspace::BenefitsFuture;
use crate::domain::benefit_work::{BenefitWorkDependentRow, BenefitWorkElectionRow};
use crate::domain::workspace::source_invalid;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId};

impl BenefitsWorkRepository for PgBenefitsWorkspaceRead<'_> {
    fn work_elections<'a>(
        &'a mut self,
        company: &'a CompanyId,
        person_id: Option<&'a str>,
        reviewer: bool,
        limit: usize,
    ) -> BenefitsFuture<'a, Vec<BenefitWorkElectionRow>, BusinessError> {
        Box::pin(async move {
            match PgBenefitsWorkspaceRead::work_elections(self, company, person_id, reviewer, limit)
                .await
            {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid()),
            }
        })
    }
}

impl BenefitsDependentWorkRepository for PgBenefitsWorkspaceRead<'_> {
    fn work_dependents<'a>(
        &'a mut self,
        company: &'a CompanyId,
        person_id: &'a str,
        limit: usize,
    ) -> BenefitsFuture<'a, Vec<BenefitWorkDependentRow>, BusinessError> {
        Box::pin(async move {
            match PgBenefitsWorkspaceRead::work_dependents(self, company, person_id, limit).await {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid()),
            }
        })
    }
}
