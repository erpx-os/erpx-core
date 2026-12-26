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
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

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
pub trait PeoplePayrollSensitiveFactsPort: Sync {
    fn read_employee_person<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<EmployeePersonFacts>, BusinessError>;

    fn read_lifecycle_case<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<LifecycleCaseFacts>, BusinessError>;

    fn read_clearance_task<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<ClearanceTaskFacts>, BusinessError>;

    fn read_payroll_run<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<PayrollRunFacts>, BusinessError>;

    fn read_payroll_advance<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<PayrollAdvanceFacts>, BusinessError>;

    fn read_final_pay<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<ClearanceTaskFacts>, BusinessError>;

    /// Benefit-plan person read (TypeScript `readHrPeople2` on the
    /// people-payroll owner): the employee/status facts behind the
    /// `benefit_plan` family.
    fn read_benefit_plan<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<BenefitPlanFacts>, BusinessError>;
}

/// Talent fact reads (TypeScript `readTalentApplications1` and
/// `readTalentOffers1`). Both return `None` when not found in the
/// Company.
pub trait TalentSensitiveFactsPort: Sync {
    fn read_talent_candidate<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<TalentCandidateFacts>, BusinessError>;

    fn read_talent_offer<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<TalentOfferFacts>, BusinessError>;
}

/// Learning fact reads (TypeScript `readLearningAssignments1` course
/// read and `readLearningAssignments2` assignment read). Both return
/// `None` when not found in the Company.
pub trait LearningSensitiveFactsPort: Sync {
    fn read_learning_course<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<LearningCourseFacts>, BusinessError>;

    fn read_learning_assignment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<LearningAssignmentFacts>, BusinessError>;
}

/// Benefits fact reads (TypeScript `readBenefitDependents1` and
/// `readBenefitElections1`). Both return `None` when not found in the
/// Company.
pub trait BenefitsSensitiveFactsPort: Sync {
    fn read_benefit_dependent<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<BenefitDependentFacts>, BusinessError>;

    fn read_benefit_election<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a SensitiveOwnerQuery,
    ) -> PgWorkFuture<'a, Option<BenefitElectionFacts>, BusinessError>;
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
pub trait EvaluationSensitiveFactsPort: Sync {
    fn evaluation_authority<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a SensitiveActor,
        permission: &'a str,
    ) -> PgWorkFuture<'a, SensitiveActor, BusinessError>;

    fn evaluation_assessment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a SensitiveActor,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, EvaluationAssessmentFacts, BusinessError>;

    fn evaluation_definition<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a SensitiveActor,
        definition_id: &'a str,
        kind: &'a str,
    ) -> PgWorkFuture<'a, EvaluationDefinitionFacts, BusinessError>;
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
pub trait SensitiveVersionPort: Sync {
    fn version_guard<'a>(
        &'a self,
        c: &'a mut PgConnection,
        command_id: &'a str,
        call: VersionGuard<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn version_step<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError>;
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
pub async fn authorize_sensitive_attachment_target<P, T, L, B, E>(
    c: &mut PgConnection,
    people_payroll: &P,
    talent: &T,
    learning: &L,
    benefits: &B,
    evaluation: &E,
    actor: &SensitiveActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<SensitiveAttachmentScope>, PgTransactionError<BusinessError>>
where
    P: PeoplePayrollSensitiveFactsPort,
    T: TalentSensitiveFactsPort,
    L: LearningSensitiveFactsPort,
    B: BenefitsSensitiveFactsPort,
    E: EvaluationSensitiveFactsPort,
{
    let kind = match target_kind(target_type) {
        None => return Ok(None),
        Some(kind) => kind,
    };
    let query = sensitive_owner_query(actor, target_id);
    match kind {
        SensitiveTargetKind::HrPerson => {
            let row = people_payroll.read_employee_person(c, &query).await?;
            Ok(Some(employee_person_scope(
                actor,
                purpose_key,
                operation,
                row.as_ref(),
            )?))
        }
        SensitiveTargetKind::HrEvaluationAssessment => {
            let refreshed = evaluation
                .evaluation_authority(c, actor, evaluation_authority_permission(operation))
                .await?;
            evaluation_precheck(&refreshed, operation)?;
            let assessment = evaluation
                .evaluation_assessment(c, &refreshed, target_id)
                .await?;
            let cycle = evaluation
                .evaluation_definition(c, &refreshed, &assessment.row.cycle_id, "cycle")
                .await?;
            Ok(Some(evaluation_assessment_scope(
                &refreshed,
                operation,
                &assessment,
                cycle.status.as_deref(),
            )?))
        }
        SensitiveTargetKind::PeopleLifecycleCase => {
            let row = people_payroll.read_lifecycle_case(c, &query).await?;
            Ok(Some(lifecycle_case_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::PeopleClearanceTask => {
            let row = people_payroll.read_clearance_task(c, &query).await?;
            Ok(Some(clearance_task_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::PayrollRun => {
            let row = people_payroll.read_payroll_run(c, &query).await?;
            Ok(Some(payroll_run_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::PayrollAdvance => {
            let row = people_payroll.read_payroll_advance(c, &query).await?;
            Ok(Some(payroll_advance_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::PayrollFinalPay => {
            let row = people_payroll.read_final_pay(c, &query).await?;
            Ok(Some(final_pay_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::TalentCandidate => {
            let row = talent.read_talent_candidate(c, &query).await?;
            Ok(Some(talent_candidate_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        SensitiveTargetKind::TalentOffer => {
            let row = talent.read_talent_offer(c, &query).await?;
            Ok(Some(talent_offer_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::LearningCourse => {
            let row = learning.read_learning_course(c, &query).await?;
            Ok(Some(learning_course_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::LearningAssignment => {
            let row = learning.read_learning_assignment(c, &query).await?;
            Ok(Some(learning_assignment_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        SensitiveTargetKind::BenefitPlan => {
            let row = people_payroll.read_benefit_plan(c, &query).await?;
            Ok(Some(benefit_plan_scope(actor, operation, row.as_ref())?))
        }
        SensitiveTargetKind::BenefitDependent => {
            let row = benefits.read_benefit_dependent(c, &query).await?;
            Ok(Some(benefit_dependent_scope(
                actor,
                operation,
                row.as_ref(),
            )?))
        }
        SensitiveTargetKind::BenefitElection => {
            let row = benefits.read_benefit_election(c, &query).await?;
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
pub async fn sensitive_attachment_target_version_guard<V>(
    c: &mut PgConnection,
    port: &V,
    command_id: &str,
    target_type: &str,
    target_id: &str,
    company_id: &str,
    version: i64,
    index: usize,
) -> Result<(), PgTransactionError<BusinessError>>
where
    V: SensitiveVersionPort,
{
    port.version_guard(
        c,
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
pub async fn sensitive_attachment_record_version_step<V>(
    c: &mut PgConnection,
    port: &V,
    target_type: &str,
    target_id: &str,
    expected_version: i64,
    now: i64,
) -> Result<(), PgTransactionError<BusinessError>>
where
    V: SensitiveVersionPort,
{
    port.version_step(c, target_type, target_id, expected_version, now)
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
