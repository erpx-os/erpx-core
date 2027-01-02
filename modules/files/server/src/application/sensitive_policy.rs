//! Composition ports for sensitive attachment authorization.
//!
//! Rust port of the TypeScript `SensitiveAttachmentUnit` seam in
//! `application/attachments/sensitive-policy.ts`. Files owns the
//! permission/operation/purpose/status/scope decisions in
//! `crate::domain::sensitive_policy`; the owning modules own the fact
//! reads and the version guard/step SQL. Every port is called on the
//! caller's already-open connection inside its transaction — no port
//! opens a pool, commits, or returns SQL. Composition
//! (platform/composition) supplies the implementations; this module
//! never depends on composition types.
use crate::domain::sensitive_policy::{
    BenefitDependentFacts, BenefitElectionFacts, BenefitPlanFacts, ClearanceTaskFacts,
    EmployeePersonFacts, EvaluationAssessmentFacts, EvaluationDefinitionFacts,
    LearningAssignmentFacts, LearningCourseFacts, LifecycleCaseFacts, Operation,
    PayrollAdvanceFacts, PayrollRunFacts, SensitiveActor, SensitiveAttachmentScope,
    SensitiveTargetKind, TalentCandidateFacts, TalentOfferFacts, benefit_dependent_scope,
    benefit_election_scope, benefit_plan_scope, clearance_task_scope, employee_person_scope,
    evaluation_assessment_scope, evaluation_precheck, final_pay_scope, learning_assignment_scope,
    learning_course_scope, lifecycle_case_scope, payroll_advance_scope, payroll_run_scope,
    talent_candidate_scope, talent_offer_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Fact-read identity handed to every owner port. Company and user are
/// always the actor's current ones, exactly as in TypeScript; owner
/// implementations bind `(target_id, company_id)` (and the user where
/// the TypeScript read takes it — the talent-application read binds
/// the same user id three times internally) and must return `None`
/// instead of widening the read when the target is not found there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SensitiveOwnerQuery {
    pub user_id: String,
    pub target_id: String,
    pub company_id: String,
}

/// Build the owner query for one call. Pure.
pub fn sensitive_owner_query(actor: &SensitiveActor, target_id: &str) -> SensitiveOwnerQuery {
    SensitiveOwnerQuery {
        user_id: actor.user_id.clone(),
        target_id: target_id.to_owned(),
        company_id: actor.company_id.clone(),
    }
}

/// People-payroll fact reads (TypeScript `readHrPeople1`,
/// `readPeopleLifecycleCases1`, `readPeoplePreparationTasks1`,
/// `readHrPayrollRuns1`, `readHrPayrollAdvances1`,
/// `readHrPayrollFinalPayPreparations1` and `readHrPeople2`). Each
/// returns `None` when the target is not found in the actor's Company;
/// a returned row is data, not a grant. The implementations must
/// project the `is_self` counters exactly as the TypeScript owner SQL
/// computes them.
pub type PeoplePayrollSensitiveFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PeoplePayrollSensitiveFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_employee_person<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<EmployeePersonFacts>, E>;
    fn read_lifecycle_case<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<LifecycleCaseFacts>, E>;
    fn read_clearance_task<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<ClearanceTaskFacts>, E>;
    fn read_payroll_run<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<PayrollRunFacts>, E>;
    fn read_payroll_advance<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<PayrollAdvanceFacts>, E>;
    fn read_final_pay<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<ClearanceTaskFacts>, E>;
    fn read_benefit_plan<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<BenefitPlanFacts>, E>;
}

/// Talent fact reads (TypeScript `readTalentApplications1` and
/// `readTalentOffers1`). Both return `None` when not found in the
/// Company.
pub type TalentSensitiveFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait TalentSensitiveFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_talent_candidate<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> TalentSensitiveFactsReadFuture<'a, Option<TalentCandidateFacts>, E>;
    fn read_talent_offer<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> TalentSensitiveFactsReadFuture<'a, Option<TalentOfferFacts>, E>;
}

/// Learning fact reads (TypeScript `readLearningAssignments1` course
/// read and `readLearningAssignments2` assignment read). Both return
/// `None` when not found in the Company.
pub type LearningSensitiveFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait LearningSensitiveFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_learning_course<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> LearningSensitiveFactsReadFuture<'a, Option<LearningCourseFacts>, E>;
    fn read_learning_assignment<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> LearningSensitiveFactsReadFuture<'a, Option<LearningAssignmentFacts>, E>;
}

/// Benefits fact reads (TypeScript `readBenefitDependents1` and
/// `readBenefitElections1`). Both return `None` when not found in the
/// Company.
pub type BenefitsSensitiveFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait BenefitsSensitiveFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_benefit_dependent<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> BenefitsSensitiveFactsReadFuture<'a, Option<BenefitDependentFacts>, E>;
    fn read_benefit_election<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> BenefitsSensitiveFactsReadFuture<'a, Option<BenefitElectionFacts>, E>;
}

/// People-evaluation reads (TypeScript `evaluationAuthority`,
/// `evaluationAssessment` and `evaluationDefinition`). The authority
/// port must retain the TypeScript behaviour: the purchase/history
/// witness, authority capture when the actor carries no queued
/// assignment version, authorization of the named permission, and the
/// staged authority guards; it returns the refreshed actor the policy
/// then checks. Assessment and definition errors (for example
/// `ASSESSMENT_NOT_FOUND` / `EVALUATION_DEFINITION_NOT_FOUND`)
/// propagate unchanged — never a fallback row. This policy calls the
/// definition port with kind `"cycle"` only.
pub type EvaluationSensitiveFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait EvaluationSensitiveFactsReadPort<E>: Send where E: From<BusinessError> {
    fn evaluation_authority<'a>(
        &'a mut self,
        actor: &'a SensitiveActor,
        permission: &'a str,
    ) -> EvaluationSensitiveFactsReadFuture<'a, SensitiveActor, E>;
    fn evaluation_assessment<'a>(
        &'a mut self,
        actor: &'a SensitiveActor,
        target_id: &'a str,
    ) -> EvaluationSensitiveFactsReadFuture<'a, EvaluationAssessmentFacts, E>;
    fn evaluation_definition<'a>(
        &'a mut self,
        actor: &'a SensitiveActor,
        definition_id: &'a str,
        kind: &'a str,
    ) -> EvaluationSensitiveFactsReadFuture<'a, EvaluationDefinitionFacts, E>;
}

pub struct VersionGuard<'a> {
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub company_id: &'a str,
    pub version: i64,
    pub index: usize,
}

/// Owner version guard/step executed on the caller's connection,
/// mirroring the TypeScript `versionGuard` / `versionStep` effects.
/// The TypeScript adapter chains the people-payroll, talent, learning
/// and benefits owners and takes the first non-null statement;
/// composition performs that owner selection and must fail closed on a
/// target type the selected owner does not own instead of no-oping.
pub type SensitiveVersionReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait SensitiveVersionReadPort<E>: Send where E: From<BusinessError> {
    fn version_guard<'a>(
        &'a mut self,
        command_id: &'a str,
        call: VersionGuard<'a>,
    ) -> SensitiveVersionReadFuture<'a, (), E>;
    fn version_step<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> SensitiveVersionReadFuture<'a, (), E>;
}

/// The permission the evaluation-authority port must authorize
/// (TypeScript: `people.read` to read, `people.manage` otherwise).
fn evaluation_authority_permission(operation: Operation) -> &'static str {
    if operation.is_read() {
        "people.read"
    } else {
        "people.manage"
    }
}

/// Authorize one sensitive attachment target, mirroring
/// `authorizeSensitiveAttachmentTarget`. Returns `Ok(None)` for any
/// target type outside this policy's registry so the caller can fall
/// through to the next internal policy. Owner reads run first exactly
/// where the TypeScript policy reads them (the evaluation branch
/// refreshes authority and checks permissions before its reads);
/// owner read errors propagate unchanged and domain denials keep their
/// exact codes/messages. The people-payroll, talent, learning and
/// benefits purchase witnesses (`authorizePeopleAttachmentPurchase`,
/// `authorizePayrollAttachmentPurchase`,
/// `authorizeTalentAttachmentPurchase`,
/// `authorizeLearningAttachmentPurchase`,
/// `authorizeBenefitAttachmentPurchase` and
/// `authorizeWorkforceAttachmentPurchase` in the TypeScript adapter)
/// stay composition's responsibility.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_sensitive_attachment_target<E, C>(
    ctx: &mut C,
    actor: &SensitiveActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<SensitiveAttachmentScope>, E>
where
    E: From<BusinessError>,
    C: PeoplePayrollSensitiveFactsReadPort<E> +
        TalentSensitiveFactsReadPort<E> +
        LearningSensitiveFactsReadPort<E> +
        BenefitsSensitiveFactsReadPort<E> +
        EvaluationSensitiveFactsReadPort<E>,

{
    let kind = match target_kind(target_type) {
        None => return Ok(None),
        Some(kind) => kind,
    };
    let query = sensitive_owner_query(actor, target_id);
    match kind {
        SensitiveTargetKind::HrPerson => {
            let row = ctx.read_employee_person(&query).await?;
            Ok(Some(employee_person_scope(
                actor,
                purpose_key,
                operation,
                row.as_ref(),
            )?))
        }
        SensitiveTargetKind::HrEvaluationAssessment => {
            let refreshed = ctx
                .evaluation_authority(actor, evaluation_authority_permission(operation))
                .await?;
            evaluation_precheck(&refreshed, operation)?;
            let assessment = ctx
                .evaluation_assessment(&refreshed, target_id)
                .await?;
            let cycle = ctx
                .evaluation_definition(&refreshed, &assessment.row.cycle_id, "cycle")
                .await?;
            Ok(Some(evaluation_assessment_scope(
                &refreshed,
                operation,
                &assessment,
                cycle.status.as_deref(),
            )?))
        }
        SensitiveTargetKind::PeopleLifecycleCase => {
            let row = ctx.read_lifecycle_case(&query).await?;
            Ok(Some(lifecycle_case_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::PeopleClearanceTask => {
            let row = ctx.read_clearance_task(&query).await?;
            Ok(Some(clearance_task_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::PayrollRun => {
            let row = ctx.read_payroll_run(&query).await?;
            Ok(Some(payroll_run_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::PayrollAdvance => {
            let row = ctx.read_payroll_advance(&query).await?;
            Ok(Some(payroll_advance_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::PayrollFinalPay => {
            let row = ctx.read_final_pay(&query).await?;
            Ok(Some(final_pay_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::TalentCandidate => {
            let row = ctx.read_talent_candidate(&query).await?;
            Ok(Some(talent_candidate_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        SensitiveTargetKind::TalentOffer => {
            let row = ctx.read_talent_offer(&query).await?;
            Ok(Some(talent_offer_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::LearningCourse => {
            let row = ctx.read_learning_course(&query).await?;
            Ok(Some(learning_course_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::LearningAssignment => {
            let row = ctx.read_learning_assignment(&query).await?;
            Ok(Some(learning_assignment_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        SensitiveTargetKind::BenefitPlan => {
            let row = ctx.read_benefit_plan(&query).await?;
            Ok(Some(benefit_plan_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::BenefitDependent => {
            let row = ctx.read_benefit_dependent(&query).await?;
            Ok(Some(benefit_dependent_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        SensitiveTargetKind::BenefitElection => {
            let row = ctx.read_benefit_election(&query).await?;
            Ok(Some(benefit_election_scope(
                actor,
                purpose_key,
                operation,
                row.as_ref(),
            )?))
        }
    }
}

/// Passthrough mirroring `sensitiveAttachmentTargetVersionGuard`: the
/// caller routes to the owning port and this helper only forwards the
/// exact command identity and index.
#[allow(clippy::too_many_arguments)]
pub async fn sensitive_attachment_target_version_guard<E, V>(
    port: &mut V,
    command_id: &str,
    target_type: &str,
    target_id: &str,
    company_id: &str,
    version: i64,
    index: usize,
) -> Result<(), E>
where
    E: From<BusinessError>,
    V: SensitiveVersionReadPort<E>,

{
    port.version_guard(
        command_id,
        VersionGuard {
            target_type,
            target_id,
            company_id,
            version,
            index,
        },
    )
    .await
}

/// Passthrough mirroring `sensitiveAttachmentRecordVersionStep`.
pub async fn sensitive_attachment_record_version_step<E, V>(
    port: &mut V,
    target_type: &str,
    target_id: &str,
    expected_version: i64,
    now: i64,
) -> Result<(), E>
where
    E: From<BusinessError>,
    V: SensitiveVersionReadPort<E>,

{
    port.version_step(target_type, target_id, expected_version, now)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> SensitiveActor {
        SensitiveActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            permissions: vec![],
        }
    }

    #[test]
    fn owner_query_carries_actor_identity_and_exact_target() {
        let query = sensitive_owner_query(&actor(), "person-1");
        assert_eq!(query.user_id, "user-1");
        assert_eq!(query.target_id, "person-1");
        assert_eq!(query.company_id, "company");

        // The company/user always come from the actor, never the target.
        let mut other = actor();
        other.company_id = "other-company".into();
        other.user_id = "user-2".into();
        let query = sensitive_owner_query(&other, "offer-1");
        assert_eq!(query.company_id, "other-company");
        assert_eq!(query.user_id, "user-2");
        assert_eq!(query.target_id, "offer-1");
    }

    #[test]
    fn evaluation_authority_permission_matches_operation() {
        assert_eq!(
            evaluation_authority_permission(Operation::Read),
            "people.read"
        );
        assert_eq!(
            evaluation_authority_permission(Operation::Write),
            "people.manage"
        );
        assert_eq!(
            evaluation_authority_permission(Operation::Bind),
            "people.manage"
        );
    }

    #[test]
    fn unrouted_target_types_are_not_sensitive() {
        // The routing the dispatcher falls through on (TypeScript null).
        assert_eq!(target_kind("finance_journal"), None);
        assert_eq!(target_kind("support_ticket"), None);
    }
}
