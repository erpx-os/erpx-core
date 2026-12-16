//! Pure Files policy for sensitive attachment targets.
//!
//! Rust port of the TypeScript internal policy in
//! `domain/attachments/sensitive-policy.ts` (registry data) and
//! `application/attachments/sensitive-policy.ts` (decisions). This layer
//! is transport- and persistence-independent: the caller fetches the
//! owner facts through the application ports (see
//! `crate::application::sensitive_policy`), then applies one of the
//! decision functions here. No owner SQL lives in this module.
//!
//! The actor permission list is the caller's *current* effective
//! intersection (TypeScript `hasPermission`), supplied by composition
//! from the retained assignment. It is never a request claim. Almost
//! every denial is the same private not-found (TypeScript
//! `privateNotFound`), so a missing record, an out-of-scope record and
//! a missing permission are indistinguishable; the single exception is
//! the accepted-offer hire-handoff lock. Failure codes and messages are
//! exact; the `FailureKind` mapping is 404 -> NotFound, 409 -> Conflict.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Attachment operation, mirroring the TypeScript `AttachmentOperation`
/// union. Every non-`read` operation follows the TypeScript write branch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Read,
    Write,
    Bind,
    Publish,
    Withdraw,
    Revoke,
    RevokeHistory,
}

impl Operation {
    pub fn is_read(self) -> bool {
        matches!(self, Self::Read)
    }

    /// Wire spelling used by the TypeScript policy surface.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "bind" => Some(Self::Bind),
            "publish" => Some(Self::Publish),
            "withdraw" => Some(Self::Withdraw),
            "revoke" => Some(Self::Revoke),
            "revoke-history" => Some(Self::RevokeHistory),
            _ => None,
        }
    }
}

/// Current selected-work actor facts the policy needs. `branch_id` /
/// `department_id` are the selected work scope (`None` or empty means no
/// selector, matching TypeScript truthiness).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SensitiveActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// Current effective permission list.
    pub permissions: Vec<String>,
}

impl SensitiveActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Whether a Branch selector is selected (TypeScript truthiness).
    pub fn has_branch_selector(&self) -> bool {
        selected(self.branch_id.as_deref()).is_some()
    }

    /// Whether a Department selector is selected (TypeScript truthiness).
    pub fn has_department_selector(&self) -> bool {
        selected(self.department_id.as_deref()).is_some()
    }
}

/// Files target scope returned on allow (TypeScript `AttachmentTargetScope`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SensitiveAttachmentScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// Pure target routing for the fourteen families this policy covers,
/// keyed by target type only, exactly as TypeScript
/// `isSensitiveAttachmentTarget` does. Any other target type is not
/// handled here and the caller falls through to the next internal policy
/// (TypeScript returns `null`). The caller validates the registered
/// `(target_type, purpose_key, component_kind)` policy entry before
/// calling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SensitiveTargetKind {
    HrPerson,
    HrEvaluationAssessment,
    PeopleLifecycleCase,
    PeopleClearanceTask,
    PayrollRun,
    PayrollAdvance,
    PayrollFinalPay,
    TalentCandidate,
    TalentOffer,
    LearningCourse,
    LearningAssignment,
    BenefitPlan,
    BenefitDependent,
    BenefitElection,
}

impl SensitiveTargetKind {
    pub fn target_type(self) -> &'static str {
        match self {
            Self::HrPerson => "hr_person",
            Self::HrEvaluationAssessment => "hr_evaluation_assessment",
            Self::PeopleLifecycleCase => "people_lifecycle_case",
            Self::PeopleClearanceTask => "people_clearance_task",
            Self::PayrollRun => "payroll_run",
            Self::PayrollAdvance => "payroll_advance",
            Self::PayrollFinalPay => "payroll_final_pay",
            Self::TalentCandidate => "talent_candidate",
            Self::TalentOffer => "talent_offer",
            Self::LearningCourse => "learning_course",
            Self::LearningAssignment => "learning_assignment",
            Self::BenefitPlan => "benefit_plan",
            Self::BenefitDependent => "benefit_dependent",
            Self::BenefitElection => "benefit_election",
        }
    }
}

/// Route one target type, exactly as the TypeScript switch does.
pub fn target_kind(target_type: &str) -> Option<SensitiveTargetKind> {
    match target_type {
        "hr_person" => Some(SensitiveTargetKind::HrPerson),
        "hr_evaluation_assessment" => Some(SensitiveTargetKind::HrEvaluationAssessment),
        "people_lifecycle_case" => Some(SensitiveTargetKind::PeopleLifecycleCase),
        "people_clearance_task" => Some(SensitiveTargetKind::PeopleClearanceTask),
        "payroll_run" => Some(SensitiveTargetKind::PayrollRun),
        "payroll_advance" => Some(SensitiveTargetKind::PayrollAdvance),
        "payroll_final_pay" => Some(SensitiveTargetKind::PayrollFinalPay),
        "talent_candidate" => Some(SensitiveTargetKind::TalentCandidate),
        "talent_offer" => Some(SensitiveTargetKind::TalentOffer),
        "learning_course" => Some(SensitiveTargetKind::LearningCourse),
        "learning_assignment" => Some(SensitiveTargetKind::LearningAssignment),
        "benefit_plan" => Some(SensitiveTargetKind::BenefitPlan),
        "benefit_dependent" => Some(SensitiveTargetKind::BenefitDependent),
        "benefit_election" => Some(SensitiveTargetKind::BenefitElection),
        _ => None,
    }
}

/// TypeScript `isSensitiveAttachmentTarget`: the target type appears in
/// the sensitive registry, regardless of purpose.
pub fn is_sensitive_attachment_target(target_type: &str) -> bool {
    target_kind(target_type).is_some()
}

/// Minimal registered-policy projection (TypeScript
/// `sensitiveAttachmentPolicies`): the uniform defaults (version 1,
/// document media types, 10 MiB max bytes, zero required count, no
/// retention key, no publication, no portal upload) stay with the Files
/// attachment registry, which owns them. `publication` is therefore
/// always `false` here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SensitiveAttachmentPolicy {
    pub target_type: &'static str,
    pub purpose_key: &'static str,
    pub component_kinds: &'static [&'static str],
    pub classification: &'static str,
    pub max_files: u32,
    pub publication: bool,
}

const fn policy(
    target_type: &'static str,
    purpose_key: &'static str,
    component_kinds: &'static [&'static str],
    classification: &'static str,
    max_files: u32,
) -> SensitiveAttachmentPolicy {
    SensitiveAttachmentPolicy {
        target_type,
        purpose_key,
        component_kinds,
        classification,
        max_files,
        publication: false,
    }
}

const RECORD: &[&str] = &["record"];
const ACTION: &[&str] = &["action"];
const RECORD_ACTION: &[&str] = &["record", "action"];

const POLICIES: [SensitiveAttachmentPolicy; 27] = [
    policy("hr_person", "identity_document", RECORD, "restricted", 10),
    policy("hr_person", "work_permit", RECORD, "restricted", 10),
    policy("hr_person", "tax_document", RECORD, "restricted", 10),
    policy("hr_person", "bank_document", RECORD, "restricted", 10),
    policy(
        "hr_person",
        "employment_contract",
        RECORD,
        "confidential",
        10,
    ),
    policy(
        "hr_person",
        "employment_amendment",
        RECORD,
        "confidential",
        10,
    ),
    policy(
        "hr_person",
        "professional_certificate",
        RECORD,
        "confidential",
        10,
    ),
    policy(
        "hr_person",
        "compensation_authorization",
        RECORD,
        "restricted",
        10,
    ),
    policy(
        "hr_evaluation_assessment",
        "evaluation_evidence",
        RECORD,
        "restricted",
        10,
    ),
    policy(
        "people_lifecycle_case",
        "offer_document",
        RECORD,
        "restricted",
        10,
    ),
    policy(
        "people_lifecycle_case",
        "transfer_document",
        RECORD,
        "restricted",
        10,
    ),
    policy(
        "people_lifecycle_case",
        "offboarding_document",
        RECORD,
        "restricted",
        10,
    ),
    policy(
        "people_clearance_task",
        "clearance_evidence",
        ACTION,
        "restricted",
        10,
    ),
    policy(
        "payroll_run",
        "correction_support",
        ACTION,
        "restricted",
        10,
    ),
    policy(
        "payroll_advance",
        "advance_support",
        RECORD,
        "restricted",
        10,
    ),
    policy(
        "payroll_final_pay",
        "final_pay_support",
        RECORD,
        "restricted",
        10,
    ),
    policy("talent_candidate", "cv", RECORD, "restricted", 50),
    policy("talent_candidate", "portfolio", RECORD, "restricted", 50),
    policy("talent_candidate", "work_sample", RECORD, "restricted", 50),
    policy(
        "talent_candidate",
        "background_document",
        RECORD,
        "restricted",
        50,
    ),
    policy("talent_offer", "offer_document", RECORD, "restricted", 10),
    policy(
        "learning_course",
        "course_material",
        RECORD,
        "confidential",
        50,
    ),
    policy(
        "learning_assignment",
        "certificate",
        RECORD_ACTION,
        "confidential",
        10,
    ),
    policy(
        "benefit_plan",
        "benefit_booklet",
        RECORD,
        "confidential",
        50,
    ),
    policy(
        "benefit_dependent",
        "dependent_proof",
        RECORD_ACTION,
        "restricted",
        10,
    ),
    policy(
        "benefit_election",
        "election_document",
        RECORD_ACTION,
        "restricted",
        10,
    ),
    policy(
        "benefit_election",
        "provider_proof",
        RECORD_ACTION,
        "restricted",
        10,
    ),
];

pub fn sensitive_attachment_policies() -> &'static [SensitiveAttachmentPolicy] {
    &POLICIES
}

/// HR person row (TypeScript `readHrPeople1` result). `is_self` is the
/// raw owner counter; the TypeScript rule is `Number(...) > 0`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmployeePersonFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub is_self: i64,
}

/// People lifecycle case row (TypeScript `readPeopleLifecycleCases1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleCaseFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// Clearance/preparation task row shared by the clearance-task and
/// final-pay reads (TypeScript `readPeoplePreparationTasks1` and
/// `readHrPayrollFinalPayPreparations1` have the same projected shape).
/// `clearance_type` is the raw owner value: an empty string is the
/// TypeScript falsy-kind case and an unknown kind carries no clearance
/// permission, exactly as in TypeScript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClearanceTaskFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub status: String,
    pub assignee_id: Option<String>,
    pub completed_by: Option<String>,
    pub clearance_type: String,
}

/// Payroll run row (TypeScript `readHrPayrollRuns1`): the TypeScript
/// projection carries no Branch/Department, so the returned scope never
/// does either.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayrollRunFacts {
    pub company_id: String,
    pub version: i64,
}

/// Payroll advance row (TypeScript `readHrPayrollAdvances1` result,
/// projected to the facts this policy reads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayrollAdvanceFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub status: String,
    pub is_self: i64,
}

/// Talent candidate row (TypeScript `readTalentApplications1` result).
/// Scope and the scope check use the owner Branch/Department.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TalentCandidateFacts {
    pub company_id: String,
    pub owner_branch_id: Option<String>,
    pub owner_department_id: Option<String>,
    pub version: i64,
    pub is_owner: i64,
}

/// Talent offer row (TypeScript `readTalentOffers1` result).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TalentOfferFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub owner_id: String,
    /// Raw counter; the TypeScript lock rule is `Number(...) > 0`.
    pub pending_hire_delivery: i64,
}

/// Learning course row (TypeScript `readLearningAssignments1` result):
/// the TypeScript projection carries no Branch/Department.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearningCourseFacts {
    pub company_id: String,
    pub version: i64,
    pub status: String,
    pub is_learner: i64,
}

/// Learning assignment row (TypeScript `readLearningAssignments2`
/// result, projected to the facts this policy reads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearningAssignmentFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub status: String,
    pub is_learner: i64,
}

/// Benefit plan row (TypeScript `readHrPeople2` result): the TypeScript
/// projection carries no Branch/Department.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitPlanFacts {
    pub company_id: String,
    pub version: i64,
    pub status: String,
    pub is_employee: i64,
}

/// Benefit dependent row (TypeScript `readBenefitDependents1` result).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitDependentFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub status: String,
    pub is_owner: i64,
}

/// Benefit election row (TypeScript `readBenefitElections1` result).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenefitElectionFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub status: String,
    pub is_owner: i64,
}

/// Evaluation assessment row projected to the facts this policy reads
/// (TypeScript `AssessmentRow`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationAssessmentRowFacts {
    pub cycle_id: String,
    pub status: String,
    pub version: i64,
}

/// Evaluation employee projected to the facts this policy reads
/// (TypeScript `EvaluationEmployee`): the returned scope takes its
/// Branch/Department from here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationEmployeeFacts {
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Evaluation assessment detail (TypeScript `evaluationAssessment`
/// result): the row plus its employee.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationAssessmentFacts {
    pub row: EvaluationAssessmentRowFacts,
    pub employee: EvaluationEmployeeFacts,
}

/// Evaluation cycle definition projected to the facts this policy reads
/// (TypeScript `evaluationDefinition(actor, id, "cycle")` result):
/// `cycle.data.status`. `None` is an absent status, which is never
/// `"open"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluationDefinitionFacts {
    pub status: Option<String>,
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// TypeScript `privateNotFound`: the single denial for a missing row, an
/// out-of-scope row and a failed permission/identity/status rule.
fn private_not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "The file owner was not found in this workspace.",
    )
}

fn hire_handoff_pending() -> BusinessError {
    err(
        FailureKind::Conflict,
        "HIRE_HANDOFF_PENDING",
        "Complete the original HR hire delivery before changing accepted-offer files.",
    )
}

/// Selected work scope selector: `None` or empty means no selector,
/// matching TypeScript truthiness.
fn selected(selector: Option<&str>) -> Option<&str> {
    selector.filter(|value| !value.is_empty())
}

/// TypeScript `inScope`: a selected Branch/Department must equal the
/// row's, including when the row carries none.
fn in_scope(actor: &SensitiveActor, branch_id: Option<&str>, department_id: Option<&str>) -> bool {
    selected(actor.branch_id.as_deref()).is_none_or(|branch| Some(branch) == branch_id)
        && selected(actor.department_id.as_deref())
            .is_none_or(|department| Some(department) == department_id)
}

fn target_scope(
    company_id: &str,
    branch_id: Option<String>,
    department_id: Option<String>,
    version: i64,
    operation: Operation,
) -> SensitiveAttachmentScope {
    SensitiveAttachmentScope {
        company_id: company_id.to_owned(),
        branch_id,
        department_id,
        version,
        editable: !operation.is_read(),
    }
}

/// The clearance permission for a clearance kind (TypeScript
/// `clearancePermissions`): `hr` -> `people.manage`, `directory` ->
/// `iam.directory.manage`, `payroll` -> `payroll.prepare`, `finance` ->
/// `finance.write`; `handover`/`equipment` and any unknown kind carry no
/// required permission.
pub fn clearance_permission(clearance_type: &str) -> Option<&'static str> {
    match clearance_type {
        "hr" => Some("people.manage"),
        "directory" => Some("iam.directory.manage"),
        "payroll" => Some("payroll.prepare"),
        "finance" => Some("finance.write"),
        _ => None,
    }
}

fn company_scoped_clearance(clearance_type: &str) -> bool {
    matches!(clearance_type, "payroll" | "finance" | "directory")
}

/// TypeScript `canCompleteClearance`: the assigned worker holding the
/// kind's permission (when the kind has one); `payroll`/`finance`/
/// `directory` kinds additionally require no selected Branch or
/// Department. An empty kind never completes.
pub fn can_complete_clearance(actor: &SensitiveActor, task: &ClearanceTaskFacts) -> bool {
    if task.clearance_type.is_empty() || task.assignee_id.as_deref() != Some(actor.user_id.as_str())
    {
        return false;
    }
    let permitted = clearance_permission(&task.clearance_type)
        .is_none_or(|permission| actor.has_permission(permission));
    permitted
        && (!company_scoped_clearance(&task.clearance_type)
            || (!actor.has_branch_selector() && !actor.has_department_selector()))
}

/// TypeScript `canReadClearanceEvidence`: the kind's permission (when
/// the kind has one), no selected Branch/Department for the
/// company-scoped kinds, and only the assigned worker (or the worker
/// whose completed decision is in the history) may read. An empty kind
/// never reads.
pub fn can_read_clearance_evidence(actor: &SensitiveActor, task: &ClearanceTaskFacts) -> bool {
    if task.clearance_type.is_empty() {
        return false;
    }
    if clearance_permission(&task.clearance_type)
        .is_some_and(|permission| !actor.has_permission(permission))
    {
        return false;
    }
    if company_scoped_clearance(&task.clearance_type)
        && (actor.has_branch_selector() || actor.has_department_selector())
    {
        return false;
    }
    task.assignee_id.as_deref() == Some(actor.user_id.as_str())
        || task.completed_by.as_deref() == Some(actor.user_id.as_str())
}

/// Purposes an employee may read on their own record without
/// `people.documents.read` (TypeScript `employeeSelfVisible`).
const EMPLOYEE_SELF_VISIBLE_PURPOSES: [&str; 3] = [
    "employment_contract",
    "employment_amendment",
    "professional_certificate",
];

/// HR person scope: exact scope, then `people.documents.read`/`manage`,
/// with the employee themself allowed to read the self-visible purposes
/// and to write only `professional_certificate`.
pub fn employee_person_scope(
    actor: &SensitiveActor,
    purpose_key: &str,
    operation: Operation,
    row: Option<&EmployeePersonFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    if !in_scope(
        actor,
        row.branch_id.as_deref(),
        row.department_id.as_deref(),
    ) {
        return Err(private_not_found());
    }
    let self_record = row.is_self > 0;
    let read = actor.has_permission("people.documents.read")
        || (self_record && EMPLOYEE_SELF_VISIBLE_PURPOSES.contains(&purpose_key));
    let write = actor.has_permission("people.documents.manage")
        || (self_record && purpose_key == "professional_certificate");
    if if operation.is_read() { !read } else { !write } {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        row.branch_id.clone(),
        row.department_id.clone(),
        row.version,
        operation,
    ))
}

/// Evaluation permission pre-check, applied to the refreshed actor
/// returned by the evaluation-authority port: `people.compensation.read`
/// plus `people.documents.read` to read or `people.documents.manage`
/// otherwise. Runs before the assessment read, exactly as in TypeScript.
pub fn evaluation_precheck(
    actor: &SensitiveActor,
    operation: Operation,
) -> Result<(), BusinessError> {
    let documents = if operation.is_read() {
        "people.documents.read"
    } else {
        "people.documents.manage"
    };
    if !actor.has_permission("people.compensation.read") || !actor.has_permission(documents) {
        return Err(private_not_found());
    }
    Ok(())
}

/// Evaluation assessment scope after [`evaluation_precheck`] and the
/// assessment/cycle reads: writes require a `draft`/`calibrating`
/// assessment in an `open` cycle; reads have no status rule. The scope
/// company is the refreshed actor's Company and Branch/Department come
/// from the employee, exactly as in TypeScript.
pub fn evaluation_assessment_scope(
    actor: &SensitiveActor,
    operation: Operation,
    assessment: &EvaluationAssessmentFacts,
    cycle_status: Option<&str>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    if !operation.is_read()
        && (!matches!(assessment.row.status.as_str(), "draft" | "calibrating")
            || cycle_status != Some("open"))
    {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &actor.company_id,
        assessment.employee.branch_id.clone(),
        assessment.employee.department_id.clone(),
        assessment.row.version,
        operation,
    ))
}

/// People lifecycle case scope: exact scope plus
/// `people.documents.read` to read or `people.documents.manage`
/// otherwise.
pub fn lifecycle_case_scope(
    actor: &SensitiveActor,
    operation: Operation,
    row: Option<&LifecycleCaseFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    let permission = if operation.is_read() {
        "people.documents.read"
    } else {
        "people.documents.manage"
    };
    if !in_scope(
        actor,
        row.branch_id.as_deref(),
        row.department_id.as_deref(),
    ) || !actor.has_permission(permission)
    {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        row.branch_id.clone(),
        row.department_id.clone(),
        row.version,
        operation,
    ))
}

/// People clearance task scope: exact scope, then reads need
/// [`can_read_clearance_evidence`] and writes need a `pending` task the
/// actor [`can_complete_clearance`].
pub fn clearance_task_scope(
    actor: &SensitiveActor,
    operation: Operation,
    row: Option<&ClearanceTaskFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    if !in_scope(
        actor,
        row.branch_id.as_deref(),
        row.department_id.as_deref(),
    ) {
        return Err(private_not_found());
    }
    let allowed = if operation.is_read() {
        can_read_clearance_evidence(actor, row)
    } else {
        row.status == "pending" && can_complete_clearance(actor, row)
    };
    if !allowed {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        row.branch_id.clone(),
        row.department_id.clone(),
        row.version,
        operation,
    ))
}

/// Payroll run scope: any selected Branch or Department denies, plus
/// `payroll.documents.read` to read or `payroll.documents.manage`
/// otherwise. The returned scope carries no Branch/Department.
pub fn payroll_run_scope(
    actor: &SensitiveActor,
    operation: Operation,
    row: Option<&PayrollRunFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    let permission = if operation.is_read() {
        "payroll.documents.read"
    } else {
        "payroll.documents.manage"
    };
    if actor.has_branch_selector()
        || actor.has_department_selector()
        || !actor.has_permission(permission)
    {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        None,
        None,
        row.version,
        operation,
    ))
}

/// Payroll advance scope: exact scope; reads need
/// `payroll.documents.read` or the requester themself, writes need
/// `payroll.documents.manage` or the requester themself on a `pending`
/// advance.
pub fn payroll_advance_scope(
    actor: &SensitiveActor,
    operation: Operation,
    row: Option<&PayrollAdvanceFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    if !in_scope(
        actor,
        row.branch_id.as_deref(),
        row.department_id.as_deref(),
    ) {
        return Err(private_not_found());
    }
    let self_record = row.is_self > 0;
    let read = actor.has_permission("payroll.documents.read") || self_record;
    let write = actor.has_permission("payroll.documents.manage")
        || (self_record && row.status == "pending");
    if if operation.is_read() { !read } else { !write } {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        row.branch_id.clone(),
        row.department_id.clone(),
        row.version,
        operation,
    ))
}

/// Final-pay scope: exact scope; reads need `payroll.documents.read`
/// and [`can_read_clearance_evidence`], writes need
/// `payroll.documents.manage`, a `prepared` preparation and
/// [`can_complete_clearance`].
pub fn final_pay_scope(
    actor: &SensitiveActor,
    operation: Operation,
    row: Option<&ClearanceTaskFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    if !in_scope(
        actor,
        row.branch_id.as_deref(),
        row.department_id.as_deref(),
    ) {
        return Err(private_not_found());
    }
    let allowed = if operation.is_read() {
        actor.has_permission("payroll.documents.read") && can_read_clearance_evidence(actor, row)
    } else {
        actor.has_permission("payroll.documents.manage")
            && row.status == "prepared"
            && can_complete_clearance(actor, row)
    };
    if !allowed {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        row.branch_id.clone(),
        row.department_id.clone(),
        row.version,
        operation,
    ))
}

/// Talent candidate scope: exact scope against the owner
/// Branch/Department; writes need `talent.documents.manage`, reads need
/// `talent.documents.read` and (manager or owner).
pub fn talent_candidate_scope(
    actor: &SensitiveActor,
    operation: Operation,
    row: Option<&TalentCandidateFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    let can_manage = actor.has_permission("talent.documents.manage");
    let can_read =
        actor.has_permission("talent.documents.read") && (can_manage || row.is_owner > 0);
    if !in_scope(
        actor,
        row.owner_branch_id.as_deref(),
        row.owner_department_id.as_deref(),
    ) || if operation.is_read() {
        !can_read
    } else {
        !can_manage
    } {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        row.owner_branch_id.clone(),
        row.owner_department_id.clone(),
        row.version,
        operation,
    ))
}

/// Talent offer scope: exact scope; writes need
/// `talent.documents.manage`, reads need `talent.documents.read` and
/// (manager or the offer owner). A write is then locked while the
/// original HR hire delivery is pending (the one non-not-found denial
/// in this policy).
pub fn talent_offer_scope(
    actor: &SensitiveActor,
    operation: Operation,
    row: Option<&TalentOfferFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    if !in_scope(
        actor,
        row.branch_id.as_deref(),
        row.department_id.as_deref(),
    ) {
        return Err(private_not_found());
    }
    let can_manage = actor.has_permission("talent.documents.manage");
    let can_read = actor.has_permission("talent.documents.read")
        && (can_manage || row.owner_id == actor.user_id);
    if if operation.is_read() {
        !can_read
    } else {
        !can_manage
    } {
        return Err(private_not_found());
    }
    if !operation.is_read() && row.pending_hire_delivery > 0 {
        return Err(hire_handoff_pending());
    }
    Ok(target_scope(
        &row.company_id,
        row.branch_id.clone(),
        row.department_id.clone(),
        row.version,
        operation,
    ))
}

/// Learning course scope (no scope check, as in TypeScript): reads need
/// `learning.documents.read` or a learner on a `published`/`retired`
/// course, writes need `learning.documents.manage`. The returned scope
/// carries no Branch/Department.
pub fn learning_course_scope(
    actor: &SensitiveActor,
    operation: Operation,
    row: Option<&LearningCourseFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    let read = actor.has_permission("learning.documents.read")
        || (row.is_learner > 0 && matches!(row.status.as_str(), "published" | "retired"));
    let write = actor.has_permission("learning.documents.manage");
    if if operation.is_read() { !read } else { !write } {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        None,
        None,
        row.version,
        operation,
    ))
}

/// Learning assignment scope: exact scope; reads need
/// `learning.documents.read` or the learner, writes need
/// `learning.documents.manage` or the learner on an `in_progress`/
/// `completed` assignment.
pub fn learning_assignment_scope(
    actor: &SensitiveActor,
    operation: Operation,
    row: Option<&LearningAssignmentFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    if !in_scope(
        actor,
        row.branch_id.as_deref(),
        row.department_id.as_deref(),
    ) {
        return Err(private_not_found());
    }
    let self_record = row.is_learner > 0;
    let read = actor.has_permission("learning.documents.read") || self_record;
    let write = actor.has_permission("learning.documents.manage")
        || (self_record && matches!(row.status.as_str(), "in_progress" | "completed"));
    if if operation.is_read() { !read } else { !write } {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        row.branch_id.clone(),
        row.department_id.clone(),
        row.version,
        operation,
    ))
}

/// Benefit plan scope (no scope check, as in TypeScript): reads need
/// `benefits.documents.read` or an employee on a `published`/`retired`
/// plan, writes need `benefits.documents.manage`. The returned scope
/// carries no Branch/Department.
pub fn benefit_plan_scope(
    actor: &SensitiveActor,
    operation: Operation,
    row: Option<&BenefitPlanFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    let read = actor.has_permission("benefits.documents.read")
        || (row.is_employee > 0 && matches!(row.status.as_str(), "published" | "retired"));
    let write = actor.has_permission("benefits.documents.manage");
    if if operation.is_read() { !read } else { !write } {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        None,
        None,
        row.version,
        operation,
    ))
}

/// Benefit dependent scope: exact scope; reads need
/// `benefits.documents.read` or the owner, writes need
/// `benefits.documents.manage` or the owner on a `pending` dependent.
pub fn benefit_dependent_scope(
    actor: &SensitiveActor,
    operation: Operation,
    row: Option<&BenefitDependentFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    if !in_scope(
        actor,
        row.branch_id.as_deref(),
        row.department_id.as_deref(),
    ) {
        return Err(private_not_found());
    }
    let self_record = row.is_owner > 0;
    let read = actor.has_permission("benefits.documents.read") || self_record;
    let write = actor.has_permission("benefits.documents.manage")
        || (self_record && row.status == "pending");
    if if operation.is_read() { !read } else { !write } {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        row.branch_id.clone(),
        row.department_id.clone(),
        row.version,
        operation,
    ))
}

/// Benefit election scope: exact scope; managers read with
/// `benefits.documents.read` and write with `benefits.documents.manage`
/// for any purpose/status. The owner reads `election_document` at any
/// status and `provider_proof` only once `acknowledged`/`released`, and
/// writes only `election_document` while `elected`/`submitted`.
pub fn benefit_election_scope(
    actor: &SensitiveActor,
    purpose_key: &str,
    operation: Operation,
    row: Option<&BenefitElectionFacts>,
) -> Result<SensitiveAttachmentScope, BusinessError> {
    let row = row.ok_or_else(private_not_found)?;
    if !in_scope(
        actor,
        row.branch_id.as_deref(),
        row.department_id.as_deref(),
    ) {
        return Err(private_not_found());
    }
    let self_record = row.is_owner > 0;
    let manager_read = actor.has_permission("benefits.documents.read");
    let manager_write = actor.has_permission("benefits.documents.manage");
    let self_read = self_record
        && (purpose_key == "election_document"
            || (purpose_key == "provider_proof"
                && matches!(row.status.as_str(), "acknowledged" | "released")));
    let self_write = self_record
        && purpose_key == "election_document"
        && matches!(row.status.as_str(), "elected" | "submitted");
    if if operation.is_read() {
        !manager_read && !self_read
    } else {
        !manager_write && !self_write
    } {
        return Err(private_not_found());
    }
    Ok(target_scope(
        &row.company_id,
        row.branch_id.clone(),
        row.department_id.clone(),
        row.version,
        operation,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str]) -> SensitiveActor {
        SensitiveActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn grant(actor: &mut SensitiveActor, permissions: &[&str]) {
        actor.permissions = permissions.iter().map(|value| value.to_string()).collect();
    }

    fn unscoped(actor: &mut SensitiveActor) {
        actor.branch_id = None;
        actor.department_id = None;
    }

    fn assert_private(error: BusinessError) {
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(
            error.message,
            "The file owner was not found in this workspace."
        );
    }

    #[test]
    fn routing_covers_each_sensitive_family_only() {
        use SensitiveTargetKind as K;
        for (target_type, kind) in [
            ("hr_person", K::HrPerson),
            ("hr_evaluation_assessment", K::HrEvaluationAssessment),
            ("people_lifecycle_case", K::PeopleLifecycleCase),
            ("people_clearance_task", K::PeopleClearanceTask),
            ("payroll_run", K::PayrollRun),
            ("payroll_advance", K::PayrollAdvance),
            ("payroll_final_pay", K::PayrollFinalPay),
            ("talent_candidate", K::TalentCandidate),
            ("talent_offer", K::TalentOffer),
            ("learning_course", K::LearningCourse),
            ("learning_assignment", K::LearningAssignment),
            ("benefit_plan", K::BenefitPlan),
            ("benefit_dependent", K::BenefitDependent),
            ("benefit_election", K::BenefitElection),
        ] {
            assert_eq!(target_kind(target_type), Some(kind));
            assert_eq!(kind.target_type(), target_type);
            assert!(is_sensitive_attachment_target(target_type));
        }
        assert_eq!(target_kind("support_ticket"), None);
        assert_eq!(target_kind("finance_journal"), None);
        assert_eq!(target_kind(""), None);
        assert!(!is_sensitive_attachment_target("social_post"));
    }

    #[test]
    fn operation_wire_spellings_match_typescript() {
        assert_eq!(Operation::from_wire("read"), Some(Operation::Read));
        assert_eq!(Operation::from_wire("bind"), Some(Operation::Bind));
        assert_eq!(
            Operation::from_wire("revoke-history"),
            Some(Operation::RevokeHistory)
        );
        assert_eq!(Operation::from_wire("delete"), None);
        assert!(Operation::Read.is_read());
        assert!(!Operation::Write.is_read());
    }

    #[test]
    fn registered_policies_match_typescript_registry() {
        let policies = sensitive_attachment_policies();
        assert_eq!(policies.len(), 27);
        assert!(policies.iter().all(|policy| !policy.publication));

        let hr_person = policies
            .iter()
            .filter(|policy| policy.target_type == "hr_person")
            .map(|policy| (policy.purpose_key, policy.classification))
            .collect::<Vec<_>>();
        assert_eq!(
            hr_person,
            vec![
                ("identity_document", "restricted"),
                ("work_permit", "restricted"),
                ("tax_document", "restricted"),
                ("bank_document", "restricted"),
                ("employment_contract", "confidential"),
                ("employment_amendment", "confidential"),
                ("professional_certificate", "confidential"),
                ("compensation_authorization", "restricted"),
            ]
        );

        let election = policies
            .iter()
            .filter(|policy| policy.target_type == "benefit_election")
            .map(|policy| policy.purpose_key)
            .collect::<Vec<_>>();
        assert_eq!(election, vec!["election_document", "provider_proof"]);

        let candidate = policies
            .iter()
            .find(|policy| policy.target_type == "talent_candidate")
            .unwrap();
        assert_eq!(candidate.max_files, 50);
        assert_eq!(candidate.component_kinds, &["record"]);
        let assignment = policies
            .iter()
            .find(|policy| policy.target_type == "learning_assignment")
            .unwrap();
        assert_eq!(assignment.component_kinds, &["record", "action"]);
        let clearance = policies
            .iter()
            .find(|policy| policy.target_type == "people_clearance_task")
            .unwrap();
        assert_eq!(clearance.component_kinds, &["action"]);
    }

    fn employee(is_self: i64) -> EmployeePersonFacts {
        EmployeePersonFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 3,
            is_self,
        }
    }

    #[test]
    fn employee_person_manager_and_self_rules_by_purpose() {
        let manager = actor(&["people.documents.read", "people.documents.manage"]);
        let read = employee_person_scope(
            &manager,
            "identity_document",
            Operation::Read,
            Some(&employee(0)),
        )
        .unwrap();
        assert!(!read.editable);
        assert_eq!(read.version, 3);
        let write = employee_person_scope(
            &manager,
            "bank_document",
            Operation::Write,
            Some(&employee(0)),
        )
        .unwrap();
        assert!(write.editable);

        let self_only = actor(&[]);
        for purpose in [
            "employment_contract",
            "employment_amendment",
            "professional_certificate",
        ] {
            assert!(
                employee_person_scope(&self_only, purpose, Operation::Read, Some(&employee(1)))
                    .is_ok(),
                "{purpose}"
            );
        }
        assert_private(
            employee_person_scope(
                &self_only,
                "identity_document",
                Operation::Read,
                Some(&employee(1)),
            )
            .unwrap_err(),
        );
        assert!(
            employee_person_scope(
                &self_only,
                "professional_certificate",
                Operation::Bind,
                Some(&employee(1)),
            )
            .is_ok()
        );
        assert_private(
            employee_person_scope(
                &self_only,
                "employment_contract",
                Operation::Write,
                Some(&employee(1)),
            )
            .unwrap_err(),
        );
        // A non-self stranger with no permission is denied for every purpose.
        assert_private(
            employee_person_scope(
                &self_only,
                "professional_certificate",
                Operation::Read,
                Some(&employee(0)),
            )
            .unwrap_err(),
        );
    }

    #[test]
    fn employee_person_missing_and_out_of_scope_are_private() {
        let manager = actor(&["people.documents.read"]);
        assert_private(
            employee_person_scope(&manager, "identity_document", Operation::Read, None)
                .unwrap_err(),
        );
        let mut wrong_branch = manager.clone();
        wrong_branch.branch_id = Some("other-branch".into());
        assert_private(
            employee_person_scope(
                &wrong_branch,
                "identity_document",
                Operation::Read,
                Some(&employee(1)),
            )
            .unwrap_err(),
        );
        // A selected Branch against a row carrying none is out of scope.
        let mut no_branch = employee(0);
        no_branch.branch_id = None;
        assert_private(
            employee_person_scope(
                &manager,
                "identity_document",
                Operation::Read,
                Some(&no_branch),
            )
            .unwrap_err(),
        );
        // No selector imposes no scope.
        let mut unscoped = manager;
        unscoped.branch_id = Some(String::new());
        unscoped.department_id = None;
        assert!(
            employee_person_scope(
                &unscoped,
                "identity_document",
                Operation::Read,
                Some(&no_branch)
            )
            .is_ok()
        );
    }

    fn assessment(status: &str) -> EvaluationAssessmentFacts {
        EvaluationAssessmentFacts {
            row: EvaluationAssessmentRowFacts {
                cycle_id: "cycle-1".into(),
                status: status.into(),
                version: 5,
            },
            employee: EvaluationEmployeeFacts {
                branch_id: Some("emp-branch".into()),
                department_id: Some("emp-dept".into()),
            },
        }
    }

    #[test]
    fn evaluation_precheck_requires_compensation_and_documents() {
        let mut refreshed = actor(&["people.compensation.read", "people.documents.read"]);
        assert!(evaluation_precheck(&refreshed, Operation::Read).is_ok());
        assert_private(evaluation_precheck(&refreshed, Operation::Write).unwrap_err());

        grant(&mut refreshed, &["people.documents.manage"]);
        assert_private(evaluation_precheck(&refreshed, Operation::Write).unwrap_err());
        grant(
            &mut refreshed,
            &["people.compensation.read", "people.documents.manage"],
        );
        assert!(evaluation_precheck(&refreshed, Operation::Write).is_ok());
        assert_private(evaluation_precheck(&refreshed, Operation::Read).unwrap_err());
    }

    #[test]
    fn evaluation_writes_need_editable_assessment_in_open_cycle_reads_do_not() {
        let refreshed = actor(&[]);
        for status in ["draft", "calibrating"] {
            let scope = evaluation_assessment_scope(
                &refreshed,
                Operation::Write,
                &assessment(status),
                Some("open"),
            )
            .unwrap();
            assert!(scope.editable);
            assert_eq!(scope.company_id, "company");
            assert_eq!(scope.branch_id.as_deref(), Some("emp-branch"));
            assert_eq!(scope.department_id.as_deref(), Some("emp-dept"));
            assert_eq!(scope.version, 5);
        }
        assert_private(
            evaluation_assessment_scope(
                &refreshed,
                Operation::Write,
                &assessment("submitted"),
                Some("open"),
            )
            .unwrap_err(),
        );
        assert_private(
            evaluation_assessment_scope(
                &refreshed,
                Operation::Write,
                &assessment("draft"),
                Some("closed"),
            )
            .unwrap_err(),
        );
        assert_private(
            evaluation_assessment_scope(&refreshed, Operation::Write, &assessment("draft"), None)
                .unwrap_err(),
        );
        let read = evaluation_assessment_scope(
            &refreshed,
            Operation::Read,
            &assessment("submitted"),
            Some("closed"),
        )
        .unwrap();
        assert!(!read.editable);
    }

    fn lifecycle() -> LifecycleCaseFacts {
        LifecycleCaseFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 2,
        }
    }

    #[test]
    fn lifecycle_case_needs_operation_permission_and_scope() {
        let reader = actor(&["people.documents.read"]);
        assert!(lifecycle_case_scope(&reader, Operation::Read, Some(&lifecycle())).is_ok());
        assert_private(
            lifecycle_case_scope(&reader, Operation::Write, Some(&lifecycle())).unwrap_err(),
        );
        let writer = actor(&["people.documents.manage"]);
        assert!(lifecycle_case_scope(&writer, Operation::Bind, Some(&lifecycle())).is_ok());
        assert_private(
            lifecycle_case_scope(&writer, Operation::Read, Some(&lifecycle())).unwrap_err(),
        );
        assert_private(lifecycle_case_scope(&writer, Operation::Write, None).unwrap_err());

        let mut wrong_dept = writer;
        wrong_dept.department_id = Some("other-dept".into());
        assert_private(
            lifecycle_case_scope(&wrong_dept, Operation::Write, Some(&lifecycle())).unwrap_err(),
        );
    }

    fn clearance(kind: &str, status: &str) -> ClearanceTaskFacts {
        ClearanceTaskFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 4,
            status: status.into(),
            assignee_id: Some("user-1".into()),
            completed_by: None,
            clearance_type: kind.into(),
        }
    }

    #[test]
    fn clearance_helpers_match_typescript_permission_and_identity_rules() {
        assert_eq!(clearance_permission("hr"), Some("people.manage"));
        assert_eq!(
            clearance_permission("directory"),
            Some("iam.directory.manage")
        );
        assert_eq!(clearance_permission("payroll"), Some("payroll.prepare"));
        assert_eq!(clearance_permission("finance"), Some("finance.write"));
        assert_eq!(clearance_permission("handover"), None);
        assert_eq!(clearance_permission("equipment"), None);
        assert_eq!(clearance_permission("unknown"), None);

        // handover needs no permission, only the assignee identity.
        let assignee = actor(&[]);
        assert!(can_complete_clearance(
            &assignee,
            &clearance("handover", "pending")
        ));
        assert!(can_read_clearance_evidence(
            &assignee,
            &clearance("handover", "pending")
        ));
        let mut completed = clearance("handover", "completed");
        completed.assignee_id = Some("someone-else".into());
        completed.completed_by = Some("user-1".into());
        assert!(can_read_clearance_evidence(&assignee, &completed));
        assert!(!can_complete_clearance(&assignee, &completed));

        // hr needs people.manage for both directions.
        assert!(!can_read_clearance_evidence(
            &assignee,
            &clearance("hr", "pending")
        ));
        let mut hr = actor(&["people.manage"]);
        assert!(can_read_clearance_evidence(
            &hr,
            &clearance("hr", "pending")
        ));
        assert!(can_complete_clearance(&hr, &clearance("hr", "pending")));
        let mut stranger = hr.clone();
        stranger.user_id = "user-2".into();
        assert!(!can_read_clearance_evidence(
            &stranger,
            &clearance("hr", "pending")
        ));
        assert!(!can_complete_clearance(
            &stranger,
            &clearance("hr", "pending")
        ));

        // An empty kind never completes or reads.
        assert!(!can_complete_clearance(&hr, &clearance("", "pending")));
        assert!(!can_read_clearance_evidence(&hr, &clearance("", "pending")));

        // Company-scoped kinds reject any selected Branch/Department.
        let mut payroll = actor(&["payroll.prepare"]);
        assert!(!can_complete_clearance(
            &payroll,
            &clearance("payroll", "pending")
        ));
        unscoped(&mut payroll);
        assert!(can_complete_clearance(
            &payroll,
            &clearance("payroll", "pending")
        ));
        assert!(can_read_clearance_evidence(
            &payroll,
            &clearance("payroll", "pending")
        ));
        payroll.branch_id = Some("branch".into());
        assert!(!can_complete_clearance(
            &payroll,
            &clearance("payroll", "pending")
        ));
        assert!(!can_read_clearance_evidence(
            &payroll,
            &clearance("payroll", "pending")
        ));
    }

    #[test]
    fn clearance_task_scope_uses_status_and_helpers_after_scope() {
        let mut assignee = actor(&["people.manage"]);
        let scope = clearance_task_scope(
            &assignee,
            Operation::Write,
            Some(&clearance("hr", "pending")),
        )
        .unwrap();
        assert!(scope.editable);
        grant(&mut assignee, &["people.manage"]);
        // Reads by the assignee are allowed at any status.
        assert!(
            clearance_task_scope(
                &assignee,
                Operation::Read,
                Some(&clearance("hr", "completed"))
            )
            .is_ok()
        );
        assert_private(
            clearance_task_scope(
                &assignee,
                Operation::Write,
                Some(&clearance("hr", "completed")),
            )
            .unwrap_err(),
        );
        let mut stranger = assignee.clone();
        stranger.user_id = "user-2".into();
        assert_private(
            clearance_task_scope(
                &stranger,
                Operation::Write,
                Some(&clearance("hr", "pending")),
            )
            .unwrap_err(),
        );
        assert_private(clearance_task_scope(&assignee, Operation::Read, None).unwrap_err());

        let mut wrong_branch = assignee;
        wrong_branch.branch_id = Some("other-branch".into());
        assert_private(
            clearance_task_scope(
                &wrong_branch,
                Operation::Read,
                Some(&clearance("hr", "pending")),
            )
            .unwrap_err(),
        );
    }

    fn payroll_run() -> PayrollRunFacts {
        PayrollRunFacts {
            company_id: "company".into(),
            version: 6,
        }
    }

    #[test]
    fn payroll_run_denies_any_selected_scope() {
        let mut reader = actor(&["payroll.documents.read"]);
        unscoped(&mut reader);
        let scope = payroll_run_scope(&reader, Operation::Read, Some(&payroll_run())).unwrap();
        assert!(!scope.editable);
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.version, 6);

        let mut scoped = actor(&["payroll.documents.read", "payroll.documents.manage"]);
        assert_private(
            payroll_run_scope(&scoped, Operation::Read, Some(&payroll_run())).unwrap_err(),
        );
        scoped.branch_id = None; // Department selector alone still denies.
        assert_private(
            payroll_run_scope(&scoped, Operation::Write, Some(&payroll_run())).unwrap_err(),
        );

        // An empty selector is no selector (TypeScript truthiness).
        scoped.branch_id = Some(String::new());
        scoped.department_id = Some(String::new());
        assert!(payroll_run_scope(&scoped, Operation::Write, Some(&payroll_run())).is_ok());
        assert_private(payroll_run_scope(&scoped, Operation::Read, None).unwrap_err());

        let mut nobody = actor(&[]);
        unscoped(&mut nobody);
        assert_private(
            payroll_run_scope(&nobody, Operation::Read, Some(&payroll_run())).unwrap_err(),
        );
    }

    fn advance(status: &str, is_self: i64) -> PayrollAdvanceFacts {
        PayrollAdvanceFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 2,
            status: status.into(),
            is_self,
        }
    }

    #[test]
    fn payroll_advance_self_and_manager_rules() {
        let self_only = actor(&[]);
        assert!(
            payroll_advance_scope(&self_only, Operation::Read, Some(&advance("approved", 1)))
                .is_ok()
        );
        assert!(
            payroll_advance_scope(&self_only, Operation::Write, Some(&advance("pending", 1)))
                .is_ok()
        );
        assert_private(
            payroll_advance_scope(&self_only, Operation::Write, Some(&advance("approved", 1)))
                .unwrap_err(),
        );
        assert_private(
            payroll_advance_scope(&self_only, Operation::Read, Some(&advance("pending", 0)))
                .unwrap_err(),
        );

        let manager = actor(&["payroll.documents.read", "payroll.documents.manage"]);
        assert!(
            payroll_advance_scope(&manager, Operation::Write, Some(&advance("approved", 0)))
                .is_ok()
        );

        let mut wrong_dept = manager;
        wrong_dept.department_id = Some("other-dept".into());
        assert_private(
            payroll_advance_scope(&wrong_dept, Operation::Read, Some(&advance("pending", 1)))
                .unwrap_err(),
        );
        assert_private(payroll_advance_scope(&self_only, Operation::Read, None).unwrap_err());
    }

    #[test]
    fn final_pay_needs_documents_permission_status_and_clearance() {
        // payroll clearance kind: payroll.prepare, assignee, no selector.
        let mut actor = actor(&["payroll.documents.read", "payroll.prepare"]);
        unscoped(&mut actor);
        let mut row = clearance("payroll", "prepared");
        row.branch_id = None;
        row.department_id = None;
        assert!(final_pay_scope(&actor, Operation::Read, Some(&row)).is_ok());

        // Without payroll.prepare the clearance read fails closed.
        grant(&mut actor, &["payroll.documents.read"]);
        assert_private(final_pay_scope(&actor, Operation::Read, Some(&row)).unwrap_err());

        // Writes need documents.manage, prepared status and completion rights.
        grant(&mut actor, &["payroll.documents.manage", "payroll.prepare"]);
        let scope = final_pay_scope(&actor, Operation::Write, Some(&row)).unwrap();
        assert!(scope.editable);
        let mut pending = row.clone();
        pending.status = "pending".into();
        assert_private(final_pay_scope(&actor, Operation::Write, Some(&pending)).unwrap_err());

        // A Branch-scoped actor is out of scope before clearance is consulted.
        let mut scoped = actor.clone();
        scoped.branch_id = Some("branch".into());
        assert_private(final_pay_scope(&scoped, Operation::Write, Some(&row)).unwrap_err());
        assert_private(final_pay_scope(&actor, Operation::Read, None).unwrap_err());
    }

    fn candidate() -> TalentCandidateFacts {
        TalentCandidateFacts {
            company_id: "company".into(),
            owner_branch_id: Some("branch".into()),
            owner_department_id: Some("dept".into()),
            version: 7,
            is_owner: 0,
        }
    }

    #[test]
    fn talent_candidate_read_needs_read_permission_and_manager_or_owner() {
        // Manager with both permissions writes and reads.
        let manager = actor(&["talent.documents.read", "talent.documents.manage"]);
        let scope = talent_candidate_scope(&manager, Operation::Write, Some(&candidate())).unwrap();
        assert!(scope.editable);
        assert_eq!(scope.branch_id.as_deref(), Some("branch"));
        assert_eq!(scope.department_id.as_deref(), Some("dept"));
        assert!(talent_candidate_scope(&manager, Operation::Read, Some(&candidate())).is_ok());

        // Manage alone is not enough to read (TypeScript canRead requires read too).
        let manage_only = actor(&["talent.documents.manage"]);
        assert_private(
            talent_candidate_scope(&manage_only, Operation::Read, Some(&candidate())).unwrap_err(),
        );

        // The owner reads with documents.read but cannot write without manage.
        let mut owned = candidate();
        owned.is_owner = 1;
        let owner = actor(&["talent.documents.read"]);
        assert!(talent_candidate_scope(&owner, Operation::Read, Some(&owned)).is_ok());
        assert_private(talent_candidate_scope(&owner, Operation::Write, Some(&owned)).unwrap_err());

        // Owner scope is compared against the owner Branch/Department.
        let mut wrong = owner.clone();
        wrong.branch_id = Some("other-branch".into());
        assert_private(talent_candidate_scope(&wrong, Operation::Read, Some(&owned)).unwrap_err());
        assert_private(talent_candidate_scope(&manager, Operation::Read, None).unwrap_err());
    }

    fn offer(pending_hire_delivery: i64) -> TalentOfferFacts {
        TalentOfferFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 3,
            owner_id: "owner-1".into(),
            pending_hire_delivery,
        }
    }

    #[test]
    fn talent_offer_rules_and_hire_handoff_lock() {
        let manager = actor(&["talent.documents.read", "talent.documents.manage"]);
        assert!(talent_offer_scope(&manager, Operation::Read, Some(&offer(1))).is_ok());
        assert!(talent_offer_scope(&manager, Operation::Write, Some(&offer(0))).is_ok());

        let error = talent_offer_scope(&manager, Operation::Write, Some(&offer(1))).unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "HIRE_HANDOFF_PENDING");
        assert_eq!(
            error.message,
            "Complete the original HR hire delivery before changing accepted-offer files."
        );

        // The lock runs only after the write permission passes.
        let reader = actor(&["talent.documents.read"]);
        assert_private(talent_offer_scope(&reader, Operation::Write, Some(&offer(1))).unwrap_err());

        // The offer owner reads with documents.read but cannot write.
        let mut owner = actor(&["talent.documents.read"]);
        owner.user_id = "owner-1".into();
        assert!(talent_offer_scope(&owner, Operation::Read, Some(&offer(0))).is_ok());
        assert_private(talent_offer_scope(&owner, Operation::Write, Some(&offer(0))).unwrap_err());
        let mut stranger = owner.clone();
        stranger.user_id = "user-9".into();
        assert_private(
            talent_offer_scope(&stranger, Operation::Read, Some(&offer(0))).unwrap_err(),
        );
        assert_private(talent_offer_scope(&manager, Operation::Read, None).unwrap_err());
    }

    fn course(status: &str, is_learner: i64) -> LearningCourseFacts {
        LearningCourseFacts {
            company_id: "company".into(),
            version: 8,
            status: status.into(),
            is_learner,
        }
    }

    #[test]
    fn learning_course_learner_reads_only_published_or_retired() {
        let learner = actor(&[]);
        for status in ["published", "retired"] {
            let scope =
                learning_course_scope(&learner, Operation::Read, Some(&course(status, 1))).unwrap();
            assert_eq!(scope.branch_id, None);
            assert_eq!(scope.department_id, None);
        }
        assert_private(
            learning_course_scope(&learner, Operation::Read, Some(&course("draft", 1)))
                .unwrap_err(),
        );
        assert_private(
            learning_course_scope(&learner, Operation::Write, Some(&course("published", 1)))
                .unwrap_err(),
        );

        let manager = actor(&["learning.documents.read", "learning.documents.manage"]);
        assert!(
            learning_course_scope(&manager, Operation::Read, Some(&course("draft", 0))).is_ok()
        );
        assert!(
            learning_course_scope(&manager, Operation::Write, Some(&course("draft", 0))).is_ok()
        );
        assert_private(learning_course_scope(&manager, Operation::Read, None).unwrap_err());
    }

    fn assignment(status: &str, is_learner: i64) -> LearningAssignmentFacts {
        LearningAssignmentFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 2,
            status: status.into(),
            is_learner,
        }
    }

    #[test]
    fn learning_assignment_learner_write_statuses() {
        let learner = actor(&[]);
        assert!(
            learning_assignment_scope(
                &learner,
                Operation::Read,
                Some(&assignment("not_started", 1))
            )
            .is_ok()
        );
        for status in ["in_progress", "completed"] {
            assert!(
                learning_assignment_scope(&learner, Operation::Write, Some(&assignment(status, 1)))
                    .is_ok(),
                "{status}"
            );
        }
        assert_private(
            learning_assignment_scope(
                &learner,
                Operation::Write,
                Some(&assignment("not_started", 1)),
            )
            .unwrap_err(),
        );

        let manager = actor(&["learning.documents.manage"]);
        assert!(
            learning_assignment_scope(
                &manager,
                Operation::Write,
                Some(&assignment("not_started", 0))
            )
            .is_ok()
        );
        let mut wrong_dept = manager;
        wrong_dept.department_id = Some("other-dept".into());
        assert_private(
            learning_assignment_scope(
                &wrong_dept,
                Operation::Write,
                Some(&assignment("in_progress", 1)),
            )
            .unwrap_err(),
        );
    }

    fn plan(status: &str, is_employee: i64) -> BenefitPlanFacts {
        BenefitPlanFacts {
            company_id: "company".into(),
            version: 4,
            status: status.into(),
            is_employee,
        }
    }

    #[test]
    fn benefit_plan_employee_reads_only_published_or_retired() {
        let employee = actor(&[]);
        assert!(
            benefit_plan_scope(&employee, Operation::Read, Some(&plan("published", 1))).is_ok()
        );
        assert!(benefit_plan_scope(&employee, Operation::Read, Some(&plan("retired", 1))).is_ok());
        assert_private(
            benefit_plan_scope(&employee, Operation::Read, Some(&plan("draft", 1))).unwrap_err(),
        );
        assert_private(
            benefit_plan_scope(&employee, Operation::Write, Some(&plan("published", 1)))
                .unwrap_err(),
        );

        let manager = actor(&["benefits.documents.read", "benefits.documents.manage"]);
        let scope =
            benefit_plan_scope(&manager, Operation::Write, Some(&plan("draft", 0))).unwrap();
        assert_eq!(scope.branch_id, None);
        assert_private(benefit_plan_scope(&manager, Operation::Read, None).unwrap_err());
    }

    fn dependent(status: &str, is_owner: i64) -> BenefitDependentFacts {
        BenefitDependentFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 2,
            status: status.into(),
            is_owner,
        }
    }

    #[test]
    fn benefit_dependent_owner_write_needs_pending() {
        let owner = actor(&[]);
        assert!(
            benefit_dependent_scope(&owner, Operation::Read, Some(&dependent("acknowledged", 1)))
                .is_ok()
        );
        assert!(
            benefit_dependent_scope(&owner, Operation::Write, Some(&dependent("pending", 1)))
                .is_ok()
        );
        assert_private(
            benefit_dependent_scope(
                &owner,
                Operation::Write,
                Some(&dependent("acknowledged", 1)),
            )
            .unwrap_err(),
        );
        assert_private(
            benefit_dependent_scope(&owner, Operation::Read, Some(&dependent("pending", 0)))
                .unwrap_err(),
        );

        let manager = actor(&["benefits.documents.manage"]);
        assert!(
            benefit_dependent_scope(
                &manager,
                Operation::Write,
                Some(&dependent("acknowledged", 0))
            )
            .is_ok()
        );
        let mut wrong_branch = manager;
        wrong_branch.branch_id = Some("other-branch".into());
        assert_private(
            benefit_dependent_scope(
                &wrong_branch,
                Operation::Write,
                Some(&dependent("pending", 1)),
            )
            .unwrap_err(),
        );
    }

    fn election(status: &str, is_owner: i64) -> BenefitElectionFacts {
        BenefitElectionFacts {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            version: 9,
            status: status.into(),
            is_owner,
        }
    }

    #[test]
    fn benefit_election_purpose_and_status_matrix() {
        let owner = actor(&[]);
        // Self read: election_document at any status.
        assert!(
            benefit_election_scope(
                &owner,
                "election_document",
                Operation::Read,
                Some(&election("elected", 1))
            )
            .is_ok()
        );
        // Self read: provider_proof only acknowledged/released.
        for status in ["acknowledged", "released"] {
            assert!(
                benefit_election_scope(
                    &owner,
                    "provider_proof",
                    Operation::Read,
                    Some(&election(status, 1))
                )
                .is_ok(),
                "{status}"
            );
        }
        assert_private(
            benefit_election_scope(
                &owner,
                "provider_proof",
                Operation::Read,
                Some(&election("elected", 1)),
            )
            .unwrap_err(),
        );
        assert_private(
            benefit_election_scope(
                &owner,
                "other_purpose",
                Operation::Read,
                Some(&election("released", 1)),
            )
            .unwrap_err(),
        );
        // Self write: election_document while elected/submitted only.
        for status in ["elected", "submitted"] {
            assert!(
                benefit_election_scope(
                    &owner,
                    "election_document",
                    Operation::Write,
                    Some(&election(status, 1))
                )
                .is_ok(),
                "{status}"
            );
        }
        assert_private(
            benefit_election_scope(
                &owner,
                "election_document",
                Operation::Write,
                Some(&election("acknowledged", 1)),
            )
            .unwrap_err(),
        );
        assert_private(
            benefit_election_scope(
                &owner,
                "provider_proof",
                Operation::Write,
                Some(&election("elected", 1)),
            )
            .unwrap_err(),
        );

        // Managers decide independently of purpose and status.
        let manager = actor(&["benefits.documents.read", "benefits.documents.manage"]);
        assert!(
            benefit_election_scope(
                &manager,
                "provider_proof",
                Operation::Write,
                Some(&election("elected", 0))
            )
            .is_ok()
        );
        assert!(
            benefit_election_scope(
                &manager,
                "other_purpose",
                Operation::Read,
                Some(&election("draft", 0))
            )
            .is_ok()
        );

        let mut wrong_dept = manager;
        wrong_dept.department_id = Some("other-dept".into());
        assert_private(
            benefit_election_scope(
                &wrong_dept,
                "election_document",
                Operation::Read,
                Some(&election("elected", 1)),
            )
            .unwrap_err(),
        );
        assert_private(
            benefit_election_scope(&owner, "election_document", Operation::Read, None).unwrap_err(),
        );
    }
}
