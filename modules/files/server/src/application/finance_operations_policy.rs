//! Composition ports for finance-operations attachment authorization.
//!
//! Rust port of the TypeScript `FinanceAttachmentUnit` seam in
//! `application/attachments/finance-operations-policy.ts` (fact reads
//! only: `readOwner1`..`readOwner12` and `overtime`). Files owns the
//! permission/operation/purpose/status/scope decisions in
//! `crate::domain::finance_operations_policy`; the owning modules own the
//! fact reads. Every port is called on the caller's already-open
//! connection inside its transaction — no port opens a pool, commits, or
//! returns SQL. Composition (platform/composition) supplies the
//! implementations; this module never depends on composition types.
//!
//! The TypeScript unit also carries `versionGuard` / `versionStep`
//! effects, but the TypeScript service does not expose them and the
//! Finance adapter binds Finance targets through the single whole-command
//! route, so no version port is ported here.
use crate::domain::finance_operations_policy::{
    FinanceOperationsActor, FinanceOperationsOwnerFacts, FinanceOperationsScope,
    FinanceOperationsTargetKind, Operation, OvertimeFacts, company_provisioning_precheck,
    company_provisioning_scope, company_release_precheck, company_release_scope, finance_precheck,
    finance_scope, iam_evidence_precheck, iam_evidence_scope, organization_change_precheck,
    organization_change_scope, organization_node_precheck, organization_node_scope, overtime_scope,
    people_provision_precheck, people_provision_scope, pms_kind_precheck, pms_kind_scope,
    pms_property_precheck, pms_property_scope, pos_precheck, pos_scope, target_kind,
    time_entry_scope,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Fact-read identity handed to every owner port, mirroring the TypeScript
/// `{ companyId, targetId, targetType, purposeKey }` facts object. Owner
/// implementations bind `(target_id, company_id)` and dispatch on
/// `(target_type, purpose_key)`; an unregistered pair must fail closed
/// instead of widening the read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinanceOperationsOwnerQuery {
    pub company_id: String,
    pub target_id: String,
    pub target_type: String,
    pub purpose_key: String,
}

/// Build the owner query for one call. Pure: the company is always the
/// actor's current Company, exactly as in TypeScript.
pub fn finance_operations_owner_query(
    actor: &FinanceOperationsActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
) -> FinanceOperationsOwnerQuery {
    FinanceOperationsOwnerQuery {
        company_id: actor.company_id.clone(),
        target_id: target_id.to_owned(),
        target_type: target_type.to_owned(),
        purpose_key: purpose_key.to_owned(),
    }
}

/// Finance fact read (TypeScript `readOwner1`). Returns `None` when the
/// target is not found in the actor's Company; a returned row is data,
/// not a grant. The implementation must project `party_id` (SQL NULL as
/// `None`) and `status` for the tax-identity and lock rules.
pub type FinanceOwnerFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait FinanceOwnerFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_finance_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> FinanceOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, E>;
}

/// POS fact read (TypeScript `readOwner2`; `readOwner3` is the same read
/// and unused by the authorize branch). Returns `None` when not found in
/// the Company.
pub type PosOwnerFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PosOwnerFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_pos_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PosOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, E>;
}

/// Hospitality fact reads (TypeScript `readOwner4` kind families and
/// `readOwner5` property). Both return `None` when not found in the
/// Company; the kind check runs in the domain layer.
pub type PmsOwnerFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PmsOwnerFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_pms_kind_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PmsOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, E>;
    fn read_pms_property_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PmsOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, E>;
}

/// Overtime detail read (TypeScript `db.overtime(actor, targetId)`, the
/// people-payroll `getOvertime` read). The implementation owns the
/// visibility decision: it answers with the requester identity and
/// approval eligibility, or an error — never a fallback row — and that
/// error propagates unchanged.
pub type OvertimeFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait OvertimeFactsReadPort<E>: Send where E: From<BusinessError> {
    fn overtime<'a>(
        &'a mut self,
        actor: &'a FinanceOperationsActor,
        target_id: &'a str,
    ) -> OvertimeFactsReadFuture<'a, OvertimeFacts, E>;
}

/// Time-entry fact read (TypeScript `readOwner6`). Returns `None` when
/// not found in the Company.
pub type TimeEntryOwnerFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait TimeEntryOwnerFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_time_entry_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> TimeEntryOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, E>;
}

/// Organization fact reads (TypeScript `readOwner7` node and `readOwner8`
/// change). Both return `None` when not found in the Company.
pub type OrganizationOwnerFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait OrganizationOwnerFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_organization_node<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> OrganizationOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, E>;
    fn read_organization_change<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> OrganizationOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, E>;
}

/// IAM fact read (TypeScript `readOwner9`, `iam_review` and
/// `iam_migration` versions). Returns `None` when not found in the
/// Company.
pub type IamEvidenceOwnerFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait IamEvidenceOwnerFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_iam_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> IamEvidenceOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, E>;
}

/// Company-release fact read (TypeScript `readOwner10`). Returns `None`
/// when not found in the Company.
pub type CompanyReleaseOwnerFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait CompanyReleaseOwnerFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_company_release_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> CompanyReleaseOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, E>;
}

/// People-provisioning fact read (TypeScript `readOwner11`). Returns
/// `None` when not found in the Company.
pub type PeopleProvisionOwnerFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PeopleProvisionOwnerFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_people_provision_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PeopleProvisionOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, E>;
}

/// Company-provisioning fact read (TypeScript `readOwner12`). Returns
/// `None` when not found in the Company.
pub type CompanyProvisioningOwnerFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait CompanyProvisioningOwnerFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_company_provisioning_owner<'a>(
        &'a mut self,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> CompanyProvisioningOwnerFactsReadFuture<'a, Option<FinanceOperationsOwnerFacts>, E>;
}

/// Authorize one finance-operations attachment target, mirroring
/// `authorizeFinanceOperationsAttachmentTarget`. Returns `Ok(None)` for
/// any target type outside this policy's registry so the caller can fall
/// through to the next internal policy. Permission pre-checks run before
/// the owner read exactly where the TypeScript policy does (the overtime
/// and time-entry branches fetch first); owner read errors propagate
/// unchanged and domain denials keep their exact codes/messages. The
/// Finance purchase witness (`authorizeFinanceAttachmentPurchase` in the
/// TypeScript adapter) stays composition's responsibility.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_finance_operations_attachment_target<E, C>(
    ctx: &mut C,
    actor: &FinanceOperationsActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<FinanceOperationsScope>, E>
where
    E: From<BusinessError>,
    C: FinanceOwnerFactsReadPort<E> +
        PosOwnerFactsReadPort<E> +
        PmsOwnerFactsReadPort<E> +
        OvertimeFactsReadPort<E> +
        TimeEntryOwnerFactsReadPort<E> +
        OrganizationOwnerFactsReadPort<E> +
        IamEvidenceOwnerFactsReadPort<E> +
        CompanyReleaseOwnerFactsReadPort<E> +
        PeopleProvisionOwnerFactsReadPort<E> +
        CompanyProvisioningOwnerFactsReadPort<E>,

{
    let kind = match target_kind(target_type) {
        None => return Ok(None),
        Some(kind) => kind,
    };
    let query = finance_operations_owner_query(actor, target_type, purpose_key, target_id);
    match kind {
        FinanceOperationsTargetKind::Finance(record) => {
            finance_precheck(actor, record, purpose_key, operation)?;
            let row = ctx.read_finance_owner(&query).await?;
            Ok(Some(finance_scope(
                actor,
                record,
                purpose_key,
                operation,
                row.as_ref(),
            )?))
        }
        FinanceOperationsTargetKind::Pos(target) => {
            pos_precheck(actor, target, operation)?;
            let row = ctx.read_pos_owner(&query).await?;
            Ok(Some(pos_scope(actor, operation, row.as_ref())?))
        }
        FinanceOperationsTargetKind::PmsKind(target) => {
            pms_kind_precheck(actor, target, purpose_key, operation)?;
            let row = ctx.read_pms_kind_owner(&query).await?;
            Ok(Some(pms_kind_scope(
                actor,
                target,
                operation,
                row.as_ref(),
            )?))
        }
        FinanceOperationsTargetKind::PmsProperty => {
            pms_property_precheck(actor, purpose_key, operation)?;
            let row = ctx.read_pms_property_owner(&query).await?;
            Ok(Some(pms_property_scope(actor, operation, row.as_ref())?))
        }
        FinanceOperationsTargetKind::OvertimeRequest => {
            let detail = ctx.overtime(actor, target_id).await?;
            Ok(Some(overtime_scope(actor, operation, &detail)?))
        }
        FinanceOperationsTargetKind::TimeEntry => {
            let row = ctx.read_time_entry_owner(&query).await?;
            Ok(Some(time_entry_scope(actor, operation, row.as_ref())?))
        }
        FinanceOperationsTargetKind::OrganizationNode => {
            organization_node_precheck(actor, operation)?;
            let row = ctx.read_organization_node(&query).await?;
            Ok(Some(organization_node_scope(
                actor,
                purpose_key,
                operation,
                row.as_ref(),
            )?))
        }
        FinanceOperationsTargetKind::OrganizationChange => {
            organization_change_precheck(actor)?;
            let row = ctx.read_organization_change(&query).await?;
            Ok(Some(organization_change_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        FinanceOperationsTargetKind::IamEvidence(_target) => {
            iam_evidence_precheck(actor)?;
            let row = ctx.read_iam_owner(&query).await?;
            Ok(Some(iam_evidence_scope(actor, operation, row.as_ref())?))
        }
        FinanceOperationsTargetKind::CompanyReleaseAcceptance => {
            company_release_precheck(actor, operation)?;
            let row = ctx.read_company_release_owner(&query).await?;
            Ok(Some(company_release_scope(actor, operation, row.as_ref())?))
        }
        FinanceOperationsTargetKind::PeopleProvisionOperation => {
            people_provision_precheck(actor, operation)?;
            let row = ctx.read_people_provision_owner(&query).await?;
            Ok(Some(people_provision_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        FinanceOperationsTargetKind::CompanyProvisioning => {
            company_provisioning_precheck(actor)?;
            let row = ctx
                .read_company_provisioning_owner(&query)
                .await?;
            Ok(Some(company_provisioning_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> FinanceOperationsActor {
        FinanceOperationsActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            permissions: vec!["finance.read".into()],
            assignment_scope: "holding".into(),
            scope_kind: "holding".into(),
        }
    }

    #[test]
    fn owner_query_carries_actor_company_and_exact_target_facts() {
        let query = finance_operations_owner_query(
            &actor(),
            "finance_supplier_batch",
            "payment_batch_support",
            "batch-1",
        );
        assert_eq!(query.company_id, "company");
        assert_eq!(query.target_id, "batch-1");
        assert_eq!(query.target_type, "finance_supplier_batch");
        assert_eq!(query.purpose_key, "payment_batch_support");

        // The company always comes from the actor, never the target facts.
        let mut other = actor();
        other.company_id = "other-company".into();
        let query = finance_operations_owner_query(&other, "pos_sale", "void_evidence", "sale-1");
        assert_eq!(query.company_id, "other-company");
        assert_eq!(query.target_type, "pos_sale");
    }
}
