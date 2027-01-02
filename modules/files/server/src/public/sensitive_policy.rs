//! Files-owned sensitive attachment policy and composition ports.
//!
//! Pure decisions live in `domain::sensitive_policy`; owner fact reads
//! and version guard/step execution are the application ports below,
//! supplied by composition on the caller's connection. Nothing here
//! grants authority by itself: each port implementation must retain
//! its owner's visibility witness and bind `(target_id, company_id)`,
//! and the caller must still validate the registered Files policy
//! entry. The people-payroll/talent/learning/benefits purchase
//! witnesses remain composition's responsibility.
//! `authorize_sensitive_attachment_target` returns `Ok(None)` outside
//! this policy's registry so composition can fall through to the next
//! internal policy, exactly as in TypeScript.
use crate::application::sensitive_policy::{PeoplePayrollSensitiveFactsReadPort, PeoplePayrollSensitiveFactsReadFuture, TalentSensitiveFactsReadPort, TalentSensitiveFactsReadFuture, LearningSensitiveFactsReadPort, LearningSensitiveFactsReadFuture, BenefitsSensitiveFactsReadPort, BenefitsSensitiveFactsReadFuture, EvaluationSensitiveFactsReadPort, EvaluationSensitiveFactsReadFuture, SensitiveVersionReadPort, SensitiveVersionReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::sensitive_policy::{
    SensitiveOwnerQuery, VersionGuard,
    authorize_sensitive_attachment_target,
    sensitive_attachment_record_version_step, sensitive_attachment_target_version_guard,
    sensitive_owner_query,
};
pub use crate::domain::sensitive_policy::Operation as SensitiveOperation;
pub use crate::domain::sensitive_policy::{
    BenefitDependentFacts, BenefitElectionFacts, BenefitPlanFacts, ClearanceTaskFacts,
    EmployeePersonFacts, EvaluationAssessmentFacts, EvaluationAssessmentRowFacts,
    EvaluationDefinitionFacts, EvaluationEmployeeFacts, LearningAssignmentFacts,
    LearningCourseFacts, LifecycleCaseFacts, PayrollAdvanceFacts, PayrollRunFacts, SensitiveActor,
    SensitiveAttachmentPolicy, SensitiveAttachmentScope, SensitiveTargetKind, TalentCandidateFacts,
    TalentOfferFacts, benefit_dependent_scope, benefit_election_scope, benefit_plan_scope,
    can_complete_clearance, can_read_clearance_evidence, clearance_permission, clearance_task_scope,
    employee_person_scope, evaluation_assessment_scope, evaluation_precheck, final_pay_scope,
    is_sensitive_attachment_target, learning_assignment_scope, learning_course_scope,
    lifecycle_case_scope, payroll_advance_scope, payroll_run_scope, sensitive_attachment_policies,
    talent_candidate_scope, talent_offer_scope, target_kind,
};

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
    fn bind_sensitive_version<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundSensitiveVersion<'c, Self>
    where
        Self: Sized,
    {
        BoundSensitiveVersion { port: self, c }
    }

}

pub struct BoundSensitiveVersion<'c, T: SensitiveVersionPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: SensitiveVersionPort> SensitiveVersionReadPort<PgTransactionError<BusinessError>> for BoundSensitiveVersion<'_, T> {
    fn version_guard<'a>(
        &'a mut self,
        command_id: &'a str,
        call: VersionGuard<'a>,
    ) -> SensitiveVersionReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.version_guard(connection, command_id, call)
                .await
        })
    }
    fn version_step<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> SensitiveVersionReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.version_step(connection, target_type, target_id, expected_version, now)
                .await
        })
    }
}

pub struct BoundSensitive<'c, A: PeoplePayrollSensitiveFactsPort, B: TalentSensitiveFactsPort, C: LearningSensitiveFactsPort, D: BenefitsSensitiveFactsPort, E: EvaluationSensitiveFactsPort> {
    people_payroll_sensitive_facts: &'c A,
    talent_sensitive_facts: &'c B,
    learning_sensitive_facts: &'c C,
    benefits_sensitive_facts: &'c D,
    evaluation_sensitive_facts: &'c E,
    c: &'c mut PgConnection,
}

impl<'c, A: PeoplePayrollSensitiveFactsPort, B: TalentSensitiveFactsPort, C: LearningSensitiveFactsPort, D: BenefitsSensitiveFactsPort, E: EvaluationSensitiveFactsPort> BoundSensitive<'c, A, B, C, D, E> {
    pub fn new(people_payroll_sensitive_facts: &'c A, talent_sensitive_facts: &'c B, learning_sensitive_facts: &'c C, benefits_sensitive_facts: &'c D, evaluation_sensitive_facts: &'c E, c: &'c mut PgConnection) -> Self {
        Self { people_payroll_sensitive_facts, talent_sensitive_facts, learning_sensitive_facts, benefits_sensitive_facts, evaluation_sensitive_facts, c }
    }
}

impl<A: PeoplePayrollSensitiveFactsPort, B: TalentSensitiveFactsPort, C: LearningSensitiveFactsPort, D: BenefitsSensitiveFactsPort, E: EvaluationSensitiveFactsPort> PeoplePayrollSensitiveFactsReadPort<PgTransactionError<BusinessError>> for BoundSensitive<'_, A, B, C, D, E> {
    fn read_employee_person<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> PeoplePayrollSensitiveFactsReadFuture<'a, Option<EmployeePersonFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.people_payroll_sensitive_facts;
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
            let port = self.people_payroll_sensitive_facts;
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
            let port = self.people_payroll_sensitive_facts;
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
            let port = self.people_payroll_sensitive_facts;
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
            let port = self.people_payroll_sensitive_facts;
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
            let port = self.people_payroll_sensitive_facts;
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
            let port = self.people_payroll_sensitive_facts;
            let connection = &mut *self.c;
            port.read_benefit_plan(connection, query)
                .await
        })
    }
}

impl<A: PeoplePayrollSensitiveFactsPort, B: TalentSensitiveFactsPort, C: LearningSensitiveFactsPort, D: BenefitsSensitiveFactsPort, E: EvaluationSensitiveFactsPort> TalentSensitiveFactsReadPort<PgTransactionError<BusinessError>> for BoundSensitive<'_, A, B, C, D, E> {
    fn read_talent_candidate<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> TalentSensitiveFactsReadFuture<'a, Option<TalentCandidateFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.talent_sensitive_facts;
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
            let port = self.talent_sensitive_facts;
            let connection = &mut *self.c;
            port.read_talent_offer(connection, query)
                .await
        })
    }
}

impl<A: PeoplePayrollSensitiveFactsPort, B: TalentSensitiveFactsPort, C: LearningSensitiveFactsPort, D: BenefitsSensitiveFactsPort, E: EvaluationSensitiveFactsPort> LearningSensitiveFactsReadPort<PgTransactionError<BusinessError>> for BoundSensitive<'_, A, B, C, D, E> {
    fn read_learning_course<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> LearningSensitiveFactsReadFuture<'a, Option<LearningCourseFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.learning_sensitive_facts;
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
            let port = self.learning_sensitive_facts;
            let connection = &mut *self.c;
            port.read_learning_assignment(connection, query)
                .await
        })
    }
}

impl<A: PeoplePayrollSensitiveFactsPort, B: TalentSensitiveFactsPort, C: LearningSensitiveFactsPort, D: BenefitsSensitiveFactsPort, E: EvaluationSensitiveFactsPort> BenefitsSensitiveFactsReadPort<PgTransactionError<BusinessError>> for BoundSensitive<'_, A, B, C, D, E> {
    fn read_benefit_dependent<'a>(
        &'a mut self,
        query: &'a SensitiveOwnerQuery,
    ) -> BenefitsSensitiveFactsReadFuture<'a, Option<BenefitDependentFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.benefits_sensitive_facts;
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
            let port = self.benefits_sensitive_facts;
            let connection = &mut *self.c;
            port.read_benefit_election(connection, query)
                .await
        })
    }
}

impl<A: PeoplePayrollSensitiveFactsPort, B: TalentSensitiveFactsPort, C: LearningSensitiveFactsPort, D: BenefitsSensitiveFactsPort, E: EvaluationSensitiveFactsPort> EvaluationSensitiveFactsReadPort<PgTransactionError<BusinessError>> for BoundSensitive<'_, A, B, C, D, E> {
    fn evaluation_authority<'a>(
        &'a mut self,
        actor: &'a SensitiveActor,
        permission: &'a str,
    ) -> EvaluationSensitiveFactsReadFuture<'a, SensitiveActor, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.evaluation_sensitive_facts;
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
            let port = self.evaluation_sensitive_facts;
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
            let port = self.evaluation_sensitive_facts;
            let connection = &mut *self.c;
            port.evaluation_definition(connection, actor, definition_id, kind)
                .await
        })
    }
}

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
