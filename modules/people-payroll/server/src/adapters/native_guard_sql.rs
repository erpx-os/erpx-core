//! Owner-owned command-assertion conditions for People Payroll.
//!
//! A guard is a boolean SELECT condition, never a business write. The axum
//! route wraps the fixed condition in the transaction-local
//! `command_assertions` INSERT and returns it for the caller to execute on its
//! already-open unit. No SQL is accepted from the wire.

/// A fixed assertion condition and its exact positional bind count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeGuardStatement {
    pub kind: &'static str,
    pub condition: &'static str,
    pub bind_count: usize,
}

pub const PP_GUARD_CONTRACTOR_BATCH_UNIQUE: &str = "pp_guard_contractor_batch_unique";
pub const PP_GUARD_BATCH_RETRY_VERSION: &str = "pp_guard_batch_retry_version";
pub const PP_GUARD_BATCH_RETRY_ITEMS: &str = "pp_guard_batch_retry_items";
pub const PP_GUARD_BATCH_EXPORT_ITEM: &str = "pp_guard_batch_export_item";
pub const PP_GUARD_BATCH_EXPORT_VERSION: &str = "pp_guard_batch_export_version";
pub const PP_GUARD_BATCH_EXPORT_ITEMS: &str = "pp_guard_batch_export_items";
pub const PP_GUARD_POSTED_PAYROLL_SOURCE: &str = "pp_guard_posted_payroll_source";
pub const PP_GUARD_BATCH_PAYMENT_VERSION: &str = "pp_guard_batch_payment_version";

pub const PP_GUARD_EVAL_UNIQUE_CYCLE: &str = "pp_guard_eval_unique_cycle";
pub const PP_GUARD_EVAL_PERIOD_OVERLAP: &str = "pp_guard_eval_period_overlap";
pub const PP_GUARD_EVAL_PERIOD_OVERLAP_UPDATE: &str = "pp_guard_eval_period_overlap_update";
pub const PP_GUARD_EVAL_BASIS_VERSION: &str = "pp_guard_eval_basis_version";
pub const PP_GUARD_EVAL_BASIS_EFFECTIVE: &str = "pp_guard_eval_basis_effective";
pub const PP_GUARD_EVAL_POLICY_CONFIRMED: &str = "pp_guard_eval_policy_confirmed";
pub const PP_GUARD_EVAL_PREVIOUS_WAGE: &str = "pp_guard_eval_previous_wage";
pub const PP_GUARD_EVAL_PROPOSED_SNAPSHOT: &str = "pp_guard_eval_proposed_snapshot";
pub const PP_GUARD_EVAL_NO_PUBLISHED_PAYROLL: &str = "pp_guard_eval_no_published_payroll";
pub const PP_GUARD_EVAL_NO_OTHER_WAGE: &str = "pp_guard_eval_no_other_wage";

pub const PP_GUARD_READINESS_EMPLOYEE_COUNT: &str = "pp_guard_readiness_employee_count";
pub const PP_GUARD_READINESS_PEOPLE_ROW: &str = "pp_guard_readiness_people_row";
pub const PP_GUARD_READINESS_WAGE_ROW: &str = "pp_guard_readiness_wage_row";
pub const PP_GUARD_READINESS_TIME_COUNT: &str = "pp_guard_readiness_time_count";
pub const PP_GUARD_READINESS_COST_COUNT: &str = "pp_guard_readiness_cost_count";
pub const PP_GUARD_READINESS_COST_ROW: &str = "pp_guard_readiness_cost_row";
pub const PP_GUARD_READINESS_HANDOFF_COUNT: &str = "pp_guard_readiness_handoff_count";
pub const PP_GUARD_READINESS_HANDOFF_ROW: &str = "pp_guard_readiness_handoff_row";
pub const PP_GUARD_READINESS_ADVANCE_COUNT: &str = "pp_guard_readiness_advance_count";

pub const PP_GUARD_COST_ASSIGNMENT_VERSION: &str = "pp_guard_cost_assignment_version";
pub const PP_GUARD_ENGAGEMENT_VERSION_CURRENCY: &str = "pp_guard_engagement_version_currency";
pub const PP_GUARD_PAY_GROUP_CURRENCY: &str = "pp_guard_pay_group_currency";
pub const PP_GUARD_PAYROLL_RUN_DUPLICATE_PERIOD: &str = "pp_guard_payroll_run_duplicate_period";
pub const PP_GUARD_PREP_TASK_VERSION: &str = "pp_guard_prep_task_version";
pub const PP_GUARD_ENGAGEMENT_PAY_GROUP: &str = "pp_guard_engagement_pay_group";
pub const PP_GUARD_FINAL_PAY_UNIQUE: &str = "pp_guard_final_pay_unique";
pub const PP_GUARD_COUNTRY_PACK_ACTIVE: &str = "pp_guard_country_pack_active";
pub const PP_GUARD_COUNTRY_PACK_STATUS: &str = "pp_guard_country_pack_status";
pub const PP_GUARD_ADVANCE_ENGAGEMENT: &str = "pp_guard_advance_engagement";
pub const PP_GUARD_ADVANCE_NO_PENDING: &str = "pp_guard_advance_no_pending";
pub const PP_GUARD_ADVANCE_VERSION: &str = "pp_guard_advance_version";
pub const PP_GUARD_PAY_GROUP_NULL_OR_ACTIVE: &str = "pp_guard_pay_group_null_or_active";
pub const PP_GUARD_ENGAGEMENT_VERSION: &str = "pp_guard_engagement_version";
pub const PP_GUARD_COMPENSATION_REVISION_VERSION: &str = "pp_guard_compensation_revision_version";
pub const PP_GUARD_COMPENSATION_OVERLAP: &str = "pp_guard_compensation_overlap";

pub const PP_GUARD_ENGAGEMENT_VERSION_SCOPED: &str = "pp_guard_engagement_version_scoped";
pub const PP_GUARD_ACTIVE_ENGAGEMENT: &str = "pp_guard_active_engagement";
pub const PP_GUARD_EDITABLE_TIME_ENTRY: &str = "pp_guard_editable_time_entry";
pub const PP_GUARD_REVIEWABLE_TIME_ENTRY: &str = "pp_guard_reviewable_time_entry";
pub const PP_GUARD_RUN_EVIDENCE_APPROVED: &str = "pp_guard_run_evidence_approved";
pub const PP_GUARD_RUN_MAPPING: &str = "pp_guard_run_mapping";
pub const PP_GUARD_RUN_ITEMS_SETTLED: &str = "pp_guard_run_items_settled";
pub const PP_GUARD_POSTING_UNIQUE: &str = "pp_guard_posting_unique";
pub const PP_GUARD_APPROVED_RUN_EVIDENCE: &str = "pp_guard_approved_run_evidence";
pub const PP_GUARD_CORRECTION_VERSION: &str = "pp_guard_correction_version";
pub const PP_GUARD_RUN_EVIDENCE_REVISION: &str = "pp_guard_run_evidence_revision";
pub const PP_GUARD_POSTED_PAYROLL_RUN: &str = "pp_guard_posted_payroll_run";
pub const PP_GUARD_POSTED_PAYROLL_ITEM: &str = "pp_guard_posted_payroll_item";

pub const PP_GUARD_LIFECYCLE_LEGACY_CASE: &str = "pp_guard_lifecycle_legacy_case";
pub const PP_GUARD_LIFECYCLE_OPEN_CASE: &str = "pp_guard_lifecycle_open_case";
pub const PP_GUARD_ENGAGEMENT_ACTIVE_FOR_PERSON: &str = "pp_guard_engagement_active_for_person";
pub const PP_GUARD_LIFECYCLE_SETTINGS_VERSION: &str = "pp_guard_lifecycle_settings_version";
pub const PP_GUARD_LIFECYCLE_POSITION_PACKAGE: &str = "pp_guard_lifecycle_position_package";

/// Native successors of the retired r23 TypeScript guard fragments. Each
/// condition keeps the exact retired literal and positional binds.
pub const PP_GUARD_EXPENSE_DRAFT_REJECTED: &str = "pp_guard_expense_draft_rejected";
pub const PP_GUARD_RECOVERY_FIRST_PERIOD: &str = "pp_guard_recovery_first_period";

/// Native successors of the r66 expense guards. Each keeps the exact retired
/// condition and positional binds.
pub const PP_GUARD_EXPENSE_INDEPENDENT_CLAIMANT: &str = "pp_guard_expense_independent_claimant";
pub const PP_GUARD_EXPENSE_REQUIRED_INPUTS: &str = "pp_guard_expense_required_inputs";
pub const PP_GUARD_EXPENSE_UNCLAIMED: &str = "pp_guard_expense_unclaimed";

/// Native successors of the r26 payroll-statutory guards. Each keeps the exact
/// retired condition and positional binds.
pub const PP_GUARD_THAI_ENGAGEMENT_VERSION: &str = "pp_guard_thai_engagement_version";
pub const PP_GUARD_THAI_PROFILE_VERSION: &str = "pp_guard_thai_profile_version";
pub const PP_GUARD_THAI_PROFILE_OVERLAP: &str = "pp_guard_thai_profile_overlap";
pub const PP_GUARD_THAI_PACK_EFFECTIVE: &str = "pp_guard_thai_pack_effective";
pub const PP_GUARD_THAI_PROFILE_APPROVED: &str = "pp_guard_thai_profile_approved";
pub const PP_GUARD_THAI_RETAINED_YTD_COUNT: &str = "pp_guard_thai_retained_ytd_count";
pub const PP_GUARD_THAI_RETAINED_YTD_ITEM: &str = "pp_guard_thai_retained_ytd_item";

/// Native successors of the remaining fixed payroll-recovery and expense guard
/// conditions. Each keeps the exact retired literal and positional binds.
pub const PP_GUARD_RECOVERY_SOURCE_BOUND: &str = "pp_guard_recovery_source_bound";
pub const PP_GUARD_RECOVERY_OWN_CONSENT: &str = "pp_guard_recovery_own_consent";
pub const PP_GUARD_RECOVERY_RECOGNITION_VERSION: &str = "pp_guard_recovery_recognition_version";
pub const PP_GUARD_EXPENSE_REVIEW_VERSION: &str = "pp_guard_expense_review_version";
pub const PP_GUARD_EXPENSE_APPROVED_VERSION: &str = "pp_guard_expense_approved_version";
pub const PP_GUARD_EXPENSE_POSTED_VERSION: &str = "pp_guard_expense_posted_version";
pub const PP_GUARD_EXPENSE_CANCEL_VERSION: &str = "pp_guard_expense_cancel_version";
pub const PP_GUARD_EXPENSE_ACCOUNTING_VERSION: &str = "pp_guard_expense_accounting_version";
pub const PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION: &str = "pp_guard_expense_payment_draft_version";
pub const PP_GUARD_EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION: &str =
    "pp_guard_expense_payment_draft_company_version";
pub const PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION: &str = "pp_guard_expense_payment_claim_version";
pub const PP_GUARD_EXPENSE_GL_RETURN_VERSION: &str = "pp_guard_expense_gl_return_version";
pub const PP_GUARD_EXPENSE_ACCOUNTING_APPROVAL_VERSION: &str =
    "pp_guard_expense_accounting_approval_version";
pub const PP_GUARD_EXPENSE_DECISION_VERSION: &str = "pp_guard_expense_decision_version";
pub const PP_GUARD_RECOVERY_REVIEW_VERSION: &str = "pp_guard_recovery_review_version";
pub const PP_GUARD_RECOVERY_CURRENT_MAPPING: &str = "pp_guard_recovery_current_mapping";
pub const PP_GUARD_READINESS_PAY_GROUP_VERSION: &str = "pp_guard_readiness_pay_group_version";
pub const PP_GUARD_READINESS_ENGAGEMENT_VERSION: &str = "pp_guard_readiness_engagement_version";
pub const PP_GUARD_READINESS_TIME_ENTRY_ROW: &str = "pp_guard_readiness_time_entry_row";
pub const PP_GUARD_READINESS_ADVANCE_REPAYMENT: &str = "pp_guard_readiness_advance_repayment";
pub const PP_GUARD_READINESS_RUN_PREVIEW: &str = "pp_guard_readiness_run_preview";

/// Native successors of the fixed hire-handoff person guards. Each keeps the
/// exact retired condition and positional binds.
pub const PP_GUARD_ORG_FLOW_PUBLISHER: &str = "pp_guard_org_flow_publisher";
pub const PP_GUARD_ORG_ENGAGEMENT_LEVEL_ACTIVE: &str = "pp_guard_org_engagement_level_active";
pub const PP_GUARD_ORG_HR_SEAT_PERSON: &str = "pp_guard_org_hr_seat_person";
pub const PP_GUARD_ORG_AUTHORITY_HOLDER: &str = "pp_guard_org_authority_holder";
pub const PP_GUARD_ORG_HR_APPOINTMENT_USER: &str = "pp_guard_org_hr_appointment_user";
pub const PP_GUARD_ORG_ACTIVE_LEVEL_ENGAGEMENT: &str = "pp_guard_org_active_level_engagement";
pub const PP_GUARD_ORG_PERSON_ACTIVE_LEVEL: &str = "pp_guard_org_person_active_level";

pub const PP_GUARD_EXPENSE_PAYMENT_STAGE: &str = "pp_guard_expense_payment_stage";
pub const PP_GUARD_EXPENSE_PAYMENT_TREASURY: &str = "pp_guard_expense_payment_treasury";
pub const PP_GUARD_EXPENSE_PAYMENT_INDEPENDENT: &str = "pp_guard_expense_payment_independent";
pub const PP_GUARD_EXPENSE_PAYMENT_SLIP_EXISTS_V2: &str = "pp_guard_expense_payment_slip_exists_v2";
pub const PP_GUARD_EXPENSE_PAYMENT_SLIP_EXISTS_V1: &str = "pp_guard_expense_payment_slip_exists_v1";
pub const PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V2_BOUND: &str =
    "pp_guard_expense_payment_unique_v2_bound";
pub const PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V2_DRAFT: &str =
    "pp_guard_expense_payment_unique_v2_draft";
pub const PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V1: &str = "pp_guard_expense_payment_unique_v1";
pub const PP_GUARD_WORKFORCE_SOURCE_TIME: &str = "pp_guard_workforce_source_time";
pub const PP_GUARD_WORKFORCE_SOURCE_LEAVE: &str = "pp_guard_workforce_source_leave";
pub const PP_GUARD_WORKFORCE_SOURCE_OVERTIME: &str = "pp_guard_workforce_source_overtime";
pub const PP_GUARD_WORKFORCE_SOURCE_CONFIGURATION: &str = "pp_guard_workforce_source_configuration";
pub const PP_GUARD_WORKFORCE_ASSIGNMENT: &str = "pp_guard_workforce_assignment";
pub const PP_GUARD_EXPENSE_CLAIMANT_ACCESS: &str = "pp_guard_expense_claimant_access";
pub const PP_GUARD_EXPENSE_CATEGORY: &str = "pp_guard_expense_category";
pub const PP_GUARD_EXPENSE_PAYMENT_DRAFT_STATUS: &str = "pp_guard_expense_payment_draft_status";
pub const PP_GUARD_EXPENSE_OPEN_PERIOD: &str = "pp_guard_expense_open_period";
pub const PP_GUARD_EXPENSE_RECEIPT_V2: &str = "pp_guard_expense_receipt_v2";
pub const PP_GUARD_EXPENSE_RECEIPT_V1: &str = "pp_guard_expense_receipt_v1";
pub const PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY: &str = "pp_guard_expense_accounting_category";
pub const PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY_BOTH: &str =
    "pp_guard_expense_accounting_category_both";
pub const PP_GUARD_EXPENSE_JOURNAL_POSTED: &str = "pp_guard_expense_journal_posted";
pub const PP_GUARD_EXPENSE_CLAIM_SLIP_OWNER: &str = "pp_guard_expense_claim_slip_owner";
pub const PP_GUARD_EXPENSE_CLAIM_DRAFT_LINK: &str = "pp_guard_expense_claim_draft_link";
pub const PP_GUARD_EXPENSE_PARTY_SUPPLIER: &str = "pp_guard_expense_party_supplier";
pub const PP_GUARD_EXPENSE_PAYMENT_SLIP_OWNER: &str = "pp_guard_expense_payment_slip_owner";
pub const PP_GUARD_EXPENSE_PAYMENT_DRAFT_LINK: &str = "pp_guard_expense_payment_draft_link";
pub const PP_GUARD_PAYROLL_FILE_ASSIGNMENT: &str = "pp_guard_payroll_file_assignment";
pub const PP_GUARD_EXPENSE_AI_BUDGET: &str = "pp_guard_expense_ai_budget";
pub const PP_GUARD_EXPENSE_AI_QUOTA: &str = "pp_guard_expense_ai_quota";
pub const PP_GUARD_EXPENSE_AI_JOB_LEASE: &str = "pp_guard_expense_ai_job_lease";
pub const PP_GUARD_EXPENSE_ACCOUNTING_INDEPENDENT: &str = "pp_guard_expense_accounting_independent";
pub const PP_GUARD_EXPENSE_ACCOUNTING_AUTHORITY: &str = "pp_guard_expense_accounting_authority";
pub const PP_GUARD_EXEC_SHARE_RECIPIENT: &str = "pp_guard_exec_share_recipient";
pub const PP_GUARD_PEOPLE_MANAGER_OPTIONAL: &str = "pp_guard_people_manager_optional";
pub const PP_GUARD_HR_ENGAGEMENT_VERSION: &str = "pp_guard_hr_engagement_version";
pub const PP_GUARD_PEOPLE_EMAIL_UNIQUE: &str = "pp_guard_people_email_unique";
pub const PP_GUARD_PEOPLE_ACTIVE_VERSION: &str = "pp_guard_people_active_version";
pub const PP_GUARD_PEOPLE_VERSION: &str = "pp_guard_people_version";
pub const PP_GUARD_EXPENSE_APPROVAL_CHAIN: &str = "pp_guard_expense_approval_chain";
pub const PP_GUARD_EXPENSE_PREPARER_SEPARATION: &str = "pp_guard_expense_preparer_separation";
pub const PP_GUARD_EXPENSE_SEPARATION: &str = "pp_guard_expense_separation";
pub const PP_GUARD_EXPENSE_RECEIPT_POLICY: &str = "pp_guard_expense_receipt_policy";
pub const PP_GUARD_EXPENSE_ACCOUNT: &str = "pp_guard_expense_account";
pub const PP_GUARD_EXPENSE_EMPLOYEE_PAYEE: &str = "pp_guard_expense_employee_payee";
pub const PP_GUARD_EXPENSE_UNPAID_INVOICE: &str = "pp_guard_expense_unpaid_invoice";
pub const PP_GUARD_EXPENSE_AI_EXISTS: &str = "pp_guard_expense_ai_exists";
pub const PP_GUARD_EXPENSE_AI_EVIDENCE_V1: &str = "pp_guard_expense_ai_evidence_v1";
pub const PP_GUARD_EXPENSE_AI_EVIDENCE_V2_BOUND: &str = "pp_guard_expense_ai_evidence_v2_bound";
pub const PP_GUARD_EXPENSE_AI_EVIDENCE_V2_DRAFT: &str = "pp_guard_expense_ai_evidence_v2_draft";
pub const PP_GUARD_EXPENSE_PAYMENT_CANCEL_PARENT: &str = "pp_guard_expense_payment_cancel_parent";
pub const PP_GUARD_EXPENSE_PAYMENT_CANCEL_DRAFT: &str = "pp_guard_expense_payment_cancel_draft";
pub const PP_GUARD_EXPENSE_PAYMENT_CANCEL_NATIVE_SOURCE: &str =
    "pp_guard_expense_payment_cancel_native_source";
pub const PP_GUARD_EXPENSE_PAYMENT_CANCEL_TREASURY: &str =
    "pp_guard_expense_payment_cancel_treasury";
pub const PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_RUN: &str = "pp_guard_attachment_source_payroll_run";
pub const PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_ADVANCE: &str =
    "pp_guard_attachment_source_payroll_advance";
pub const PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_FINAL_PAY: &str =
    "pp_guard_attachment_source_payroll_final_pay";
pub const PP_GUARD_ATTACHMENT_SOURCE_EXPENSE_CLAIM: &str =
    "pp_guard_attachment_source_expense_claim";
pub const PP_GUARD_ATTACHMENT_SOURCE_EXPENSE_PAYMENT: &str =
    "pp_guard_attachment_source_expense_payment";
pub const PP_GUARD_COMMERCE_EXPENSE_CLAIMANT: &str = "pp_guard_commerce_expense_claimant";
pub const PP_GUARD_COMMERCE_EXPENSE_VERSION: &str = "pp_guard_commerce_expense_version";
pub const PP_GUARD_COMMERCE_EXPENSE_UNCLAIMED: &str = "pp_guard_commerce_expense_unclaimed";
pub const PP_GUARD_PAYROLL_DEDUCTION_SOURCE: &str = "pp_guard_payroll_deduction_source";

pub const PP_GUARD_LIFECYCLE_CASE_VERSION_CURRENT: &str = "pp_guard_lifecycle_case_version_current";
pub const PP_GUARD_LIFECYCLE_CASE_NOOP: &str = "pp_guard_lifecycle_case_noop";

pub const PP_GUARD_HIRE_EMAIL_RECONCILE: &str = "pp_guard_hire_email_reconcile";
pub const PP_GUARD_HIRE_PERSON_VERSION: &str = "pp_guard_hire_person_version";

pub const PP_GUARD_ADJUSTMENT_ORIGINAL_RUN: &str = "pp_guard_adjustment_original_run";
pub const PP_GUARD_ADJUSTMENT_ENGAGEMENT: &str = "pp_guard_adjustment_engagement";
pub const PP_GUARD_ADJUSTMENT_PRIOR_COUNT: &str = "pp_guard_adjustment_prior_count";

pub const PP_GUARD_ADJUSTMENT_RUN_VERSION: &str = "pp_guard_adjustment_run_version";
pub const PP_GUARD_ADJUSTMENT_REVISION: &str = "pp_guard_adjustment_revision";
pub const PP_GUARD_ADJUSTMENT_PERSON: &str = "pp_guard_adjustment_person";
pub const PP_GUARD_ADJUSTMENT_TIME_CLAIM: &str = "pp_guard_adjustment_time_claim";
pub const PP_GUARD_ADJUSTMENT_TIME_APPROVED: &str = "pp_guard_adjustment_time_approved";
pub const PP_GUARD_ADJUSTMENT_EDIT_VERSION: &str = "pp_guard_adjustment_edit_version";

pub const PP_GUARD_EVAL_ENGAGEMENT_VERSION: &str = "pp_guard_eval_engagement_version";
pub const PP_GUARD_EVAL_ENGAGEMENT_COMPANY_VERSION: &str =
    "pp_guard_eval_engagement_company_version";
pub const PP_GUARD_BASE_ATTACHMENT_ASSESSMENT_SCOPED: &str =
    "pp_guard_base_attachment_assessment_scoped";
pub const PP_GUARD_BASE_ATTACHMENT_ASSESSMENT_UNSCOPED: &str =
    "pp_guard_base_attachment_assessment_unscoped";
pub const PP_GUARD_BASE_ATTACHMENT_PERSON_SCOPED: &str = "pp_guard_base_attachment_person_scoped";
pub const PP_GUARD_BASE_ATTACHMENT_PERSON_UNSCOPED: &str =
    "pp_guard_base_attachment_person_unscoped";
pub const PP_GUARD_BASE_ATTACHMENT_LIFECYCLE_SCOPED: &str =
    "pp_guard_base_attachment_lifecycle_scoped";
pub const PP_GUARD_BASE_ATTACHMENT_LIFECYCLE_UNSCOPED: &str =
    "pp_guard_base_attachment_lifecycle_unscoped";
pub const PP_GUARD_BASE_ATTACHMENT_CLEARANCE_SCOPED: &str =
    "pp_guard_base_attachment_clearance_scoped";
pub const PP_GUARD_BASE_ATTACHMENT_CLEARANCE_UNSCOPED: &str =
    "pp_guard_base_attachment_clearance_unscoped";
pub const PP_GUARD_EVAL_ACTIVE_ENGAGEMENT: &str = "pp_guard_eval_active_engagement";
pub const PP_GUARD_EVAL_DEF_OPEN: &str = "pp_guard_eval_def_open";
pub const PP_GUARD_EVAL_ASSESSMENT_VERSION_STATUS: &str = "pp_guard_eval_assessment_version_status";
pub const PP_GUARD_EVAL_DEF_KIND_VERSION: &str = "pp_guard_eval_def_kind_version";
pub const PP_GUARD_EVAL_DRAFT_NOT_DRAFT: &str = "pp_guard_eval_draft_not_draft";
pub const PP_GUARD_EVAL_ASSESSMENT_CONFIRMED: &str = "pp_guard_eval_assessment_confirmed";
pub const PP_GUARD_EVAL_COMPENSATION_APPROVED: &str = "pp_guard_eval_compensation_approved";
pub const PP_GUARD_EVAL_DRAFT_VERSION: &str = "pp_guard_eval_draft_version";
pub const PP_GUARD_EVAL_COMPENSATION_DRAFT: &str = "pp_guard_eval_compensation_draft";
pub const PP_GUARD_EVAL_COMPENSATION_UNAPPROVED: &str = "pp_guard_eval_compensation_unapproved";
pub const PP_GUARD_PAYSLIP_ITEM_RECIPIENT: &str = "pp_guard_payslip_item_recipient";
pub const PP_GUARD_PAYSLIP_SOURCE_RUN: &str = "pp_guard_payslip_source_run";
pub const PP_GUARD_PAYSLIPS_NOT_ISSUED: &str = "pp_guard_payslips_not_issued";
pub const PP_GUARD_EVALUATION_AI_LEASE: &str = "pp_guard_evaluation_ai_lease";
pub const PP_GUARD_EXPENSE_AUTHORITY_SNAPSHOT: &str = "pp_guard_expense_authority_snapshot";
pub const PP_GUARD_LEAVE_STATE_VERSION: &str = "pp_guard_leave_state_version";

/// Native successor of the payroll-remittance posted-run guard.
pub const PP_GUARD_PAYROLL_RUN_POSTED: &str = "pp_guard_payroll_run_posted";

/// Native successor of the final-pay cancellation source guard.
pub const PP_GUARD_FINAL_PAY_CANCELLATION_SOURCE: &str = "pp_guard_final_pay_cancellation_source";

/// Native successors of the workforce attachment source guards.
pub const PP_GUARD_WORKFORCE_ATTACHMENT_LEAVE: &str = "pp_guard_workforce_attachment_leave";
pub const PP_GUARD_WORKFORCE_ATTACHMENT_OVERTIME: &str = "pp_guard_workforce_attachment_overtime";
pub const PP_GUARD_WORKFORCE_ATTACHMENT_TIME: &str = "pp_guard_workforce_attachment_time";
pub const PP_GUARD_ATTACHMENT_OWNER_LEAVE_REQUEST: &str = "pp_guard_attachment_owner_leave_request";
pub const PP_GUARD_ATTACHMENT_OWNER_EXPENSE_CLAIM: &str = "pp_guard_attachment_owner_expense_claim";
pub const PP_GUARD_ATTACHMENT_OWNER_EXPENSE_PAYMENT: &str =
    "pp_guard_attachment_owner_expense_payment";

const GUARDS: &[NativeGuardStatement] = &[
    NativeGuardStatement {
        kind: PP_GUARD_WORKFORCE_ATTACHMENT_LEAVE,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT r.company_id,r.branch_id,r.department_id,r.state state,jsonb_build_object('source',to_jsonb(r)-'version'-'updated_at'-'evidence_version','engagement',to_jsonb(e),'person',jsonb_build_object('id',p.id,'companyId',p.company_id,'userId',p.user_id,'status',p.status,'mergedIntoId',p.merged_into_id),'legacyEmployee',to_jsonb(legacy))::text image
 FROM leave_requests r LEFT JOIN employees legacy ON legacy.id=r.employee_id AND legacy.company_id=r.company_id
 LEFT JOIN hr_engagements e ON e.id=r.engagement_id AND e.company_id=r.company_id
 LEFT JOIN hr_people p ON p.id=COALESCE(r.person_id,e.person_id,legacy.person_id) AND p.company_id=r.company_id
 WHERE r.id=? AND r.company_id=? AND (r.engagement_id IS NULL OR e.id IS NOT NULL) AND (p.id IS NOT NULL OR legacy.id IS NOT NULL)) workforce_file WHERE image=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))"#,
        bind_count: 7,
    },
    NativeGuardStatement {
        kind: PP_GUARD_WORKFORCE_ATTACHMENT_OVERTIME,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT r.company_id,r.branch_id,r.department_id,r.state state,jsonb_build_object('source',to_jsonb(r)-'version'-'updated_at','engagement',to_jsonb(e),'person',jsonb_build_object('id',p.id,'companyId',p.company_id,'userId',p.user_id,'status',p.status,'mergedIntoId',p.merged_into_id))::text image
 FROM overtime_requests r 
 LEFT JOIN hr_engagements e ON e.id=r.engagement_id AND e.company_id=r.company_id
 LEFT JOIN hr_people p ON p.id=e.person_id AND p.company_id=r.company_id
 WHERE r.id=? AND r.company_id=? AND (r.engagement_id IS NULL OR e.id IS NOT NULL) AND e.id IS NOT NULL AND p.id IS NOT NULL) workforce_file WHERE image=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))"#,
        bind_count: 7,
    },
    NativeGuardStatement {
        kind: PP_GUARD_WORKFORCE_ATTACHMENT_TIME,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT r.company_id,e.branch_id,e.department_id,r.status state,jsonb_build_object('source',to_jsonb(r)-'version'-'updated_at','engagement',to_jsonb(e),'person',jsonb_build_object('id',p.id,'companyId',p.company_id,'userId',p.user_id,'status',p.status,'mergedIntoId',p.merged_into_id))::text image
 FROM hr_time_entries r 
 LEFT JOIN hr_engagements e ON e.id=r.engagement_id AND e.company_id=r.company_id
 LEFT JOIN hr_people p ON p.id=e.person_id AND p.company_id=r.company_id
 WHERE r.id=? AND r.company_id=? AND (r.engagement_id IS NULL OR e.id IS NOT NULL) AND e.id IS NOT NULL AND p.id IS NOT NULL) workforce_file WHERE image=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))"#,
        bind_count: 7,
    },
    NativeGuardStatement {
        kind: PP_GUARD_FINAL_PAY_CANCELLATION_SOURCE,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_final_pay_preparations p JOIN hr_payroll_runs r ON r.id=p.run_id AND r.company_id=p.company_id JOIN people_preparation_tasks t ON t.id=p.task_id AND t.company_id=p.company_id JOIN people_lifecycle_cases c ON c.id=p.case_id AND c.company_id=p.company_id WHERE p.id=? AND p.company_id=? AND to_jsonb(p)=?::jsonb AND to_jsonb(r)=?::jsonb AND to_jsonb(t)=?::jsonb AND to_jsonb(c)=?::jsonb)",
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PAYROLL_RUN_POSTED,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='posted' AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_CONTRACTOR_BATCH_UNIQUE,
        condition: "NOT EXISTS(SELECT 1 FROM hr_payment_batches WHERE company_id=? AND source_type='contractor' AND source_id=? AND status<>'cancelled' AND id<>?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BATCH_RETRY_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_payment_batches WHERE id=? AND company_id=? AND source_type='payroll' AND status='partially_settled' AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BATCH_RETRY_ITEMS,
        condition: "EXISTS(SELECT 1 FROM hr_payment_batch_items WHERE batch_id=? AND status='failed')",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BATCH_EXPORT_ITEM,
        condition: "EXISTS(SELECT 1 FROM hr_payment_batch_items b JOIN hr_payroll_items p ON p.run_id=? AND p.id=? WHERE b.id=? AND b.batch_id=? AND b.status=? AND b.reference=? AND b.person_id=? AND b.payee_name=? AND b.amount_minor=? AND b.currency=? AND p.status='posted' AND p.net_minor=? AND p.currency=? AND p.input_snapshot_json=?)",
        bind_count: 13,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BATCH_EXPORT_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_payment_batches WHERE id=? AND company_id=? AND status='approved' AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BATCH_EXPORT_ITEMS,
        condition: "(SELECT COUNT(*) FROM hr_payment_batch_items WHERE batch_id=? AND status=?)=?",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_POSTED_PAYROLL_SOURCE,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='posted')",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BATCH_PAYMENT_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_payment_batches WHERE id=? AND company_id=? AND version=? AND status=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_UNIQUE_CYCLE,
        condition: "NOT EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE company_id=? AND kind='cycle' AND id<>? AND (payload_json::jsonb->>'year')::integer=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_PERIOD_OVERLAP,
        condition: "NOT EXISTS(SELECT 1 FROM hr_evaluation_assessments WHERE engagement_id=? AND cycle_id=? AND period_start<=? AND period_end>=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_PERIOD_OVERLAP_UPDATE,
        condition: "NOT EXISTS(SELECT 1 FROM hr_evaluation_assessments WHERE engagement_id=? AND cycle_id=? AND id<>? AND period_start<=? AND period_end>=?)",
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_BASIS_VERSION,
        condition: "COALESCE((SELECT max(version) FROM hr_evaluation_pay_basis WHERE engagement_id=?),0)=?",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_BASIS_EFFECTIVE,
        condition: "(SELECT version FROM hr_evaluation_pay_basis WHERE engagement_id=? AND effective_from<=? ORDER BY effective_from DESC LIMIT 1)=?",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_POLICY_CONFIRMED,
        condition: "EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE id=? AND company_id=? AND version=? AND payload_json::jsonb->>'confirmed'='true')",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_PREVIOUS_WAGE,
        condition: "EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND version=? AND status='approved' AND effective_from<? AND (effective_to IS NULL OR effective_to>=?))",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_PROPOSED_SNAPSHOT,
        condition: "EXISTS(SELECT 1 FROM hr_compensation_revisions c JOIN hr_evaluation_compensation_drafts d ON d.compensation_id=c.id WHERE d.id=? AND c.base_amount_minor=(d.proposed_json::jsonb->>'base_amount_minor')::bigint AND c.hourly_rate_minor=(d.proposed_json::jsonb->>'hourly_rate_minor')::bigint AND c.daily_rate_minor=(d.proposed_json::jsonb->>'daily_rate_minor')::bigint AND c.standard_daily_hours=(d.proposed_json::jsonb->>'standard_daily_hours')::numeric AND c.expected_hours=(d.proposed_json::jsonb->>'expected_hours')::numeric AND c.effective_to IS NOT DISTINCT FROM (d.proposed_json::jsonb->>'effective_to') AND c.components_json=d.proposed_json::jsonb->>'components_json' AND c.currency=d.proposed_json::jsonb->>'currency' AND c.pay_frequency=d.proposed_json::jsonb->>'pay_frequency' AND c.effective_from=d.proposed_json::jsonb->>'effective_from')",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_NO_PUBLISHED_PAYROLL,
        condition: "NOT EXISTS(SELECT 1 FROM hr_payroll_items i JOIN hr_payroll_runs r ON r.id=i.run_id WHERE i.engagement_id=? AND r.period_end>=? AND r.status IN ('approved','posted'))",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_NO_OTHER_WAGE,
        condition: "NOT EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE engagement_id=? AND id NOT IN (?,?) AND status='approved' AND (effective_to IS NULL OR effective_to>=?))",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_EMPLOYEE_COUNT,
        condition: "(SELECT COUNT(*) FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=? AND e.pay_group_id=? AND e.currency=? AND e.worker_type='employee' AND e.status IN ('active','ended') AND p.status='active' AND p.merged_into_id IS NULL AND e.start_date<=? AND (e.end_date IS NULL OR e.end_date>=?) AND (?::text IS NULL OR e.id=?))=?",
        bind_count: 8,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_PEOPLE_ROW,
        condition: "EXISTS(SELECT 1 FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id WHERE e.id=? AND p.id=? AND p.company_id=? AND p.status='active' AND p.merged_into_id IS NULL AND p.version=? AND p.legal_name=? AND p.preferred_name IS NOT DISTINCT FROM ?)",
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_WAGE_ROW,
        condition: "EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND engagement_id=? AND version=? AND status IN ('active','approved') AND effective_from<=? AND (effective_to IS NULL OR effective_to>=?))",
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_TIME_COUNT,
        condition: "(SELECT COUNT(*) FROM hr_time_entries WHERE engagement_id=? AND work_date BETWEEN ? AND ? AND status='approved')=?",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_COST_COUNT,
        condition: "(SELECT COUNT(*) FROM hr_payroll_cost_assignments WHERE engagement_id=? AND company_id=? AND status='active' AND effective_from<=? AND (effective_to IS NULL OR effective_to>=?))=?",
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_COST_ROW,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_cost_assignments WHERE id=? AND engagement_id=? AND company_id=? AND status='active' AND evidence_status='verified' AND version=? AND effective_from=? AND effective_to IS NOT DISTINCT FROM ? AND branch_id IS NOT DISTINCT FROM ? AND department_id IS NOT DISTINCT FROM ?)",
        bind_count: 8,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_HANDOFF_COUNT,
        condition: "(SELECT COUNT(*) FROM overtime_payroll_handoffs WHERE engagement_id=? AND work_date BETWEEN ? AND ?)=?",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_HANDOFF_ROW,
        condition: "EXISTS(SELECT 1 FROM overtime_payroll_handoffs WHERE id=? AND engagement_id=? AND request_version=? AND minutes=? AND work_date=?)",
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_ADVANCE_COUNT,
        condition: "(SELECT COUNT(*) FROM hr_payroll_advance_repayments r JOIN hr_payroll_advances a ON a.id=r.advance_id WHERE r.company_id=? AND a.engagement_id=? AND a.status='approved' AND r.status IN ('open','reserved') AND r.due_period_start<=? AND r.due_period_end>=? AND (r.payroll_run_id IS NULL OR r.payroll_run_id=?))=?",
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: PP_GUARD_COST_ASSIGNMENT_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_cost_assignments a JOIN hr_engagements e ON e.id=a.engagement_id AND e.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND a.status='active' AND a.evidence_status='legacy_unverified' AND a.source='migration' AND a.version=? AND a.branch_id IS NOT DISTINCT FROM e.branch_id AND a.department_id IS NOT DISTINCT FROM e.department_id AND NOT EXISTS(SELECT 1 FROM staff_organization_history h WHERE h.engagement_id=a.engagement_id AND h.company_id=a.company_id))",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ENGAGEMENT_VERSION_CURRENCY,
        condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND currency=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PAY_GROUP_CURRENCY,
        condition: "EXISTS(SELECT 1 FROM hr_pay_groups WHERE id=? AND company_id=? AND currency=? AND status='active')",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PAYROLL_RUN_DUPLICATE_PERIOD,
        condition: "NOT EXISTS(SELECT 1 FROM hr_payroll_runs WHERE company_id=? AND pay_group_id=? AND mode!='final_pay' AND adjustment_of_run_id IS NULL AND status!='cancelled' AND period_start<=? AND period_end>=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PREP_TASK_VERSION,
        condition: "EXISTS(SELECT 1 FROM people_preparation_tasks WHERE id=? AND company_id=? AND version=? AND status='pending' AND clearance_type='payroll' AND assignee_id=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ENGAGEMENT_PAY_GROUP,
        condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND pay_group_id=? AND currency=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_FINAL_PAY_UNIQUE,
        condition: "NOT EXISTS(SELECT 1 FROM hr_payroll_final_pay_preparations WHERE task_id=? AND status!='cancelled')",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ENGAGEMENT_VERSION_SCOPED,
        condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND version=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))",
        bind_count: 7,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ACTIVE_ENGAGEMENT,
        condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND status='active')",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EDITABLE_TIME_ENTRY,
        condition: "EXISTS(SELECT 1 FROM hr_time_entries WHERE id=? AND version=? AND status IN ('draft','submitted','rejected') AND submitted_by=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_REVIEWABLE_TIME_ENTRY,
        condition: "EXISTS(SELECT 1 FROM hr_time_entries t JOIN hr_engagements e ON e.id=t.engagement_id JOIN hr_people p ON p.id=e.person_id WHERE t.id=? AND t.company_id=? AND t.version=? AND t.status='submitted' AND t.submitted_by!=? AND (p.user_id IS NULL OR p.user_id!=?) AND (?::text IS NULL OR e.branch_id=?) AND (?::text IS NULL OR e.department_id=?))",
        bind_count: 9,
    },
    NativeGuardStatement {
        kind: PP_GUARD_RUN_EVIDENCE_APPROVED,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='approved' AND version=? AND input_digest IS NOT NULL)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_RUN_MAPPING,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_account_mappings WHERE id=? AND company_id=? AND pay_group_id=(SELECT pay_group_id FROM hr_payroll_runs WHERE id=?) AND status='approved' AND version=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_RUN_ITEMS_SETTLED,
        condition: "NOT EXISTS(SELECT 1 FROM hr_payroll_items WHERE run_id=? AND status NOT IN ('calculated','approved','posted'))",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_POSTING_UNIQUE,
        condition: "NOT EXISTS(SELECT 1 FROM hr_payroll_postings WHERE run_id=?)",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_APPROVED_RUN_EVIDENCE,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='approved' AND version=? AND revision=? AND input_digest=?)",
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: PP_GUARD_CORRECTION_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_corrections WHERE id=? AND company_id=? AND status='pending' AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_RUN_EVIDENCE_REVISION,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND revision=? AND input_digest=? AND status IN ('preview','in_review','approved'))",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_POSTED_PAYROLL_RUN,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='posted')",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_ENGAGEMENT_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=?)",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_ENGAGEMENT_COMPANY_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_ACTIVE_ENGAGEMENT,
        condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND status='active')",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_DEF_OPEN,
        condition: "EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE id=? AND version=? AND payload_json::jsonb->>'status'='open')",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_ASSESSMENT_VERSION_STATUS,
        condition: "EXISTS(SELECT 1 FROM hr_evaluation_assessments WHERE id=? AND version=? AND status=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_DEF_KIND_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_evaluation_definitions WHERE id=? AND company_id=? AND kind=? AND version=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_DRAFT_NOT_DRAFT,
        condition: "NOT EXISTS(SELECT 1 FROM hr_evaluation_compensation_drafts WHERE assessment_id=? AND status='draft')",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_ASSESSMENT_CONFIRMED,
        condition: "EXISTS(SELECT 1 FROM hr_evaluation_assessments WHERE id=? AND version=? AND status='confirmed')",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_COMPENSATION_APPROVED,
        condition: "EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND version=? AND status='approved')",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_DRAFT_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_evaluation_compensation_drafts WHERE id=? AND version=? AND status='draft')",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_COMPENSATION_DRAFT,
        condition: "EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND version=? AND status='draft')",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVAL_COMPENSATION_UNAPPROVED,
        condition: "EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND status='draft')",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADJUSTMENT_TIME_APPROVED,
        condition: "EXISTS(SELECT 1 FROM hr_time_entries WHERE id=? AND company_id=? AND engagement_id=? AND status='approved' AND version=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADJUSTMENT_EDIT_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND version=? AND status IN ('draft','calculating','failed','preview') AND submitted_by IS NULL)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADJUSTMENT_RUN_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND version=? AND status IN ('draft','calculating','preview','failed') AND (submitted_by IS NULL OR status='calculating' AND approved_by IS NULL))",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADJUSTMENT_REVISION,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_adjustments WHERE run_id=? AND company_id=? AND source_revision=? AND source_digest=? AND active)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADJUSTMENT_PERSON,
        condition: "EXISTS(SELECT 1 FROM hr_people WHERE id=? AND company_id=? AND version=? AND status='active' AND merged_into_id IS NULL)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADJUSTMENT_TIME_CLAIM,
        condition: "EXISTS(SELECT 1 FROM hr_time_entries t JOIN hr_payroll_adjustment_time_claims c ON c.time_entry_id=t.id WHERE t.id=? AND t.version=? AND t.status='approved' AND c.run_id=? AND c.source_revision=? AND c.active)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADJUSTMENT_ORIGINAL_RUN,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='posted' AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADJUSTMENT_ENGAGEMENT,
        condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND version=? AND status IN ('active','ended'))",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADJUSTMENT_PRIOR_COUNT,
        condition: "(SELECT COUNT(*) FROM hr_payroll_adjustments a JOIN hr_payroll_runs r ON r.id=a.run_id WHERE a.original_item_id=? AND r.status='posted' AND r.id<>?)=?",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_LIFECYCLE_POSITION_PACKAGE,
        condition: "EXISTS(SELECT 1 FROM people_position_packages WHERE company_id=? AND position_id=? AND package_id=? AND revision=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_LIFECYCLE_LEGACY_CASE,
        condition: "EXISTS(SELECT 1 FROM people_lifecycle_cases WHERE id=? AND company_id=? AND person_id=? AND workflow='legacy' AND kind IN ('onboarding','transfer') AND version=? AND status IN ('waiting_it','pending_review','scheduled') AND (status!='scheduled' OR effective_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_LIFECYCLE_OPEN_CASE,
        condition: "EXISTS(SELECT 1 FROM people_lifecycle_cases WHERE id=? AND company_id=? AND version=? AND status NOT IN ('completed','cancelled') AND (status!='scheduled' OR effective_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ENGAGEMENT_ACTIVE_FOR_PERSON,
        condition: "NOT EXISTS(SELECT 1 FROM hr_engagements WHERE company_id=? AND person_id=? AND status!='ended')",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_LIFECYCLE_SETTINGS_VERSION,
        condition: "COALESCE((SELECT version FROM people_lifecycle_settings WHERE company_id=?),0)=?",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_POSTED_PAYROLL_ITEM,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_items WHERE id=? AND run_id=? AND status='posted' AND net_minor=? AND input_snapshot_json=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_COUNTRY_PACK_STATUS,
        condition: "EXISTS(SELECT 1 FROM hr_country_packs WHERE id=? AND status=? AND record_version=? AND source_digest=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_COUNTRY_PACK_ACTIVE,
        condition: "EXISTS(SELECT 1 FROM hr_country_packs WHERE id=? AND status='active' AND record_version=? AND source_digest=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADVANCE_ENGAGEMENT,
        condition: "EXISTS(SELECT 1 FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.id=? AND e.company_id=? AND e.currency=? AND e.status IN ('active','suspended') AND p.status='active')",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADVANCE_NO_PENDING,
        condition: "NOT EXISTS(SELECT 1 FROM hr_payroll_advances WHERE engagement_id=? AND status='pending')",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ADVANCE_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_advances WHERE id=? AND company_id=? AND status='pending' AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PAY_GROUP_NULL_OR_ACTIVE,
        condition: "?::text IS NULL OR EXISTS(SELECT 1 FROM hr_pay_groups p JOIN hr_engagements e ON e.id=? WHERE p.id=? AND p.company_id=e.company_id AND p.currency=e.currency AND p.status='active')",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ENGAGEMENT_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND version=? AND status=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_COMPENSATION_REVISION_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND version=? AND status=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_COMPENSATION_OVERLAP,
        condition: "NOT EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE engagement_id=? AND id!=? AND status IN ('active','approved') AND effective_from<=COALESCE(?,'9999-12-31') AND COALESCE(effective_to,'9999-12-31')>=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_DRAFT_REJECTED,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('draft','rejected'))",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_RECOVERY_FIRST_PERIOD,
        condition: "NOT EXISTS(SELECT 1 FROM hr_payroll_runs WHERE company_id=? AND pay_group_id=? AND adjustment_of_run_id IS NULL AND status='posted' AND period_start<=? AND period_end>=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_INDEPENDENT_CLAIMANT,
        condition: "EXISTS(SELECT 1 FROM finance_expenses x JOIN hr_people p ON p.id=x.employee_id WHERE x.id=? AND p.user_id IS DISTINCT FROM ?)",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_REQUIRED_INPUTS,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND length(business_purpose)>=5 AND length(receipt_reference)>=2)",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_UNCLAIMED,
        condition: "NOT EXISTS(SELECT 1 FROM hr_payment_batches WHERE source_type='expense' AND source_id=? AND status!='cancelled')",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_THAI_ENGAGEMENT_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND version=? AND currency='THB' AND worker_type='employee')",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_THAI_PROFILE_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND status=? AND version=?) OR EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND status IN ('approved','superseded') AND version=?+1 AND approved_by=?)",
        bind_count: 8,
    },
    NativeGuardStatement {
        kind: PP_GUARD_THAI_PROFILE_OVERLAP,
        condition: "NOT EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE engagement_id=? AND company_id=? AND tax_year=? AND status='approved' AND effective_from<=? AND effective_to>=? AND id<>?)",
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: PP_GUARD_THAI_PACK_EFFECTIVE,
        condition: "EXISTS(SELECT 1 FROM hr_country_packs WHERE id=? AND status='active' AND record_version=? AND source_digest=? AND rules_json=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_THAI_PROFILE_APPROVED,
        condition: "EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND engagement_id=? AND status='approved' AND version=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_THAI_RETAINED_YTD_COUNT,
        condition: "(SELECT COUNT(*) FROM hr_payroll_items i JOIN hr_payroll_runs r ON r.id=i.run_id WHERE r.company_id=? AND i.engagement_id=? AND r.status='posted' AND r.currency='THB' AND r.pay_date>? AND r.pay_date<=? AND r.id<>? AND r.pay_date>=?)=?",
        bind_count: 7,
    },
    NativeGuardStatement {
        kind: PP_GUARD_THAI_RETAINED_YTD_ITEM,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_items i JOIN hr_payroll_runs r ON r.id=i.run_id WHERE i.id=? AND i.run_id=? AND r.version=? AND r.status='posted' AND r.input_digest=? AND i.result_json=?)",
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: PP_GUARD_RECOVERY_SOURCE_BOUND,
        condition: "?+(SELECT COALESCE(SUM(amount_minor),0) FROM hr_payroll_recoveries WHERE original_item_id=? AND status NOT IN ('declined','rejected','cancelled'))<=(SELECT net_minor FROM hr_payroll_items WHERE id=? AND status='posted')",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_RECOVERY_OWN_CONSENT,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=? AND company_id=? AND version=? AND status='consent_pending' AND employee_user_id=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_RECOVERY_RECOGNITION_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=? AND company_id=? AND version=? AND status='approved' AND consent_sha256=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_REVIEW_VERSION,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('in_review'))",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_APPROVED_VERSION,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('approved'))",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_POSTED_VERSION,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('posted'))",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_CANCEL_VERSION,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('draft','rejected','in_review'))",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_ACCOUNTING_VERSION,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND workflow_stage='accounts_review' AND cancelled_at IS NULL)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION,
        condition: "EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND version=? AND status='draft')",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION,
        condition: "EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND company_id=? AND version=? AND status='draft')",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='posted' AND workflow_stage='payment')",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_GL_RETURN_VERSION,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='approved' AND workflow_stage='gl_posting' AND journal_id IS NULL)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_ACCOUNTING_APPROVAL_VERSION,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='in_review' AND workflow_stage='accounts_approval' AND cancelled_at IS NULL)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_DECISION_VERSION,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='in_review' AND cancelled_at IS NULL)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_RECOVERY_REVIEW_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=? AND company_id=? AND version=? AND status=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_RECOVERY_CURRENT_MAPPING,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_account_mappings WHERE id=? AND company_id=? AND version=? AND status='approved')",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_PAY_GROUP_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_pay_groups WHERE id=? AND company_id=? AND status='active' AND overtime_multiplier_bps=? AND proration_method=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_ENGAGEMENT_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND pay_group_id=? AND currency=? AND worker_type='employee' AND version=? AND status IN ('active','ended'))",
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_TIME_ENTRY_ROW,
        condition: "EXISTS(SELECT 1 FROM hr_time_entries WHERE id=? AND engagement_id=? AND version=? AND status='approved' AND work_date=? AND regular_hours=? AND overtime_hours=? AND cost_assignment_id IS NOT DISTINCT FROM ? AND cost_branch_id IS NOT DISTINCT FROM ? AND cost_department_id IS NOT DISTINCT FROM ?)",
        bind_count: 9,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_ADVANCE_REPAYMENT,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_advance_repayments WHERE id=? AND version=? AND status IN ('open','reserved'))",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_READINESS_RUN_PREVIEW,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='preview' AND version=? AND input_digest=?)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ORG_AUTHORITY_HOLDER,
        condition: "EXISTS(SELECT 1 FROM authority_seats s JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.scope_id=? AND s.kind=? AND iam_same_person(p.user_id,?,s.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND p.status='active' AND p.merged_into_id IS NULL)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ORG_HR_APPOINTMENT_USER,
        condition: "EXISTS(\n      SELECT 1 FROM (SELECT \"company_id\",\"kind\",\"scope_id\",\"version\",\"position_id\",\"person_id\",\"effective_at\" FROM authority_seats) s JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL\n      JOIN (SELECT \"id\", \"person_id\", \"company_id\", \"branch_id\", \"department_id\", \"worker_type\", \"employment_type\", \"status\", \"start_date\", \"end_date\", \"manager_person_id\", \"job_title\", \"currency\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"pay_group_id\", \"level_id\", \"position_id\", \"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active'\n      WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(p.user_id,?,s.company_id))",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ORG_ACTIVE_LEVEL_ENGAGEMENT,
        condition: "NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e LEFT JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id WHERE e.id=? AND e.status='active' AND (l.id IS NULL OR l.active!=1))",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ORG_PERSON_ACTIVE_LEVEL,
        condition: "NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e LEFT JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id WHERE e.person_id=? AND e.status!='ended' AND (e.level_id IS NULL OR l.active IS DISTINCT FROM 1))",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ORG_FLOW_PUBLISHER,
        condition: "EXISTS(SELECT 1 FROM authority_seats s JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind=? AND s.scope_id=? AND iam_same_person(p.user_id,?,s.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ORG_ENGAGEMENT_LEVEL_ACTIVE,
        condition: "EXISTS(SELECT 1 FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id WHERE e.id=? AND l.active=1)",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ORG_HR_SEAT_PERSON,
        condition: "EXISTS(SELECT 1 FROM authority_seats seat JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) person ON person.id=seat.person_id AND person.company_id=seat.company_id WHERE seat.company_id=? AND seat.kind='hr' AND seat.scope_id=seat.company_id AND seat.person_id=? AND iam_same_person(person.user_id,?,person.company_id) AND person.status='active' AND seat.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_STAGE,
        condition: r#"EXISTS(SELECT 1 FROM finance_expenses x WHERE id=? AND company_id=? AND workflow_stage='payment' AND status='posted' AND cancelled_at IS NULL AND (branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=x.branch_id AND company_id=x.company_id AND status='active')) AND (department_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=x.department_id AND company_id=x.company_id AND status='active')))"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_TREASURY,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignments WHERE id=? AND company_id=? AND iam_role_allows(role,company_id,'expense.pay') AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?) OR (scope_kind='department' AND scope_node_id=?)))"#,
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_INDEPENDENT,
        condition: r#"EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND claimant_user_id!=? AND created_by!=? AND prepared_by!=? AND COALESCE(erpx_json_extract(accounting_json,'$.preparedBy'),'')!=?) AND NOT EXISTS(SELECT 1 FROM (SELECT "id","record_type","record_id","company_id","cycle" FROM approval_instances) i JOIN (SELECT "instance_id","approver_user_id","state" FROM approval_steps) s ON s.instance_id=i.id WHERE i.record_type='expense' AND i.record_id=? AND i.company_id=? AND s.state='approved' AND s.approver_user_id=? AND i.cycle=(SELECT MAX(cycle) FROM (SELECT "id","record_type","record_id","company_id","cycle" FROM approval_instances) approval_instances WHERE record_type='expense' AND record_id=?))"#,
        bind_count: 9,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_SLIP_EXISTS_V2,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) a JOIN (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) l ON l.attachment_id=a.id JOIN (SELECT "id","company_id","branch_id","department_id","target_type","target_id","component_kind","component_ref","purpose_key","expected_target_version","policy_version","classification","audience_json","retention_policy_key","retention_policy_version","retain_until","destruction_mode","required_count","max_files","state","created_by","created_at","updated_at","bound_at","bound_command_id" FROM attachment_sets) s ON s.id=l.set_id
        WHERE a.owner_type='expense_payment' AND a.owner_id=?
          AND a.media_type IN ('image/jpeg','image/png','image/webp','application/pdf')
          AND a.revoked_at IS NULL AND a.source_state='available' AND l.state='bound'
          AND s.target_type='expense_payment' AND s.target_id=a.owner_id)"#,
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_SLIP_EXISTS_V1,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) attachments WHERE owner_type='expense_payment' AND owner_id=? AND media_type IN ('image/jpeg','image/png','image/webp','application/pdf') AND revoked_at IS NULL)"#,
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V2_BOUND,
        condition: r#"NOT EXISTS(SELECT 1 FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) current
              JOIN (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) current_link ON current_link.attachment_id=current.id AND current_link.state='bound'
              JOIN (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) used ON used.checksum_sha256=current.checksum_sha256 AND used.owner_type='expense_payment' AND used.revoked_at IS NULL AND used.source_state='available'
              JOIN (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) used_link ON used_link.attachment_id=used.id AND used_link.state='bound'
              JOIN expense_payment_drafts d ON d.id=used.owner_id AND d.company_id=? AND d.status='confirmed'
              WHERE current.owner_type='expense_payment' AND current.owner_id=? AND current.revoked_at IS NULL AND current.source_state='available')"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V2_DRAFT,
        condition: r#"NOT EXISTS(SELECT 1 FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) current
              JOIN (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) current_link ON current_link.attachment_id=current.id AND current_link.state IN ('draft','bound')
              JOIN (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) used ON used.checksum_sha256=current.checksum_sha256 AND used.owner_type='expense_payment' AND used.revoked_at IS NULL AND used.source_state='available'
              JOIN (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) used_link ON used_link.attachment_id=used.id AND used_link.state='bound'
              JOIN expense_payment_drafts d ON d.id=used.owner_id AND d.company_id=? AND d.status='confirmed'
              WHERE current.owner_type='expense_payment' AND current.owner_id=? AND current.revoked_at IS NULL AND current.source_state='available')"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_UNIQUE_V1,
        condition: r#"NOT EXISTS(SELECT 1 FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) current JOIN (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) used ON used.checksum_sha256=current.checksum_sha256 AND used.owner_type='expense_payment' AND used.revoked_at IS NULL JOIN expense_payment_drafts d ON d.id=used.owner_id AND d.company_id=? AND d.status='confirmed' WHERE current.owner_type='expense_payment' AND current.owner_id=? AND current.revoked_at IS NULL)"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_WORKFORCE_SOURCE_TIME,
        condition: r#"(SELECT jsonb_build_object('source',to_jsonb(r),'engagement',to_jsonb(e),'person',jsonb_build_object('id',p.id,'companyId',p.company_id,'userId',p.user_id,'status',p.status,'version',p.version,'mergedIntoId',p.merged_into_id))::text image FROM hr_time_entries r LEFT JOIN hr_engagements e ON e.id=r.engagement_id AND e.company_id=r.company_id LEFT JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE r.id=? AND r.company_id=?)=?"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_WORKFORCE_SOURCE_LEAVE,
        condition: r#"(SELECT jsonb_build_object('source',to_jsonb(r),'engagement',to_jsonb(e),'person',jsonb_build_object('id',p.id,'companyId',p.company_id,'userId',p.user_id,'status',p.status,'version',p.version,'mergedIntoId',p.merged_into_id))::text image FROM leave_requests r LEFT JOIN hr_engagements e ON e.id=r.engagement_id AND e.company_id=r.company_id LEFT JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE r.id=? AND r.company_id=?)=?"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_WORKFORCE_SOURCE_OVERTIME,
        condition: r#"(SELECT jsonb_build_object('source',to_jsonb(r),'engagement',to_jsonb(e),'person',jsonb_build_object('id',p.id,'companyId',p.company_id,'userId',p.user_id,'status',p.status,'version',p.version,'mergedIntoId',p.merged_into_id))::text image FROM overtime_requests r LEFT JOIN hr_engagements e ON e.id=r.engagement_id AND e.company_id=r.company_id LEFT JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE r.id=? AND r.company_id=?)=?"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_WORKFORCE_SOURCE_CONFIGURATION,
        condition: r#"(SELECT jsonb_build_object('engagements',(SELECT jsonb_agg(jsonb_build_object('id',e.id,'personId',e.person_id,'companyId',e.company_id,'branchId',e.branch_id,'departmentId',e.department_id,'workerType',e.worker_type,'status',e.status,'startDate',e.start_date,'endDate',e.end_date,'version',e.version,'topLevel',e.self_service_top_level) ORDER BY e.id) FROM hr_engagements e WHERE e.company_id=scope.company_id),'assignments',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM leave_policy_assignments a WHERE a.company_id=scope.company_id),'policies',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM leave_policy_versions p WHERE p.company_id=scope.company_id),'rules',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.policy_version_id,r.leave_type_id) FROM leave_policy_rules r JOIN leave_policy_versions p ON p.id=r.policy_version_id WHERE p.company_id=scope.company_id),'types',(SELECT jsonb_agg(to_jsonb(t) ORDER BY t.id) FROM leave_types t WHERE t.company_id=scope.company_id),'calendars',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM leave_holiday_calendars c WHERE c.company_id=scope.company_id),'holidays',(SELECT jsonb_agg(to_jsonb(h) ORDER BY h.id) FROM leave_holidays h JOIN leave_holiday_calendars c ON c.id=h.calendar_id WHERE c.company_id=scope.company_id),'eligibility',(SELECT jsonb_agg(to_jsonb(o) ORDER BY o.engagement_id) FROM overtime_eligibility o WHERE o.company_id=scope.company_id))::text image FROM (SELECT ?::text company_id) scope)=?"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_WORKFORCE_ASSIGNMENT,
        condition: r#"EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.user_id=? AND a.role=? AND a.company_id=? AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=a.role AND role.company_id IN ('*',a.company_id) AND role.status='active'))"#,
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_CLAIMANT_ACCESS,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignments WHERE user_id=? AND company_id=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>?)"#,
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_CATEGORY,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) a JOIN (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) s ON s.chart_id=a.chart_id AND s.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND a.category='expense' AND a.status='active' AND (?::text IS NULL OR (a.currency=? AND s.currency=?)))"#,
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_DRAFT_STATUS,
        condition: r#"EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND version=? AND status='draft')"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_OPEN_PERIOD,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","start_date","end_date","state","close_version","closed_by","closed_at","created_at","close_started_by","reconciliation_hash" FROM finance_periods) finance_periods WHERE id=? AND company_id=? AND state='open' AND start_date<=? AND end_date>=?)"#,
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_RECEIPT_V2,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) a JOIN (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) l ON l.attachment_id=a.id JOIN (SELECT "id","company_id","branch_id","department_id","target_type","target_id","component_kind","component_ref","purpose_key","expected_target_version","policy_version","classification","audience_json","retention_policy_key","retention_policy_version","retain_until","destruction_mode","required_count","max_files","state","created_by","created_at","updated_at","bound_at","bound_command_id" FROM attachment_sets) s ON s.id=l.set_id WHERE a.owner_type='expense_claim' AND a.owner_id=? AND a.revoked_at IS NULL AND a.source_state='available' AND l.state='bound' AND s.target_type='expense_claim' AND s.target_id=a.owner_id)"#,
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_RECEIPT_V1,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) attachments WHERE owner_type='expense_claim' AND owner_id=? AND revoked_at IS NULL)"#,
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY_BOTH,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) a JOIN (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) s ON s.chart_id=a.chart_id AND s.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND a.category='expense' AND a.status='active' AND a.currency=? AND s.currency=?)"#,
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) a JOIN (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) s ON s.chart_id=a.chart_id AND s.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND a.status='active' AND a.category='expense' AND a.currency=?)"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_JOURNAL_POSTED,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) finance_journals WHERE id=? AND status='posted' AND version=?)"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_CLAIM_SLIP_OWNER,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) attachments WHERE id=? AND owner_id=? AND owner_type='expense_claim' AND revoked_at IS NULL)"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_CLAIM_DRAFT_LINK,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) attachment_links WHERE id=? AND state='draft')"#,
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PARTY_SUPPLIER,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) finance_parties WHERE id=? AND company_id=? AND kind='supplier' AND status='active' AND currency=?)"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_SLIP_OWNER,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) attachments WHERE id=? AND owner_type='expense_payment' AND owner_id=? AND revoked_at IS NULL)"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_DRAFT_LINK,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) attachment_links WHERE id=? AND state='draft')"#,
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PAYROLL_FILE_ASSIGNMENT,
        condition: r#"EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND user_id=? AND role=? AND valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND revoked_at IS NULL AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?))"#,
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_AI_BUDGET,
        condition: r#"(SELECT count(*) FROM (SELECT company_id,business_date FROM (SELECT "id","proposal_id","company_id","actor_id","month","business_date","state","input_tokens","output_tokens","lease_until","created_at" FROM finance_ai_usage) finance_ai_usage UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE ?,'YYYY-MM-DD') FROM expense_ai_proposals WHERE finance_policy_version IS NOT NULL) calls WHERE company_id=? AND business_date=?)<? AND (SELECT count(*) FROM (SELECT company_id,month FROM (SELECT "id","proposal_id","company_id","actor_id","month","business_date","state","input_tokens","output_tokens","lease_until","created_at" FROM finance_ai_usage) finance_ai_usage UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') FROM expense_ai_proposals WHERE finance_policy_version IS NOT NULL) calls WHERE company_id=? AND month=?)<?"#,
        bind_count: 7,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_AI_QUOTA,
        condition: r#"(SELECT COUNT(*) FROM (SELECT "id","company_id","actor_id","month","state","input_tokens","output_tokens","lease_until","created_at" FROM social_ai_usage) social_ai_usage WHERE company_id=? AND month=?)+(SELECT COUNT(*) FROM (SELECT company_id,month FROM expense_ai_usage UNION ALL SELECT company_id,month FROM (SELECT "id","company_id","actor_id","month","state","lease_until","input_tokens","output_tokens","created_at" FROM request_ai_usage) request_ai_usage UNION ALL SELECT company_id,month FROM (SELECT "id","proposal_id","company_id","actor_id","month","business_date","state","input_tokens","output_tokens","lease_until","created_at" FROM finance_ai_usage) finance_ai_usage UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM (SELECT "id","company_id","user_id","assignment_id","scope_key","conversation_key","question","paths_json","sources_json","answer_json","state","error","created_at","updated_at","english_answer_json","private_session_id" FROM ai_workspace_turns) ai_workspace_turns UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM (SELECT "id","report_id","company_id","user_id","assignment_id","scope_key","question","input_json","actor_json","provider_json","state","proposal_json","error","lease_token","lease_until","attempts","created_at","updated_at" FROM executive_generation_jobs) executive_generation_jobs) WHERE company_id=? AND month=?)<COALESCE((SELECT ai_monthly_limit FROM (SELECT "company_id","member_limit","branch_limit","ai_monthly_limit","storage_bytes","created_at" FROM beta_policy) beta_policy WHERE company_id=?),100) AND (SELECT COUNT(*) FROM expense_ai_usage WHERE company_id=? AND state='reserved' AND lease_until>?)<2 AND (SELECT COUNT(*) FROM expense_ai_usage WHERE actor_id=? AND created_at>?)<6"#,
        bind_count: 9,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_AI_JOB_LEASE,
        condition: r#"EXISTS(SELECT 1 FROM expense_ai_proposals WHERE id=? AND state='running' AND lease_token=?)"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_ACCOUNTING_INDEPENDENT,
        condition: r#"EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND claimant_user_id!=? AND created_by!=? AND prepared_by!=?) AND NOT EXISTS(SELECT 1 FROM (SELECT "id","instance_id","ordinal","approver_user_id","authority","state","approver_pool_json","required_role","stage","route_snapshot_json" FROM approval_steps) approval_steps WHERE instance_id=? AND state='approved' AND approver_user_id=?)"#,
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_ACCOUNTING_AUTHORITY,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignments WHERE company_id=? AND id=? AND iam_role_allows(role,company_id,'expense.prepare') AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?) OR (scope_kind='department' AND scope_node_id=?)))"#,
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXEC_SHARE_RECIPIENT,
        condition: r#"iam_principal_active(?,?,?) AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL AND valid_from<=? AND valid_until>? AND iam_assignment_active(id,?))"#,
        bind_count: 8,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PEOPLE_MANAGER_OPTIONAL,
        condition: r#"?::text IS NULL OR EXISTS(SELECT 1 FROM hr_people WHERE id=? AND company_id=? AND status='active' AND merged_into_id IS NULL)"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_HR_ENGAGEMENT_VERSION,
        condition: r#"EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=?)"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PEOPLE_EMAIL_UNIQUE,
        condition: r#"NOT EXISTS(SELECT 1 FROM hr_people WHERE company_id=? AND lower(email)=? AND id!=? AND merged_into_id IS NULL)"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PEOPLE_ACTIVE_VERSION,
        condition: r#"EXISTS(SELECT 1 FROM hr_people WHERE id=? AND version=? AND status!='archived')"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PEOPLE_VERSION,
        condition: r#"EXISTS(SELECT 1 FROM hr_people WHERE id=? AND version=?)"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_APPROVAL_CHAIN,
        condition: r#"EXISTS(WITH RECURSIVE chain AS (
      SELECT e.manager_person_id,l.level_number selected_level,ARRAY[e.person_id] seen,0 depth
      FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
      WHERE e.company_id=? AND e.status='active' AND iam_same_person(p.user_id,?,e.company_id)
      UNION ALL SELECT e.manager_person_id,c.selected_level,c.seen||e.person_id,c.depth+1
      FROM chain c JOIN hr_engagements e ON e.person_id=c.manager_person_id AND e.company_id=? AND e.status='active'
      WHERE NOT e.person_id=ANY(c.seen) AND c.depth<100)
      SELECT 1 FROM chain c JOIN hr_people p ON p.id=c.manager_person_id AND p.company_id=? JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
      WHERE iam_same_person(p.user_id,?,p.company_id) AND l.level_number<c.selected_level)"#,
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PREPARER_SEPARATION,
        condition: r#"EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND (prepared_by IS NULL OR NOT iam_same_person(prepared_by,?,company_id)) AND NOT iam_same_person(created_by,?,company_id))"#,
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_SEPARATION,
        condition: r#"EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND NOT iam_same_person(claimant_user_id,?,company_id) AND NOT iam_same_person(prepared_by,?,company_id)) AND NOT EXISTS(SELECT 1 FROM (SELECT "id","instance_id","ordinal","approver_user_id","authority","state","approver_pool_json","required_role","stage","route_snapshot_json" FROM approval_steps) approval_steps WHERE instance_id=? AND ordinal<? AND state='approved' AND iam_same_person(approver_user_id,?,(SELECT company_id FROM (SELECT "id","company_id" FROM approval_instances) approval_instances WHERE id=instance_id)))"#,
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_RECEIPT_POLICY,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "company_id","enabled","version","kinds_json","timezone","daily_limit","monthly_limit","owner_actor_json","reason","changed_by","changed_at","next_scan_at","last_error" FROM finance_ai_policies) finance_ai_policies WHERE company_id=? AND enabled AND version=? AND jsonb_exists(kinds_json::jsonb,'receipt_extraction'))"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_ACCOUNT,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) finance_accounts WHERE id=? AND company_id=? AND category='expense')"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_EMPLOYEE_PAYEE,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties) finance_parties WHERE id=? AND company_id=? AND person_id=? AND currency=? AND status='active')"#,
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_UNPAID_INVOICE,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT "id","company_id","party_id","kind","invoice_number","invoice_date","due_date","currency","subtotal_minor","tax_minor","total_minor","outstanding_minor","tax_code","debit_account_id","credit_account_id","source_type","source_id","status","journal_id","version","created_by","approved_by","posted_at","created_at","updated_at","tax_account_id","fx_rate_micros","base_total_minor","base_outstanding_minor","line_mode","line_revision" FROM finance_invoices) finance_invoices WHERE id=? AND status='posted' AND version=? AND outstanding_minor=total_minor) AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","payment_id","invoice_id","amount_minor","created_by","created_at","base_invoice_minor","base_payment_minor","realized_fx_minor" FROM finance_allocations) finance_allocations WHERE invoice_id=?)"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_AI_EXISTS,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND workflow_stage=? AND version=? AND cancelled_at IS NULL)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_AI_EVIDENCE_V1,
        condition: r#"(SELECT erpx_json_array_agg(jsonb_build_object('id',a.id,'name',a.original_name,'type',a.media_type,'purpose',a.owner_type,'key',a.object_key,'checksum',a.checksum_sha256,'bytes',a.bytes,
 'pageCount',(SELECT page_count FROM (SELECT "attachment_id","company_id","original_checksum","page_count","created_at" FROM attachment_documents) attachment_documents WHERE attachment_id=a.id AND original_checksum=a.checksum_sha256),
 'pages',erpx_json((SELECT erpx_json_array_agg(jsonb_build_object('page',page_number,'key',object_key,'checksum',checksum_sha256,'bytes',bytes)) FROM (SELECT * FROM (SELECT "id","attachment_id","company_id","page_number","object_key","checksum_sha256","original_checksum","bytes","created_by","created_at" FROM attachment_derivatives) attachment_derivatives WHERE attachment_id=a.id AND original_checksum=a.checksum_sha256 ORDER BY page_number)))
 )) manifest FROM (SELECT * FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) a WHERE revoked_at IS NULL AND ((owner_type='expense_claim' AND owner_id=?) OR (owner_type='expense_payment' AND owner_id=?))  ORDER BY id) a)=?"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_AI_EVIDENCE_V2_BOUND,
        condition: r#"(SELECT erpx_json_array_agg(jsonb_build_object('id',a.id,'name',a.original_name,'type',a.media_type,'purpose',a.owner_type,'key',a.object_key,'checksum',a.checksum_sha256,'bytes',a.bytes,
 'pageCount',(SELECT page_count FROM (SELECT "attachment_id","company_id","original_checksum","page_count","created_at" FROM attachment_documents) attachment_documents WHERE attachment_id=a.id AND original_checksum=a.checksum_sha256),
 'pages',erpx_json((SELECT erpx_json_array_agg(jsonb_build_object('page',page_number,'key',object_key,'checksum',checksum_sha256,'bytes',bytes)) FROM (SELECT * FROM (SELECT "id","attachment_id","company_id","page_number","object_key","checksum_sha256","original_checksum","bytes","created_by","created_at" FROM attachment_derivatives) attachment_derivatives WHERE attachment_id=a.id AND original_checksum=a.checksum_sha256 ORDER BY page_number)))
 )) manifest FROM (SELECT * FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) a WHERE revoked_at IS NULL AND ((owner_type='expense_claim' AND owner_id=?) OR (owner_type='expense_payment' AND owner_id=?)) AND a.source_state='available' AND EXISTS(
         SELECT 1 FROM (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) l JOIN (SELECT "id","company_id","branch_id","department_id","target_type","target_id","component_kind","component_ref","purpose_key","expected_target_version","policy_version","classification","audience_json","retention_policy_key","retention_policy_version","retain_until","destruction_mode","required_count","max_files","state","created_by","created_at","updated_at","bound_at","bound_command_id" FROM attachment_sets) s ON s.id=l.set_id
         WHERE l.attachment_id=a.id AND l.state='bound'
           AND s.company_id=? AND s.target_type=a.owner_type AND s.target_id=a.owner_id
       ) ORDER BY id) a)=?"#,
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_AI_EVIDENCE_V2_DRAFT,
        condition: r#"(SELECT erpx_json_array_agg(jsonb_build_object('id',a.id,'name',a.original_name,'type',a.media_type,'purpose',a.owner_type,'key',a.object_key,'checksum',a.checksum_sha256,'bytes',a.bytes,
 'pageCount',(SELECT page_count FROM (SELECT "attachment_id","company_id","original_checksum","page_count","created_at" FROM attachment_documents) attachment_documents WHERE attachment_id=a.id AND original_checksum=a.checksum_sha256),
 'pages',erpx_json((SELECT erpx_json_array_agg(jsonb_build_object('page',page_number,'key',object_key,'checksum',checksum_sha256,'bytes',bytes)) FROM (SELECT * FROM (SELECT "id","attachment_id","company_id","page_number","object_key","checksum_sha256","original_checksum","bytes","created_by","created_at" FROM attachment_derivatives) attachment_derivatives WHERE attachment_id=a.id AND original_checksum=a.checksum_sha256 ORDER BY page_number)))
 )) manifest FROM (SELECT * FROM (SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments) a WHERE revoked_at IS NULL AND ((owner_type='expense_claim' AND owner_id=?) OR (owner_type='expense_payment' AND owner_id=?)) AND a.source_state='available' AND EXISTS(
         SELECT 1 FROM (SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links) l JOIN (SELECT "id","company_id","branch_id","department_id","target_type","target_id","component_kind","component_ref","purpose_key","expected_target_version","policy_version","classification","audience_json","retention_policy_key","retention_policy_version","retain_until","destruction_mode","required_count","max_files","state","created_by","created_at","updated_at","bound_at","bound_command_id" FROM attachment_sets) s ON s.id=l.set_id
         WHERE l.attachment_id=a.id AND l.state IN ('draft','bound')
           AND s.company_id=? AND s.target_type=a.owner_type AND s.target_id=a.owner_id
       ) ORDER BY id) a)=?"#,
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_CANCEL_PARENT,
        condition: "EXISTS(SELECT 1 FROM finance_expenses e WHERE id=? AND company_id=? AND version=? AND to_jsonb(e)=?::jsonb)",
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_CANCEL_DRAFT,
        condition: "EXISTS(SELECT 1 FROM expense_payment_drafts d WHERE id=? AND company_id=? AND expense_id=? AND version=? AND status='draft' AND payment_id IS NULL AND to_jsonb(d)=?::jsonb)",
        bind_count: 5,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_CANCEL_NATIVE_SOURCE,
        condition: r#"EXISTS(SELECT 1 FROM expense_payment_drafts d JOIN command_receipts prepared ON prepared.operation='expense.payment.prepare' AND prepared.record_id=d.expense_id
    AND prepared.actor_id=d.created_by AND prepared.authority_json::jsonb->>'companyId'=d.company_id AND d.id='expense-payment-'||prepared.command_id
    AND prepared.result_json::jsonb->>'id'=d.expense_id AND prepared.result_json::jsonb->>'draftId'=d.id
    WHERE d.id=? AND d.company_id=? AND d.payment_id IS NULL
     AND NOT EXISTS(SELECT 1 FROM command_receipts confirmed WHERE confirmed.operation='expense.payment.confirm' AND confirmed.record_id=d.id))"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_PAYMENT_CANCEL_TREASURY,
        condition: r#"EXISTS(SELECT 1 FROM finance_expenses e WHERE e.id=? AND e.company_id=? AND (EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.id=? AND a.user_id=? AND a.company_id=e.company_id
  AND iam_role_allows(a.role,a.company_id,'expense.pay') AND iam_role_allows(a.role,a.company_id,'workflow.treasury')
  AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
  AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=e.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=e.department_id))
  AND NOT COALESCE(iam_same_person(e.claimant_user_id,a.user_id,a.company_id),false) AND NOT COALESCE(iam_same_person(e.created_by,a.user_id,a.company_id),false)
  AND NOT COALESCE(iam_same_person(e.prepared_by,a.user_id,a.company_id),false) AND NOT COALESCE(iam_same_person(COALESCE(e.accounting_json::jsonb->>'preparedBy',''),a.user_id,a.company_id),false)
  AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","record_type","record_id","cycle" FROM approval_instances) i JOIN (SELECT "id","instance_id","approver_user_id","state" FROM approval_steps) s ON s.instance_id=i.id
   WHERE i.record_type='expense' AND i.record_id=e.id AND i.company_id=e.company_id AND s.state='approved' AND iam_same_person(s.approver_user_id,a.user_id,a.company_id)
    AND i.cycle=(SELECT MAX(cycle) FROM (SELECT "id","company_id","record_type","record_id","cycle" FROM approval_instances) WHERE record_type='expense' AND record_id=e.id AND company_id=e.company_id)))))"#,
        bind_count: 4,
    },
    NativeGuardStatement {
        kind: PP_GUARD_LIFECYCLE_CASE_VERSION_CURRENT,
        condition: "EXISTS(SELECT 1 FROM people_lifecycle_cases WHERE id=? AND version=? AND status IN ('draft','waiting_it'))",
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_LIFECYCLE_CASE_NOOP,
        condition: "?=0",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_HIRE_EMAIL_RECONCILE,
        condition: "NOT EXISTS(SELECT 1 FROM hr_people WHERE company_id=? AND lower(email)=lower(?) AND id<>?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_HIRE_PERSON_VERSION,
        condition: "EXISTS(SELECT 1 FROM hr_people WHERE id=? AND company_id=? AND version=? AND status='active' AND merged_into_id IS NULL)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_RUN,
        condition: r#"(SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at')::text image FROM hr_payroll_runs t WHERE t.id=? AND t.company_id=?)=?"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_ADVANCE,
        condition: r#"(SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at', 'engagement',jsonb_build_object('id',e.id,'personId',e.person_id,'companyId',e.company_id,'branchId',e.branch_id,'departmentId',e.department_id,'status',e.status),'person',jsonb_build_object('id',p.id,'companyId',p.company_id,'userId',p.user_id,'status',p.status,'mergedIntoId',p.merged_into_id))::text image FROM hr_payroll_advances t JOIN hr_engagements e ON e.id=t.engagement_id AND e.company_id=t.company_id JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE t.id=? AND t.company_id=?)=?"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_FINAL_PAY,
        condition: r#"(SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at', 'engagement',jsonb_build_object('id',e.id,'personId',e.person_id,'companyId',e.company_id,'branchId',e.branch_id,'departmentId',e.department_id,'status',e.status),'person',jsonb_build_object('id',p.id,'companyId',p.company_id,'userId',p.user_id,'status',p.status,'mergedIntoId',p.merged_into_id),'task',jsonb_build_object('id',task.id,'companyId',task.company_id,'status',task.status,'assigneeId',task.assignee_id,'completedBy',task.completed_by,'clearanceType',task.clearance_type))::text image FROM hr_payroll_final_pay_preparations t JOIN hr_engagements e ON e.id=t.engagement_id AND e.company_id=t.company_id JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id JOIN people_preparation_tasks task ON task.id=t.task_id AND task.company_id=t.company_id WHERE t.id=? AND t.company_id=?)=?"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ATTACHMENT_SOURCE_EXPENSE_CLAIM,
        condition: r#"(SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at')::text image FROM finance_expenses t WHERE t.id=? AND t.company_id=?)=?"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ATTACHMENT_SOURCE_EXPENSE_PAYMENT,
        condition: r#"(SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at','claim',to_jsonb(e)-'version'-'updated_at')::text image FROM expense_payment_drafts t JOIN finance_expenses e ON e.id=t.expense_id AND e.company_id=t.company_id WHERE t.id=? AND t.company_id=?)=?"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_COMMERCE_EXPENSE_CLAIMANT,
        condition: r#"EXISTS(SELECT 1 FROM hr_people WHERE id=? AND user_id IS DISTINCT FROM ?)"#,
        bind_count: 2,
    },
    NativeGuardStatement {
        kind: PP_GUARD_COMMERCE_EXPENSE_VERSION,
        condition: r#"EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND version=? AND status = ANY(string_to_array(?::text,',')))"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_COMMERCE_EXPENSE_UNCLAIMED,
        condition: r#"NOT EXISTS(SELECT 1 FROM hr_payment_batches WHERE source_type='expense' AND source_id=? AND status!='cancelled')"#,
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PAYROLL_DEDUCTION_SOURCE,
        condition: r#"EXISTS(SELECT 1 FROM hr_payroll_advance_repayments r JOIN hr_payroll_advances a ON a.id=r.advance_id
    WHERE r.id=? AND r.company_id=? AND r.version=? AND r.amount_minor=? AND r.status IN ('open','reserved')
     AND (r.payroll_run_id IS NULL OR r.payroll_run_id=?) AND a.status='approved' AND a.engagement_id=?
     AND NOT EXISTS(SELECT 1 FROM hr_payroll_deduction_consumptions c WHERE c.repayment_id=r.id))"#,
        bind_count: 6,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BASE_ATTACHMENT_ASSESSMENT_SCOPED,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT d.company_id,e.branch_id,e.department_id,jsonb_build_object('assessment',to_jsonb(d)-'version'-'updated_at','engagement',to_jsonb(e),'cycle',to_jsonb(cycle))::text image FROM hr_evaluation_assessments d JOIN hr_engagements e ON e.id=d.engagement_id AND e.company_id=d.company_id JOIN hr_evaluation_definitions cycle ON cycle.id=d.cycle_id AND cycle.company_id=d.company_id WHERE d.id=? AND d.company_id=?) people_file_scope WHERE image=? AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=people_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,?::text)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=people_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=people_file_scope.department_id)) AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))"#,
        bind_count: 11,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BASE_ATTACHMENT_ASSESSMENT_UNSCOPED,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT d.company_id,e.branch_id,e.department_id,jsonb_build_object('assessment',to_jsonb(d)-'version'-'updated_at','engagement',to_jsonb(e),'cycle',to_jsonb(cycle))::text image FROM hr_evaluation_assessments d JOIN hr_engagements e ON e.id=d.engagement_id AND e.company_id=d.company_id JOIN hr_evaluation_definitions cycle ON cycle.id=d.cycle_id AND cycle.company_id=d.company_id WHERE d.id=? AND d.company_id=?) people_file_scope WHERE image=? AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=people_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=people_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=people_file_scope.department_id)) AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))"#,
        bind_count: 10,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BASE_ATTACHMENT_PERSON_SCOPED,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT p.company_id,e.branch_id,e.department_id,jsonb_build_object('person',to_jsonb(p)-'version'-'updated_at','engagement',jsonb_build_object('id',e.id,'personId',e.person_id,'companyId',e.company_id,'branchId',e.branch_id,'departmentId',e.department_id,'status',e.status))::text image FROM hr_people p LEFT JOIN LATERAL(SELECT x.* FROM hr_engagements x WHERE x.person_id=p.id AND x.company_id=p.company_id ORDER BY CASE WHEN x.status IN ('active','onboarding','suspended') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1)e ON TRUE WHERE p.id=? AND p.company_id=?) people_file_scope WHERE image=? AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=people_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,?::text)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=people_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=people_file_scope.department_id)) AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))"#,
        bind_count: 11,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BASE_ATTACHMENT_PERSON_UNSCOPED,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT p.company_id,e.branch_id,e.department_id,jsonb_build_object('person',to_jsonb(p)-'version'-'updated_at','engagement',jsonb_build_object('id',e.id,'personId',e.person_id,'companyId',e.company_id,'branchId',e.branch_id,'departmentId',e.department_id,'status',e.status))::text image FROM hr_people p LEFT JOIN LATERAL(SELECT x.* FROM hr_engagements x WHERE x.person_id=p.id AND x.company_id=p.company_id ORDER BY CASE WHEN x.status IN ('active','onboarding','suspended') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1)e ON TRUE WHERE p.id=? AND p.company_id=?) people_file_scope WHERE image=? AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=people_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=people_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=people_file_scope.department_id)) AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))"#,
        bind_count: 10,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BASE_ATTACHMENT_LIFECYCLE_SCOPED,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.company_id,e.branch_id,e.department_id,jsonb_build_object('case',to_jsonb(c)-'version'-'updated_at','engagement',jsonb_build_object('id',e.id,'personId',e.person_id,'companyId',e.company_id,'branchId',e.branch_id,'departmentId',e.department_id,'status',e.status))::text image FROM people_lifecycle_cases c JOIN hr_engagements e ON e.id=c.engagement_id AND e.company_id=c.company_id WHERE c.id=? AND c.company_id=?) people_file_scope WHERE image=? AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=people_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,?::text)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=people_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=people_file_scope.department_id)) AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))"#,
        bind_count: 11,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BASE_ATTACHMENT_LIFECYCLE_UNSCOPED,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.company_id,e.branch_id,e.department_id,jsonb_build_object('case',to_jsonb(c)-'version'-'updated_at','engagement',jsonb_build_object('id',e.id,'personId',e.person_id,'companyId',e.company_id,'branchId',e.branch_id,'departmentId',e.department_id,'status',e.status))::text image FROM people_lifecycle_cases c JOIN hr_engagements e ON e.id=c.engagement_id AND e.company_id=c.company_id WHERE c.id=? AND c.company_id=?) people_file_scope WHERE image=? AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=people_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=people_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=people_file_scope.department_id)) AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))"#,
        bind_count: 10,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BASE_ATTACHMENT_CLEARANCE_SCOPED,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.company_id,e.branch_id,e.department_id,jsonb_build_object('case',to_jsonb(c),'engagement',jsonb_build_object('id',e.id,'personId',e.person_id,'companyId',e.company_id,'branchId',e.branch_id,'departmentId',e.department_id,'status',e.status),'task',to_jsonb(t)-'version'-'updated_at')::text image FROM people_preparation_tasks t JOIN people_lifecycle_cases c ON c.id=t.case_id AND c.company_id=t.company_id JOIN hr_engagements e ON e.id=c.engagement_id AND e.company_id=c.company_id WHERE t.id=? AND t.company_id=?) people_file_scope WHERE image=? AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=people_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,?::text)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=people_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=people_file_scope.department_id)) AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))"#,
        bind_count: 11,
    },
    NativeGuardStatement {
        kind: PP_GUARD_BASE_ATTACHMENT_CLEARANCE_UNSCOPED,
        condition: r#"EXISTS(SELECT 1 FROM (SELECT c.company_id,e.branch_id,e.department_id,jsonb_build_object('case',to_jsonb(c),'engagement',jsonb_build_object('id',e.id,'personId',e.person_id,'companyId',e.company_id,'branchId',e.branch_id,'departmentId',e.department_id,'status',e.status),'task',to_jsonb(t)-'version'-'updated_at')::text image FROM people_preparation_tasks t JOIN people_lifecycle_cases c ON c.id=t.case_id AND c.company_id=t.company_id JOIN hr_engagements e ON e.id=c.engagement_id AND e.company_id=c.company_id WHERE t.id=? AND t.company_id=?) people_file_scope WHERE image=? AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=people_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=people_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=people_file_scope.department_id)) AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?))"#,
        bind_count: 10,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PAYSLIP_ITEM_RECIPIENT,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_items i JOIN hr_engagements e ON e.id=i.engagement_id JOIN hr_people p ON p.id=e.person_id WHERE i.id=? AND i.run_id=? AND e.company_id=? AND e.person_id=? AND p.user_id IS NOT DISTINCT FROM ? AND i.input_snapshot_json=? AND i.result_json=? AND i.net_minor=?)",
        bind_count: 8,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PAYSLIP_SOURCE_RUN,
        condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='posted' AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_PAYSLIPS_NOT_ISSUED,
        condition: "NOT EXISTS(SELECT 1 FROM hr_issued_payslips WHERE run_id=?)",
        bind_count: 1,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EVALUATION_AI_LEASE,
        condition: "EXISTS(SELECT 1 FROM hr_evaluation_ai_jobs WHERE id=? AND state='running' AND lease_token=? AND claim_until>?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_EXPENSE_AUTHORITY_SNAPSHOT,
        condition: r#"(SELECT jsonb_build_object(
 'organization',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'status',status,'parent',parent_id,'branch',branch_id)) FROM (SELECT * FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) organization_nodes WHERE company_id=? ORDER BY id)),
 'people',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'user',user_id,'status',status,'merged',merged_into_id)) FROM (SELECT * FROM hr_people WHERE company_id=? ORDER BY id)),
 'engagements',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'person',person_id,'version',version,'status',status,'branch',branch_id,'department',department_id,'level',level_id,'manager',manager_person_id,'start',start_date,'end',end_date,'position',position_id)) FROM (SELECT * FROM hr_engagements WHERE company_id=? ORDER BY id)),
 'levels',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'rank',rank,'number',level_number,'active',active)) FROM (SELECT * FROM (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) staff_levels) staff_levels WHERE company_id=? ORDER BY id)),
 'positions',(SELECT erpx_json_array_agg(to_jsonb(p)) FROM (SELECT * FROM (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) organization_positions WHERE company_id=? ORDER BY id) p),
 'template',(SELECT to_jsonb(t) FROM (SELECT "company_id","version","exceptions_json","reason","updated_by","updated_at" FROM spending_approval_templates) t WHERE company_id=?),
 'assignments',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'user',user_id,'role',role,'scope',scope_kind,'node',scope_node_id)) FROM (SELECT * FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignments WHERE company_id=? AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY id))
) snapshot)=?"#,
        bind_count: 8,
    },
    NativeGuardStatement {
        kind: PP_GUARD_LEAVE_STATE_VERSION,
        condition: r#"EXISTS(SELECT 1 FROM leave_requests WHERE id=? AND version=? AND state = ANY(string_to_array(?::text,',')))"#,
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ATTACHMENT_OWNER_LEAVE_REQUEST,
        condition: "EXISTS(SELECT 1 FROM leave_requests WHERE id=? AND company_id=? AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ATTACHMENT_OWNER_EXPENSE_CLAIM,
        condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: PP_GUARD_ATTACHMENT_OWNER_EXPENSE_PAYMENT,
        condition: "EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND company_id=? AND version=?)",
        bind_count: 3,
    },
];

pub fn guard_statement(kind: &str) -> Option<&'static NativeGuardStatement> {
    GUARDS.iter().find(|guard| guard.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_are_bounded_select_conditions_only() {
        assert_eq!(GUARDS.len(), 211);
        for guard in GUARDS {
            let upper = guard.condition.to_ascii_uppercase();
            assert!(upper.contains("SELECT") || upper == "?=0");
            assert!(!upper.contains("INSERT"));
            assert!(!upper.contains("UPDATE "));
            assert!(!upper.contains("DELETE"));
            assert!(!upper.contains("FOR UPDATE"));
            assert!(!upper.contains("FOR SHARE"));
            assert_eq!(guard.condition.matches('?').count(), guard.bind_count);
            assert_eq!(
                guard_statement(guard.kind).map(|item| item.kind),
                Some(guard.kind)
            );
        }
        assert!(guard_statement("not_a_guard").is_none());
    }

    #[test]
    fn r23_retired_guard_conditions_match_retired_literals_and_binds() {
        let cases = [
            (
                PP_GUARD_EXPENSE_DRAFT_REJECTED,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('draft','rejected'))",
                3usize,
            ),
            (
                PP_GUARD_RECOVERY_FIRST_PERIOD,
                "NOT EXISTS(SELECT 1 FROM hr_payroll_runs WHERE company_id=? AND pay_group_id=? AND adjustment_of_run_id IS NULL AND status='posted' AND period_start<=? AND period_end>=?)",
                4usize,
            ),
            (
                PP_GUARD_EXPENSE_INDEPENDENT_CLAIMANT,
                "EXISTS(SELECT 1 FROM finance_expenses x JOIN hr_people p ON p.id=x.employee_id WHERE x.id=? AND p.user_id IS DISTINCT FROM ?)",
                2usize,
            ),
            (
                PP_GUARD_EXPENSE_REQUIRED_INPUTS,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND length(business_purpose)>=5 AND length(receipt_reference)>=2)",
                1usize,
            ),
            (
                PP_GUARD_EXPENSE_UNCLAIMED,
                "NOT EXISTS(SELECT 1 FROM hr_payment_batches WHERE source_type='expense' AND source_id=? AND status!='cancelled')",
                1usize,
            ),
        ];
        for (kind, literal, binds) in cases {
            let guard = guard_statement(kind).expect("guard kind");
            assert_eq!(guard.kind, kind);
            assert_eq!(guard.condition, literal);
            assert_eq!(guard.bind_count, binds);
            assert_eq!(guard.condition.matches('?').count(), binds);
        }
    }

    #[test]
    fn r67_retired_recovery_expense_and_readiness_guards_match_retired_literals() {
        let cases = [
            (
                PP_GUARD_RECOVERY_SOURCE_BOUND,
                "?+(SELECT COALESCE(SUM(amount_minor),0) FROM hr_payroll_recoveries WHERE original_item_id=? AND status NOT IN ('declined','rejected','cancelled'))<=(SELECT net_minor FROM hr_payroll_items WHERE id=? AND status='posted')",
                3usize,
            ),
            (
                PP_GUARD_RECOVERY_OWN_CONSENT,
                "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=? AND company_id=? AND version=? AND status='consent_pending' AND employee_user_id=?)",
                4usize,
            ),
            (
                PP_GUARD_RECOVERY_RECOGNITION_VERSION,
                "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=? AND company_id=? AND version=? AND status='approved' AND consent_sha256=?)",
                4usize,
            ),
            (
                PP_GUARD_EXPENSE_REVIEW_VERSION,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('in_review'))",
                3usize,
            ),
            (
                PP_GUARD_EXPENSE_APPROVED_VERSION,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('approved'))",
                3usize,
            ),
            (
                PP_GUARD_EXPENSE_POSTED_VERSION,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('posted'))",
                3usize,
            ),
            (
                PP_GUARD_EXPENSE_CANCEL_VERSION,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('draft','rejected','in_review'))",
                3usize,
            ),
            (
                PP_GUARD_EXPENSE_ACCOUNTING_VERSION,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND workflow_stage='accounts_review' AND cancelled_at IS NULL)",
                3usize,
            ),
            (
                PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION,
                "EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND version=? AND status='draft')",
                2usize,
            ),
            (
                PP_GUARD_EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION,
                "EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND company_id=? AND version=? AND status='draft')",
                3usize,
            ),
            (
                PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='posted' AND workflow_stage='payment')",
                3usize,
            ),
            (
                PP_GUARD_EXPENSE_GL_RETURN_VERSION,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='approved' AND workflow_stage='gl_posting' AND journal_id IS NULL)",
                3usize,
            ),
            (
                PP_GUARD_EXPENSE_ACCOUNTING_APPROVAL_VERSION,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='in_review' AND workflow_stage='accounts_approval' AND cancelled_at IS NULL)",
                3usize,
            ),
            (
                PP_GUARD_EXPENSE_DECISION_VERSION,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='in_review' AND cancelled_at IS NULL)",
                3usize,
            ),
            (
                PP_GUARD_RECOVERY_REVIEW_VERSION,
                "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=? AND company_id=? AND version=? AND status=?)",
                4usize,
            ),
            (
                PP_GUARD_RECOVERY_CURRENT_MAPPING,
                "EXISTS(SELECT 1 FROM hr_payroll_account_mappings WHERE id=? AND company_id=? AND version=? AND status='approved')",
                3usize,
            ),
            (
                PP_GUARD_READINESS_PAY_GROUP_VERSION,
                "EXISTS(SELECT 1 FROM hr_pay_groups WHERE id=? AND company_id=? AND status='active' AND overtime_multiplier_bps=? AND proration_method=?)",
                4usize,
            ),
            (
                PP_GUARD_READINESS_ENGAGEMENT_VERSION,
                "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND pay_group_id=? AND currency=? AND worker_type='employee' AND version=? AND status IN ('active','ended'))",
                5usize,
            ),
            (
                PP_GUARD_READINESS_TIME_ENTRY_ROW,
                "EXISTS(SELECT 1 FROM hr_time_entries WHERE id=? AND engagement_id=? AND version=? AND status='approved' AND work_date=? AND regular_hours=? AND overtime_hours=? AND cost_assignment_id IS NOT DISTINCT FROM ? AND cost_branch_id IS NOT DISTINCT FROM ? AND cost_department_id IS NOT DISTINCT FROM ?)",
                9usize,
            ),
            (
                PP_GUARD_READINESS_ADVANCE_REPAYMENT,
                "EXISTS(SELECT 1 FROM hr_payroll_advance_repayments WHERE id=? AND version=? AND status IN ('open','reserved'))",
                2usize,
            ),
            (
                PP_GUARD_READINESS_RUN_PREVIEW,
                "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='preview' AND version=? AND input_digest=?)",
                4usize,
            ),
        ];
        for (kind, literal, binds) in cases {
            let guard = guard_statement(kind).expect("guard kind");
            assert_eq!(guard.kind, kind);
            assert_eq!(guard.condition, literal);
            assert_eq!(guard.bind_count, binds);
            assert_eq!(guard.condition.matches('?').count(), binds);
        }
    }

    #[test]
    fn r26_retired_statutory_guard_conditions_match_retired_literals_and_binds() {
        let cases = [
            (
                PP_GUARD_THAI_ENGAGEMENT_VERSION,
                "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND version=? AND currency='THB' AND worker_type='employee')",
                3usize,
            ),
            (
                PP_GUARD_THAI_PROFILE_VERSION,
                "EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND status=? AND version=?) OR EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND status IN ('approved','superseded') AND version=?+1 AND approved_by=?)",
                8usize,
            ),
            (
                PP_GUARD_THAI_PROFILE_OVERLAP,
                "NOT EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE engagement_id=? AND company_id=? AND tax_year=? AND status='approved' AND effective_from<=? AND effective_to>=? AND id<>?)",
                6usize,
            ),
            (
                PP_GUARD_THAI_PACK_EFFECTIVE,
                "EXISTS(SELECT 1 FROM hr_country_packs WHERE id=? AND status='active' AND record_version=? AND source_digest=? AND rules_json=?)",
                4usize,
            ),
            (
                PP_GUARD_THAI_PROFILE_APPROVED,
                "EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND engagement_id=? AND status='approved' AND version=?)",
                4usize,
            ),
            (
                PP_GUARD_THAI_RETAINED_YTD_COUNT,
                "(SELECT COUNT(*) FROM hr_payroll_items i JOIN hr_payroll_runs r ON r.id=i.run_id WHERE r.company_id=? AND i.engagement_id=? AND r.status='posted' AND r.currency='THB' AND r.pay_date>? AND r.pay_date<=? AND r.id<>? AND r.pay_date>=?)=?",
                7usize,
            ),
            (
                PP_GUARD_THAI_RETAINED_YTD_ITEM,
                "EXISTS(SELECT 1 FROM hr_payroll_items i JOIN hr_payroll_runs r ON r.id=i.run_id WHERE i.id=? AND i.run_id=? AND r.version=? AND r.status='posted' AND r.input_digest=? AND i.result_json=?)",
                5usize,
            ),
        ];
        for (kind, literal, binds) in cases {
            let guard = guard_statement(kind).expect("guard kind");
            assert_eq!(guard.kind, kind);
            assert_eq!(guard.condition, literal);
            assert_eq!(guard.bind_count, binds);
            assert_eq!(guard.condition.matches('?').count(), binds);
        }
    }

    // The r31 status guards were rendered by one parameterized builder whose
    // first argument selected EXISTS or NOT EXISTS. Carrying that builder into
    // the registry dropped the negation on two kinds, inverting a business rule:
    // cancelEvaluationCompensation would have superseded an approved revision
    // instead of a draft one, and preparing a payment retry would have required
    // zero failed items. Pin each condition to the literal its caller used
    // before the migration so the polarity cannot drift again.
    #[test]
    fn r31_retired_status_guards_keep_their_original_exists_polarity() {
        let cases = [
            (
                PP_GUARD_EVAL_DRAFT_NOT_DRAFT,
                "NOT EXISTS(SELECT 1 FROM hr_evaluation_compensation_drafts WHERE assessment_id=? AND status='draft')",
                1usize,
            ),
            (
                PP_GUARD_EVAL_COMPENSATION_UNAPPROVED,
                "EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND status='draft')",
                1usize,
            ),
            (
                PP_GUARD_ADVANCE_NO_PENDING,
                "NOT EXISTS(SELECT 1 FROM hr_payroll_advances WHERE engagement_id=? AND status='pending')",
                1usize,
            ),
            (
                PP_GUARD_BATCH_RETRY_ITEMS,
                "EXISTS(SELECT 1 FROM hr_payment_batch_items WHERE batch_id=? AND status='failed')",
                1usize,
            ),
        ];
        for (kind, literal, binds) in cases {
            let guard = guard_statement(kind).expect("guard kind");
            assert_eq!(guard.kind, kind);
            assert_eq!(guard.condition, literal);
            assert_eq!(guard.bind_count, binds);
            assert_eq!(guard.condition.matches('?').count(), binds);
        }
    }
    #[test]
    fn pp_six_slice_leave_state_guard_matches_any_rewrite() {
        let guard = guard_statement(PP_GUARD_LEAVE_STATE_VERSION).expect("guard kind");
        assert_eq!(
            guard.condition,
            "EXISTS(SELECT 1 FROM leave_requests WHERE id=? AND version=? AND state = ANY(string_to_array(?::text,',')))"
        );
        assert_eq!(guard.bind_count, 3usize);
        assert_eq!(guard.condition.matches('?').count(), 3usize);
    }
    #[test]
    fn pp_onesite10_attachment_owner_guards_match_retired_literals() {
        for (kind, literal, binds) in [
            (
                PP_GUARD_ATTACHMENT_OWNER_LEAVE_REQUEST,
                "EXISTS(SELECT 1 FROM leave_requests WHERE id=? AND company_id=? AND version=?)",
                3usize,
            ),
            (
                PP_GUARD_ATTACHMENT_OWNER_EXPENSE_CLAIM,
                "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=?)",
                3usize,
            ),
            (
                PP_GUARD_ATTACHMENT_OWNER_EXPENSE_PAYMENT,
                "EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND company_id=? AND version=?)",
                3usize,
            ),
        ] {
            let guard = guard_statement(kind).expect("guard kind");
            assert_eq!(guard.kind, kind);
            assert_eq!(guard.condition, literal);
            assert_eq!(guard.bind_count, binds);
            assert_eq!(guard.condition.matches('?').count(), binds);
        }
    }

    #[test]
    fn expense_ai_evidence_guards_are_bounded_select_conditions() {
        for (kind, binds, needle) in [
            (
                PP_GUARD_EXPENSE_AI_EVIDENCE_V1,
                3usize,
                "))  ORDER BY id) a)=?",
            ),
            (
                PP_GUARD_EXPENSE_AI_EVIDENCE_V2_BOUND,
                4usize,
                "l.state='bound'",
            ),
            (
                PP_GUARD_EXPENSE_AI_EVIDENCE_V2_DRAFT,
                4usize,
                "l.state IN ('draft','bound')",
            ),
        ] {
            let guard = guard_statement(kind).expect("guard kind");
            assert_eq!(guard.kind, kind);
            assert_eq!(guard.bind_count, binds, "{kind}");
            assert_eq!(guard.condition.matches('?').count(), binds, "{kind}");
            assert!(guard.condition.starts_with("(SELECT"), "{kind}");
            assert!(guard.condition.ends_with(")=?"), "{kind}");
            assert!(guard.condition.contains(needle), "{kind}");
            let upper = guard.condition.to_ascii_uppercase();
            assert!(!upper.contains("INSERT"), "{kind}");
            assert!(!upper.contains("UPDATE "), "{kind}");
            assert!(!upper.contains("DELETE"), "{kind}");
            assert!(!upper.contains("FOR UPDATE"), "{kind}");
            assert!(!upper.contains("FOR SHARE"), "{kind}");
        }
        assert_eq!(GUARDS.len(), 211);
    }
}
