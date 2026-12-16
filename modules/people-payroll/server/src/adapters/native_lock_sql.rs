//! Owner-owned caller-unit lock and transaction statements for People Payroll.
//!
//! A kind is a fixed row lock (`SELECT ... FOR UPDATE/SHARE`), a fixed
//! `LOCK TABLE ... MODE`, or an exact `BEGIN`/`COMMIT`/`ROLLBACK` wrapper. The
//! axum route returns it for the caller to execute on its already-open unit;
//! no SQL is accepted from the wire and no lock is opened on a server
//! transaction.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeLockStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

pub const PP_LOCK_ENGAGEMENT: &str = "pp_lock_engagement";
pub const PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_RUN: &str = "pp_lock_attachment_source_payroll_run";
pub const PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_ADVANCE: &str =
    "pp_lock_attachment_source_payroll_advance";
pub const PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_FINAL_PAY: &str =
    "pp_lock_attachment_source_payroll_final_pay";
pub const PP_LOCK_ATTACHMENT_SOURCE_EXPENSE_CLAIM: &str = "pp_lock_attachment_source_expense_claim";
pub const PP_LOCK_ATTACHMENT_SOURCE_EXPENSE_PAYMENT: &str =
    "pp_lock_attachment_source_expense_payment";
pub const PP_LOCK_LEARNING_WORKER_SOURCES: &str = "pp_lock_learning_worker_sources";
pub const PP_LOCK_PAYROLL_DEDUCTION_ADVANCES: &str = "pp_lock_payroll_deduction_advances";
pub const PP_LOCK_PAYROLL_DEDUCTION_REPAYMENTS: &str = "pp_lock_payroll_deduction_repayments";
pub const PP_LOCK_PEOPLE_FILE_SOURCES: &str = "pp_lock_people_file_sources";
pub const PP_LOCK_PROJECT_WORKER_RECEIPTS_SHARE: &str = "pp_lock_project_worker_receipts_share";
pub const PP_LOCK_PROJECT_WORKER_RECEIPTS_WRITER: &str = "pp_lock_project_worker_receipts_writer";
pub const PP_LOCK_PROJECT_WORKER_SOURCES_SHARE: &str = "pp_lock_project_worker_sources_share";
pub const PP_LOCK_PROJECT_WORKER_SOURCES_WRITER: &str = "pp_lock_project_worker_sources_writer";
pub const PP_LOCK_DEFINITION: &str = "pp_lock_definition";
pub const PP_LOCK_ASSESSMENT: &str = "pp_lock_assessment";
pub const PP_LOCK_COMPENSATION_ENGAGEMENT: &str = "pp_lock_compensation_engagement";
pub const PP_LOCK_COMPENSATION_DRAFT: &str = "pp_lock_compensation_draft";

pub const PP_LOCK_LIFECYCLE_WORKER_TRY: &str = "pp_lock_lifecycle_worker_try";
pub const PP_LOCK_LIFECYCLE_SCHEDULED_CLAIM: &str = "pp_lock_lifecycle_scheduled_claim";
pub const PP_LOCK_LIFECYCLE_PERSON_ROW: &str = "pp_lock_lifecycle_person_row";
pub const PP_LOCK_LIFECYCLE_ENGAGEMENT_ROW: &str = "pp_lock_lifecycle_engagement_row";
pub const PP_LOCK_LIFECYCLE_CASE_CLAIM: &str = "pp_lock_lifecycle_case_claim";
pub const PP_LOCK_PAY_GROUP_IMAGE_SCHEDULE: &str = "pp_lock_pay_group_image_schedule";
pub const PP_LOCK_PAY_GROUP_IMAGE_RUN: &str = "pp_lock_pay_group_image_run";
pub const PP_LOCK_PAYROLL_PREVIEW_RUN: &str = "pp_lock_payroll_preview_run";
pub const PP_LOCK_RECOVERY_ROW: &str = "pp_lock_recovery_row";
pub const PP_LOCK_LIFECYCLE_PACKAGE_ROW: &str = "pp_lock_lifecycle_package_row";
pub const PP_LOCK_LIFECYCLE_CASE_ROW: &str = "pp_lock_lifecycle_case_row";
pub const PP_LOCK_LIFECYCLE_CASE_PENDING_REVIEW: &str = "pp_lock_lifecycle_case_pending_review";
pub const PP_LOCK_LIFECYCLE_GRANT_ROW: &str = "pp_lock_lifecycle_grant_row";
pub const PP_LOCK_HOLDING_TEMPLATE_ROW: &str = "pp_lock_holding_template_row";
pub const PP_LOCK_LIFECYCLE_SETTINGS_ROW: &str = "pp_lock_lifecycle_settings_row";

pub const PP_LOCK_TECH_GRANT: &str = "pp_lock_tech_grant";
pub const PP_LOCK_TECH_OPERATION: &str = "pp_lock_tech_operation";
pub const PP_LOCK_TECH_PLACEMENT: &str = "pp_lock_tech_placement";
pub const PP_LOCK_TECH_RETRY_OPERATION: &str = "pp_lock_tech_retry_operation";

pub const PP_LOCK_LEAVE_REQUEST_ROW: &str = "pp_lock_leave_request_row";
pub const PP_LOCK_EXPENSE_ROW: &str = "pp_lock_expense_row";
pub const PP_LOCK_EXPENSE_PAYMENT_DRAFT_ROW: &str = "pp_lock_expense_payment_draft_row";
pub const PP_LOCK_LEAVE_REQUEST_OWNED_ROW: &str = "pp_lock_leave_request_owned_row";
pub const PP_LOCK_LEAVE_POLICY_ASSIGNMENT_ROW: &str = "pp_lock_leave_policy_assignment_row";
pub const PP_LOCK_OVERTIME_REQUEST_ROW: &str = "pp_lock_overtime_request_row";
pub const PP_LOCK_OVERTIME_ENGAGEMENT_ROW: &str = "pp_lock_overtime_engagement_row";
pub const PP_LOCK_PAYROLL_BATCH_SHARE: &str = "pp_lock_payroll_batch_share";
pub const PP_LOCK_PAYROLL_RUN_COMPANY_ROW: &str = "pp_lock_payroll_run_company_row";
pub const PP_LOCK_PAYROLL_AUTHORITY_ASSIGNMENT_SHARE: &str =
    "pp_lock_payroll_authority_assignment_share";
pub const PP_LOCK_PAYROLL_OTHER_SHARE: &str = "pp_lock_payroll_other_share";
pub const PP_LOCK_PAYROLL_OTHER_SRE: &str = "pp_lock_payroll_other_sre";
pub const PP_LOCK_PERFORMANCE_SOURCE_TABLES: &str = "pp_lock_performance_source_tables";

pub const PP_LOCK_TABLE_PAYROLL_ADDON: &str = "pp_lock_table_payroll_addon";
pub const PP_LOCK_TABLE_BENEFIT_PAYROLL: &str = "pp_lock_table_benefit_payroll";
pub const PP_LOCK_TABLE_EXPENSE_APPROVAL: &str = "pp_lock_table_expense_approval";
pub const PP_LOCK_TABLE_EXPENSE_RECORD: &str = "pp_lock_table_expense_record";
pub const PP_LOCK_TABLE_FINAL_PAY_TERMINAL: &str = "pp_lock_table_final_pay_terminal";
pub const PP_LOCK_TABLE_RECEIPTS: &str = "pp_lock_table_receipts";
pub const PP_LOCK_TABLE_FINAL_PAY_RUN: &str = "pp_lock_table_final_pay_run";
pub const PP_LOCK_TABLE_FINAL_PAY_SETTLEMENT: &str = "pp_lock_table_final_pay_settlement";
pub const PP_LOCK_TABLE_LIFECYCLE_COMMAND: &str = "pp_lock_table_lifecycle_command";
pub const PP_LOCK_TABLE_LEGACY_ACCESS: &str = "pp_lock_table_legacy_access";
pub const PP_LOCK_TABLE_PACKAGE_OBLIGATION: &str = "pp_lock_table_package_obligation";
pub const PP_LOCK_TABLE_RECEIPTS_READ: &str = "pp_lock_table_receipts_read";
pub const PP_LOCK_TABLE_PROJECT_STARTUP: &str = "pp_lock_table_project_startup";
pub const PP_LOCK_TABLE_QUEUED_AUTHORITY: &str = "pp_lock_table_queued_authority";
pub const PP_LOCK_TABLE_TALENT_PACKAGE: &str = "pp_lock_table_talent_package";
pub const PP_LOCK_ASSIGNMENT_SHARE: &str = "pp_lock_assignment_share";
pub const PP_LOCK_WORKFORCE_EMPLOYEES_SHARE: &str = "pp_lock_workforce_employees_share";
pub const PP_LOCK_LEGAL_EXPENSE_SOURCES_SRE: &str = "pp_lock_legal_expense_sources_sre";
pub const PP_LOCK_LEGAL_PEOPLE_SHARE: &str = "pp_lock_legal_people_share";
pub const PP_LOCK_LEGAL_APPROVALS_SRE: &str = "pp_lock_legal_approvals_sre";
pub const PP_LOCK_HIRE_COMMAND_RECEIPTS_SRE: &str = "pp_lock_hire_command_receipts_sre";
pub const PP_LOCK_EXPENSE_AI_POLICY_ROW: &str = "pp_lock_expense_ai_policy_row";
pub const PP_LOCK_EXPENSE_POSTING_SETUP: &str = "pp_lock_expense_posting_setup";
pub const PP_LOCK_PROJECT_WORKER_REFERENCES: &str = "pp_lock_project_worker_references";
pub const PP_LOCK_ATTACHMENT_READ_SOURCES: &str = "pp_lock_attachment_read_sources";
pub const PP_LOCK_LIFECYCLE_JOB_CLAIM_OPEN: &str = "pp_lock_lifecycle_job_claim_open";
pub const PP_LOCK_LIFECYCLE_JOB_CLAIM_ENFORCED: &str = "pp_lock_lifecycle_job_claim_enforced";
pub const PP_LOCK_WORKFORCE_SOURCES_SRE: &str = "pp_lock_workforce_sources_sre";
pub const PP_LOCK_HR_PEOPLE_SHARE: &str = "pp_lock_hr_people_share";
pub const PP_LOCK_TABLE_BENEFITS_PEOPLE_SOURCE: &str = "pp_lock_table_benefits_people_source";
pub const PP_LOCK_TABLE_TALENT_HIRE_PEOPLE_SOURCE: &str = "pp_lock_table_talent_hire_people_source";

pub const PP_LOCK_ROSTER_ASSIGNMENT_AUTHORITY: &str = "pp_lock_roster_assignment_authority";
pub const PP_TX_CONSTRAINTS_IMMEDIATE: &str = "pp_tx_constraints_immediate";

pub const PP_TX_SERIALIZABLE_BEGIN: &str = "pp_tx_serializable_begin";
pub const PP_TX_REPEATABLE_READ_BEGIN: &str = "pp_tx_repeatable_read_begin";
pub const PP_TX_COMMIT: &str = "pp_tx_commit";
pub const PP_TX_ROLLBACK: &str = "pp_tx_rollback";

pub const PP_LOCK_ROSTER_ASSIGNMENTS: &str = "pp_lock_roster_assignments";
pub const PP_LOCK_ROSTER_PERSON: &str = "pp_lock_roster_person";
pub const PP_LOCK_ROSTER_SHIFTS: &str = "pp_lock_roster_shifts";

pub const PP_LOCK_ADJUSTMENT_BY_RUN: &str = "pp_lock_adjustment_by_run";
pub const PP_LOCK_PAYROLL_RUN_ROW: &str = "pp_lock_payroll_run_row";
pub const PP_LOCK_TIME_ENTRY_SHARE: &str = "pp_lock_time_entry_share";
pub const PP_LOCK_ADVISORY: &str = "pp_lock_advisory";
pub const PP_LOCK_TABLE_PAYROLL_POSTING_PREREQUISITES: &str =
    "pp_lock_table_payroll_posting_prerequisites";
pub const PP_LOCK_PAYROLL_FINANCE_RECORD_SOURCES: &str = "pp_lock_payroll_finance_record_sources";

const LOCKS: &[NativeLockStatement] = &[
    NativeLockStatement {
        kind: PP_LOCK_ENGAGEMENT,
        sql: "SELECT id FROM hr_engagements WHERE id=? FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_DEFINITION,
        sql: "SELECT id FROM hr_evaluation_definitions WHERE id=? FOR SHARE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_ASSESSMENT,
        sql: "SELECT id FROM hr_evaluation_assessments WHERE id=? FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_COMPENSATION_ENGAGEMENT,
        sql: "SELECT id FROM hr_compensation_revisions WHERE engagement_id=? FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_ADJUSTMENT_BY_RUN,
        sql: "SELECT run_id FROM hr_payroll_adjustments WHERE run_id=? FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAYROLL_RUN_ROW,
        sql: "SELECT id FROM hr_payroll_runs WHERE id=? FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_ADVISORY,
        sql: "SELECT pg_advisory_xact_lock(hashtextextended(?,0))",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_TIME_ENTRY_SHARE,
        sql: "SELECT id FROM hr_time_entries WHERE id=? FOR SHARE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_ROSTER_SHIFTS,
        sql: "SELECT id FROM people_roster_shifts WHERE id=ANY(?::text[]) ORDER BY id FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_ROSTER_ASSIGNMENTS,
        sql: "SELECT * FROM people_roster_assignments WHERE shift_id=? AND state='assigned' FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_ROSTER_PERSON,
        sql: "SELECT id FROM hr_people WHERE id=? AND company_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_COMPENSATION_DRAFT,
        sql: "SELECT id FROM hr_evaluation_compensation_drafts WHERE id=? FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_WORKER_TRY,
        sql: "SELECT pg_try_advisory_xact_lock(821039320) AS available",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_SCHEDULED_CLAIM,
        sql: "SELECT * FROM people_lifecycle_cases WHERE status='scheduled' AND effective_at<=? AND next_attempt_at<=? ORDER BY effective_at,id FOR UPDATE SKIP LOCKED LIMIT 1",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_PERSON_ROW,
        sql: "SELECT * FROM hr_people WHERE id=? AND company_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_ENGAGEMENT_ROW,
        sql: "SELECT * FROM hr_engagements WHERE id=? AND person_id=? AND company_id=? FOR UPDATE",
        bind_count: 3,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_CASE_CLAIM,
        sql: "SELECT c.* FROM people_lifecycle_cases c WHERE c.id=? AND c.company_id=? AND c.status='scheduled' AND c.effective_at<=? AND c.next_attempt_at<=? FOR UPDATE OF c SKIP LOCKED",
        bind_count: 4,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAY_GROUP_IMAGE_SCHEDULE,
        sql: "SELECT to_jsonb(g)::text image FROM hr_pay_groups g WHERE g.id=? AND g.company_id=? AND g.status='active' AND g.schedule_enabled AND g.schedule_version=? FOR SHARE",
        bind_count: 3,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAY_GROUP_IMAGE_RUN,
        sql: "SELECT to_jsonb(g)::text image FROM hr_pay_groups g WHERE g.id=? AND g.company_id=? AND g.status='active' AND g.schedule_enabled AND g.timezone=? AND g.overtime_multiplier_bps=? AND g.proration_method=? FOR SHARE",
        bind_count: 5,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAYROLL_PREVIEW_RUN,
        sql: "SELECT r.id,r.company_id,r.pay_group_id,r.period_start,r.period_end,r.pay_date,r.currency,r.status,r.version,r.revision,g.timezone,\n          g.overtime_multiplier_bps,g.proration_method FROM hr_payroll_runs r JOIN hr_pay_groups g ON g.id=r.pay_group_id\n          WHERE r.id=? AND r.mode='preview' AND r.created_by='system:payroll-schedule' AND r.status IN ('draft','failed')\n            AND g.status='active' AND g.schedule_enabled=TRUE FOR UPDATE OF r SKIP LOCKED",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_RECOVERY_ROW,
        sql: "SELECT id FROM hr_payroll_recoveries WHERE id=? FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_PACKAGE_ROW,
        sql: "SELECT * FROM people_access_packages WHERE company_id=? AND id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_CASE_ROW,
        sql: "SELECT * FROM people_lifecycle_cases WHERE company_id=? AND id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_CASE_PENDING_REVIEW,
        sql: "SELECT * FROM people_lifecycle_cases WHERE company_id=? AND id=? AND status='pending_review' FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_GRANT_ROW,
        sql: "SELECT * FROM people_lifecycle_grants WHERE id=? AND company_id=? AND case_id=? FOR UPDATE",
        bind_count: 3,
    },
    NativeLockStatement {
        kind: PP_LOCK_HOLDING_TEMPLATE_ROW,
        sql: "SELECT * FROM people_holding_templates WHERE id=? AND holding_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_SETTINGS_ROW,
        sql: "SELECT * FROM people_lifecycle_settings WHERE company_id=? FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_TECH_GRANT,
        sql: "SELECT g.*,ap.person_id,ap.company_id,ap.ended_at,op.status FROM people_provision_grants g JOIN people_applied_packages ap ON ap.id=g.application_id JOIN people_provision_operations op ON op.id=g.operation_id WHERE g.id=? AND ap.company_id=? FOR UPDATE OF g",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_TECH_OPERATION,
        sql: "SELECT * FROM people_provision_operations WHERE id=? AND status IN ('queued','running','retry') FOR UPDATE SKIP LOCKED",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_TECH_PLACEMENT,
        sql: "SELECT e.version,e.status,p.status person_status FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.id=? AND e.company_id=? FOR UPDATE OF e",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_TECH_RETRY_OPERATION,
        sql: "SELECT * FROM people_provision_operations WHERE id=? AND company_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_LEAVE_REQUEST_ROW,
        sql: "SELECT id FROM leave_requests WHERE id=? AND company_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_EXPENSE_ROW,
        sql: "SELECT id FROM finance_expenses WHERE id=? AND company_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_EXPENSE_PAYMENT_DRAFT_ROW,
        sql: "SELECT id FROM expense_payment_drafts WHERE id=? AND company_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_EXPENSE_POSTING_SETUP,
        sql: "LOCK TABLE finance_expenses,expense_payment_drafts IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_PROJECT_WORKER_REFERENCES,
        sql: "LOCK TABLE hr_people,hr_engagements IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_ATTACHMENT_READ_SOURCES,
        sql: r#"LOCK TABLE hr_people,hr_evaluation_assessments,people_lifecycle_cases,people_preparation_tasks,hr_payroll_runs,hr_payroll_advances,hr_payroll_final_pay_preparations,overtime_requests,hr_time_entries,people_provision_operations,hr_engagements,people_lifecycle_grants,people_applied_packages,people_provision_grants,hr_pay_groups,hr_payroll_items,hr_payroll_postings,hr_payroll_corrections,hr_payroll_advance_repayments,hr_payroll_advance_events,hr_payroll_final_pay_events,hr_evaluation_definitions,hr_evaluation_definition_history,hr_evaluation_assessment_history,hr_evaluation_evidence,approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_JOB_CLAIM_OPEN,
        sql: r#"SELECT c.* FROM people_lifecycle_cases c WHERE c.status='scheduled' AND c.effective_at<=? AND c.next_attempt_at<=? AND NOT EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE jsonb_exists(result_json::jsonb,'_projectWorkerPlacement') UNION ALL SELECT r.record_id id,COALESCE(c.company_id,r.authority_json::jsonb->>'companyId') company_id FROM command_receipts r LEFT JOIN people_lifecycle_cases c ON c.id=r.record_id WHERE jsonb_exists(r.result_json::jsonb,'_learningWorkerPlacement')) project_worker_marked WHERE project_worker_marked.id=c.id) ORDER BY c.effective_at,c.id FOR UPDATE OF c SKIP LOCKED LIMIT 1"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_LIFECYCLE_JOB_CLAIM_ENFORCED,
        sql: r#"SELECT c.* FROM people_lifecycle_cases c CROSS JOIN (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) people_job_clock WHERE c.status='scheduled' AND c.effective_at<=? AND c.next_attempt_at<=? AND NOT EXISTS(SELECT 1 FROM (SELECT record_id id,authority_json::jsonb->>'companyId' company_id FROM command_receipts WHERE jsonb_exists(result_json::jsonb,'_projectWorkerPlacement') UNION ALL SELECT r.record_id id,COALESCE(c.company_id,r.authority_json::jsonb->>'companyId') company_id FROM command_receipts r LEFT JOIN people_lifecycle_cases c ON c.id=r.record_id WHERE jsonb_exists(r.result_json::jsonb,'_learningWorkerPlacement')) project_worker_marked WHERE project_worker_marked.id=c.id) AND ((c.kind IN ('offboarding','suspend') AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=c.company_id AND purchase.package_id='people' AND purchase.package_version=1 AND purchase.starts_at<=people_job_clock.now_ms AND purchase.state<>'inactive')))) OR (c.kind NOT IN ('offboarding','suspend') AND ((EXISTS(SELECT 1 FROM company_package_grants purchase WHERE purchase.company_id=c.company_id AND purchase.package_id='people' AND purchase.package_version=1 AND purchase.starts_at<=people_job_clock.now_ms AND purchase.state='active' AND (purchase.ends_at IS NULL OR purchase.ends_at>people_job_clock.now_ms)))))) ORDER BY c.effective_at,c.id FOR UPDATE OF c SKIP LOCKED LIMIT 1"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_LEAVE_REQUEST_OWNED_ROW,
        sql: "SELECT * FROM leave_requests WHERE id=? AND company_id=? AND created_by=? FOR UPDATE",
        bind_count: 3,
    },
    NativeLockStatement {
        kind: PP_LOCK_LEAVE_POLICY_ASSIGNMENT_ROW,
        sql: "SELECT effective_from,version FROM leave_policy_assignments WHERE id=? AND company_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_OVERTIME_REQUEST_ROW,
        sql: "SELECT id FROM overtime_requests WHERE id=? AND company_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_OVERTIME_ENGAGEMENT_ROW,
        sql: "SELECT id FROM hr_engagements WHERE id=? AND company_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAYROLL_BATCH_SHARE,
        sql: "SELECT source_type,source_id FROM hr_payment_batches WHERE id=? AND company_id=? FOR SHARE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAYROLL_OTHER_SHARE,
        sql: "LOCK TABLE hr_payroll_runs,hr_payroll_postings,hr_payroll_items,hr_payroll_statutory_remittances IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_PERFORMANCE_SOURCE_TABLES,
        sql: "LOCK TABLE hr_evaluation_definitions,hr_evaluation_definition_history,hr_evaluation_assessments,hr_evaluation_assessment_history,hr_evaluation_evidence,hr_evaluation_pay_basis,hr_evaluation_compensation_drafts,hr_evaluation_ai_jobs,hr_compensation_revisions,hr_people,hr_engagements,hr_pay_groups,hr_payroll_runs,hr_payroll_items IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAYROLL_OTHER_SRE,
        sql: "LOCK TABLE hr_payroll_runs,hr_payroll_postings,hr_payroll_items,hr_payroll_statutory_remittances IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAYROLL_AUTHORITY_ASSIGNMENT_SHARE,
        sql: r#"SELECT id FROM assignments WHERE id=? AND user_id=? AND role=? AND company_id=?
    AND valid_from<=? AND valid_until>? AND revoked_at IS NULL
    AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) FOR SHARE"#,
        bind_count: 8,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAYROLL_RUN_COMPANY_ROW,
        sql: "SELECT id FROM hr_payroll_runs WHERE id=? AND company_id=? FOR UPDATE",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_PAYROLL_ADDON,
        sql: "LOCK TABLE command_receipts,hr_people,hr_engagements,hr_pay_groups,\n hr_payroll_runs,hr_payroll_items,hr_payroll_postings,hr_payroll_run_cancellations,\n hr_payroll_corrections,hr_payroll_correction_events,hr_payroll_advances,hr_payroll_advance_repayments,hr_payroll_advance_events,\n hr_payroll_recoveries,hr_payroll_recovery_events,hr_payroll_deduction_consumptions,\n hr_payroll_adjustments,hr_payroll_adjustment_revisions,hr_payroll_adjustment_time_claims,\n hr_payroll_final_pay_preparations,hr_payroll_final_pay_events,people_lifecycle_cases,people_preparation_tasks,\n hr_payroll_account_mappings,hr_payment_batches,hr_payment_batch_items,hr_payment_batch_exports,\n hr_payroll_payment_settlements,hr_payroll_statutory_remittances,\n finance_expenses,expense_decisions,expense_payment_drafts,expense_ai_proposals,expense_ai_usage IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_BENEFIT_PAYROLL,
        sql: "LOCK TABLE hr_people,hr_engagements,hr_payroll_runs,hr_payroll_items,hr_payroll_postings IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_EXPENSE_APPROVAL,
        sql: "LOCK TABLE command_receipts,approval_instances IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_EXPENSE_RECORD,
        sql: "LOCK TABLE command_receipts,workspace_records,finance_expenses,expense_payment_drafts,approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_FINAL_PAY_TERMINAL,
        sql: "LOCK TABLE command_receipts,hr_payroll_final_pay_events,hr_issued_payslips,hr_payroll_deduction_consumptions,audit_events,outbox_events IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_RECEIPTS,
        sql: "LOCK TABLE command_receipts IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_FINAL_PAY_RUN,
        sql: "LOCK TABLE hr_payroll_runs,hr_payroll_final_pay_preparations,hr_payroll_final_pay_events,people_lifecycle_cases,people_preparation_tasks,audit_events,outbox_events IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_FINAL_PAY_SETTLEMENT,
        sql: "LOCK TABLE hr_engagements,hr_payroll_items,hr_payroll_postings,hr_issued_payslips,hr_payment_batches,hr_payroll_deduction_consumptions,hr_payroll_corrections IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_LIFECYCLE_COMMAND,
        sql: "LOCK TABLE hr_people,hr_engagements,people_lifecycle_cases,command_receipts,audit_events,outbox_events,iam_audit IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_LEGACY_ACCESS,
        sql: "LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,\n    people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_PACKAGE_OBLIGATION,
        sql: "LOCK TABLE hr_people,hr_engagements,hr_compensation_revisions,people_lifecycle_cases,people_preparation_tasks,\n people_lifecycle_grants,people_access_cutoffs,people_roster_weeks,people_roster_shifts,people_roster_assignments,people_roster_requests,\n hr_time_entries,leave_requests,leave_day_segments,leave_balance_entries,leave_cancellation_reviews,leave_types,leave_policy_versions,\n leave_policy_rules,leave_policy_assignments,leave_holiday_calendars,leave_holidays,overtime_requests,overtime_eligibility,overtime_payroll_handoffs,\n hr_pay_groups,hr_payroll_runs,hr_payroll_items,hr_payroll_postings,hr_payment_batches,hr_payment_batch_items,\n hr_payroll_payment_settlements,hr_payroll_statutory_remittances,hr_payroll_corrections,hr_payroll_final_pay_preparations,\n hr_payroll_advances,hr_payroll_advance_repayments,hr_payroll_recoveries,hr_payroll_account_mappings,\n hr_evaluation_assessments,hr_evaluation_compensation_drafts,hr_evaluation_ai_jobs,command_receipts IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_RECEIPTS_READ,
        sql: "LOCK TABLE command_receipts IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_PROJECT_STARTUP,
        sql: "LOCK TABLE people_lifecycle_settings,people_access_packages,people_package_revisions,people_position_packages,people_lifecycle_grants,people_applied_packages,people_access_cutoffs,people_provision_operations,people_provision_grants,hr_compensation_revisions,hr_pay_groups,leave_policy_assignments,leave_policy_versions,leave_policy_rules,leave_types IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_QUEUED_AUTHORITY,
        sql: "LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_TALENT_PACKAGE,
        sql: "LOCK TABLE hr_people,hr_engagements,hr_compensation_revisions,hr_pay_groups,command_receipts IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_ASSIGNMENT_SHARE,
        sql: r#"SELECT id FROM assignments WHERE id=? AND company_id=? FOR SHARE"#,
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_WORKFORCE_EMPLOYEES_SHARE,
        sql: r#"LOCK TABLE employees IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_LEGAL_EXPENSE_SOURCES_SRE,
        sql: r#"LOCK TABLE finance_expenses,expense_decisions,expense_payment_drafts IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_LEGAL_PEOPLE_SHARE,
        sql: r#"LOCK TABLE hr_people,hr_engagements IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_LEGAL_APPROVALS_SRE,
        sql: r#"LOCK TABLE approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_HIRE_COMMAND_RECEIPTS_SRE,
        sql: r#"LOCK TABLE command_receipts,hr_command_receipts IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_EXPENSE_AI_POLICY_ROW,
        sql: r#"SELECT company_id FROM finance_ai_policies WHERE company_id=? FOR UPDATE"#,
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_WORKFORCE_SOURCES_SRE,
        sql: r#"LOCK TABLE hr_time_entries,hr_engagements,leave_requests,leave_day_segments,leave_balance_entries,leave_cancellation_reviews,leave_types,leave_policy_versions,leave_policy_rules,leave_policy_assignments,leave_holiday_calendars,leave_holidays,overtime_requests,overtime_eligibility,overtime_payroll_handoffs IN SHARE ROW EXCLUSIVE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_HR_PEOPLE_SHARE,
        sql: r#"LOCK TABLE hr_people IN SHARE MODE"#,
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_BENEFITS_PEOPLE_SOURCE,
        sql: "LOCK TABLE hr_people,hr_engagements IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_TALENT_HIRE_PEOPLE_SOURCE,
        sql: "LOCK TABLE hr_people,hr_engagements,hr_compensation_revisions,hr_pay_groups IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_ROSTER_ASSIGNMENT_AUTHORITY,
        sql: "SELECT id FROM assignments WHERE id=? AND user_id=? AND role=? AND company_id=? AND valid_from<=? AND valid_until>? AND revoked_at IS NULL AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) FOR SHARE",
        bind_count: 8,
    },
    NativeLockStatement {
        kind: PP_TX_CONSTRAINTS_IMMEDIATE,
        sql: "SET CONSTRAINTS ALL IMMEDIATE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_TX_SERIALIZABLE_BEGIN,
        sql: "BEGIN ISOLATION LEVEL SERIALIZABLE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_TX_REPEATABLE_READ_BEGIN,
        sql: "BEGIN ISOLATION LEVEL REPEATABLE READ",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_TX_COMMIT,
        sql: "COMMIT",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_TX_ROLLBACK,
        sql: "ROLLBACK",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_RUN,
        sql: "SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at')::text image FROM hr_payroll_runs t WHERE t.id=? AND t.company_id=? FOR SHARE OF t",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_ADVANCE,
        sql: "SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at', 'engagement',jsonb_build_object('id',e.id,'personId',e.person_id,'companyId',e.company_id,'branchId',e.branch_id,'departmentId',e.department_id,'status',e.status),'person',jsonb_build_object('id',p.id,'companyId',p.company_id,'userId',p.user_id,'status',p.status,'mergedIntoId',p.merged_into_id))::text image FROM hr_payroll_advances t JOIN hr_engagements e ON e.id=t.engagement_id AND e.company_id=t.company_id JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE t.id=? AND t.company_id=? FOR SHARE OF t,e,p",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_FINAL_PAY,
        sql: "SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at', 'engagement',jsonb_build_object('id',e.id,'personId',e.person_id,'companyId',e.company_id,'branchId',e.branch_id,'departmentId',e.department_id,'status',e.status),'person',jsonb_build_object('id',p.id,'companyId',p.company_id,'userId',p.user_id,'status',p.status,'mergedIntoId',p.merged_into_id),'task',jsonb_build_object('id',task.id,'companyId',task.company_id,'status',task.status,'assigneeId',task.assignee_id,'completedBy',task.completed_by,'clearanceType',task.clearance_type))::text image FROM hr_payroll_final_pay_preparations t JOIN hr_engagements e ON e.id=t.engagement_id AND e.company_id=t.company_id JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id JOIN people_preparation_tasks task ON task.id=t.task_id AND task.company_id=t.company_id WHERE t.id=? AND t.company_id=? FOR SHARE OF t,e,p,task",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_ATTACHMENT_SOURCE_EXPENSE_CLAIM,
        sql: "SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at')::text image FROM finance_expenses t WHERE t.id=? AND t.company_id=? FOR SHARE OF t",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_ATTACHMENT_SOURCE_EXPENSE_PAYMENT,
        sql: "SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at','claim',to_jsonb(e)-'version'-'updated_at')::text image FROM expense_payment_drafts t JOIN finance_expenses e ON e.id=t.expense_id AND e.company_id=t.company_id WHERE t.id=? AND t.company_id=? FOR SHARE OF t,e",
        bind_count: 2,
    },
    NativeLockStatement {
        kind: PP_LOCK_LEARNING_WORKER_SOURCES,
        sql: "LOCK TABLE hr_people,hr_engagements IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAYROLL_DEDUCTION_ADVANCES,
        sql: "SELECT a.id FROM hr_payroll_advances a WHERE a.id IN (SELECT advance_id FROM hr_payroll_advance_repayments WHERE id = ANY(string_to_array(?::text,','))) ORDER BY a.id FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAYROLL_DEDUCTION_REPAYMENTS,
        sql: "SELECT id FROM hr_payroll_advance_repayments WHERE id = ANY(string_to_array(?::text,',')) ORDER BY id FOR UPDATE",
        bind_count: 1,
    },
    NativeLockStatement {
        kind: PP_LOCK_PEOPLE_FILE_SOURCES,
        sql: "LOCK TABLE hr_people,hr_engagements,people_lifecycle_cases,people_preparation_tasks IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_PROJECT_WORKER_RECEIPTS_SHARE,
        sql: "LOCK TABLE command_receipts IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_PROJECT_WORKER_RECEIPTS_WRITER,
        sql: "LOCK TABLE command_receipts IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_PROJECT_WORKER_SOURCES_SHARE,
        sql: "LOCK TABLE hr_people,hr_engagements,employees,people_lifecycle_cases,people_preparation_tasks,staff_notifications,audit_events,outbox_events,iam_audit IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_PROJECT_WORKER_SOURCES_WRITER,
        sql: "LOCK TABLE hr_people,hr_engagements,employees,people_lifecycle_cases,people_preparation_tasks,staff_notifications,audit_events,outbox_events,iam_audit IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_TABLE_PAYROLL_POSTING_PREREQUISITES,
        sql: "LOCK TABLE hr_pay_groups,hr_payroll_account_mappings IN SHARE MODE",
        bind_count: 0,
    },
    NativeLockStatement {
        kind: PP_LOCK_PAYROLL_FINANCE_RECORD_SOURCES,
        sql: "LOCK TABLE hr_payroll_postings,hr_payroll_runs,hr_payroll_payment_settlements,hr_payment_batches,hr_payment_batch_items,hr_payroll_statutory_remittances,hr_payroll_recoveries,hr_payroll_items IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
];

pub fn lock_statement(kind: &str) -> Option<&'static NativeLockStatement> {
    LOCKS.iter().find(|lock| lock.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_are_bounded_caller_unit_statements() {
        assert_eq!(LOCKS.len(), 96);
        for lock in LOCKS {
            let upper = lock.sql.to_ascii_uppercase();
            let select_lock = upper.starts_with("SELECT ")
                && (upper.contains("FOR UPDATE")
                    || upper.contains("FOR SHARE")
                    || upper.contains("PG_ADVISORY_XACT_LOCK")
                    || upper.contains("PG_TRY_ADVISORY_XACT_LOCK"));
            let table_lock = upper.starts_with("LOCK TABLE ") && upper.ends_with(" MODE");
            let transaction = matches!(
                upper.as_str(),
                "BEGIN ISOLATION LEVEL SERIALIZABLE"
                    | "BEGIN ISOLATION LEVEL REPEATABLE READ"
                    | "COMMIT"
                    | "ROLLBACK"
                    | "SET CONSTRAINTS ALL IMMEDIATE"
            );
            assert!(select_lock || table_lock || transaction, "{}", lock.kind);
            assert!(!upper.contains("INSERT"));
            assert!(!upper.contains("DELETE"));
            assert!(!lock.sql.contains(';'));
            assert_eq!(lock.sql.matches('?').count(), lock.bind_count);
            assert_eq!(
                lock_statement(lock.kind).map(|item| item.kind),
                Some(lock.kind)
            );
        }
        assert!(lock_statement("not_a_lock").is_none());
    }
    #[test]
    fn public_lock_accessor_matches_internal_registry_for_legacy_access() {
        use crate::public::native_command::{
            PP_LOCK_TABLE_LEGACY_ACCESS as PUBLIC_KIND, lock_statement as public_lock_statement,
        };
        assert_eq!(PUBLIC_KIND, PP_LOCK_TABLE_LEGACY_ACCESS);
        assert_eq!(PUBLIC_KIND, "pp_lock_table_legacy_access");
        assert_eq!(
            public_lock_statement(PUBLIC_KIND),
            lock_statement(PP_LOCK_TABLE_LEGACY_ACCESS)
        );
        let planned = public_lock_statement(PUBLIC_KIND).expect("legacy access lock plan");
        assert_eq!(
            planned.sql,
            "LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,\n    people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE"
        );
        assert_eq!(planned.bind_count, 0);
    }
}
