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
pub use crate::application::sensitive_policy::{
    BenefitsSensitiveFactsPort, EvaluationSensitiveFactsPort, LearningSensitiveFactsPort,
    PeoplePayrollSensitiveFactsPort, SensitiveOwnerQuery, SensitiveVersionPort, VersionGuard,
    TalentSensitiveFactsPort, authorize_sensitive_attachment_target,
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
