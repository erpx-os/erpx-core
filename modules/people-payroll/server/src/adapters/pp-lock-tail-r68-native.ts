import 'server-only';

export { ppLockFirst, ppLockRows } from './pp-read-tail-r67-native';

/** Owner-native caller-unit lock and transaction family (G4 read-tail r68).
 * Each constant is an allow-listed Rust kind covering a fixed row lock,
 * `LOCK TABLE`, or exact transaction wrapper; this module carries no SQL. */
export const PP_LOCK_ENGAGEMENT_ROW = 'pp_lock_engagement';
export const PP_LOCK_LEAVE_REQUEST_ROW = 'pp_lock_leave_request_row';
export const PP_LOCK_EXPENSE_ROW = 'pp_lock_expense_row';
export const PP_LOCK_EXPENSE_POSTING_SETUP = 'pp_lock_expense_posting_setup';
export const PP_LOCK_PROJECT_WORKER_REFERENCES = 'pp_lock_project_worker_references';
export const PP_LOCK_ATTACHMENT_READ_SOURCES = 'pp_lock_attachment_read_sources';
export const PP_LOCK_LIFECYCLE_JOB_CLAIM_OPEN = 'pp_lock_lifecycle_job_claim_open';
export const PP_LOCK_LIFECYCLE_JOB_CLAIM_ENFORCED = 'pp_lock_lifecycle_job_claim_enforced';
export const PP_LOCK_EXPENSE_PAYMENT_DRAFT_ROW = 'pp_lock_expense_payment_draft_row';
export const PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_RUN = 'pp_lock_attachment_source_payroll_run';
export const PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_ADVANCE = 'pp_lock_attachment_source_payroll_advance';
export const PP_LOCK_ATTACHMENT_SOURCE_PAYROLL_FINAL_PAY = 'pp_lock_attachment_source_payroll_final_pay';
export const PP_LOCK_ATTACHMENT_SOURCE_EXPENSE_CLAIM = 'pp_lock_attachment_source_expense_claim';
export const PP_LOCK_ATTACHMENT_SOURCE_EXPENSE_PAYMENT = 'pp_lock_attachment_source_expense_payment';
export const PP_LOCK_LEARNING_WORKER_SOURCES = 'pp_lock_learning_worker_sources';
export const PP_LOCK_PAYROLL_DEDUCTION_ADVANCES = 'pp_lock_payroll_deduction_advances';
export const PP_LOCK_PAYROLL_DEDUCTION_REPAYMENTS = 'pp_lock_payroll_deduction_repayments';
export const PP_LOCK_PEOPLE_FILE_SOURCES = 'pp_lock_people_file_sources';
export const PP_LOCK_PROJECT_WORKER_RECEIPTS_SHARE = 'pp_lock_project_worker_receipts_share';
export const PP_LOCK_PROJECT_WORKER_RECEIPTS_WRITER = 'pp_lock_project_worker_receipts_writer';
export const PP_LOCK_PROJECT_WORKER_SOURCES_SHARE = 'pp_lock_project_worker_sources_share';
export const PP_LOCK_PROJECT_WORKER_SOURCES_WRITER = 'pp_lock_project_worker_sources_writer';
export const PP_LOCK_LEAVE_REQUEST_OWNED_ROW = 'pp_lock_leave_request_owned_row';
export const PP_LOCK_LEAVE_POLICY_ASSIGNMENT_ROW = 'pp_lock_leave_policy_assignment_row';
export const PP_LOCK_OVERTIME_REQUEST_ROW = 'pp_lock_overtime_request_row';
export const PP_LOCK_OVERTIME_ENGAGEMENT_ROW = 'pp_lock_overtime_engagement_row';
export const PP_LOCK_PAYROLL_BATCH_SHARE = 'pp_lock_payroll_batch_share';
export const PP_LOCK_PAYROLL_RUN_COMPANY_ROW = 'pp_lock_payroll_run_company_row';

export const PP_LOCK_TABLE_PAYROLL_ADDON = 'pp_lock_table_payroll_addon';
export const PP_LOCK_TABLE_BENEFIT_PAYROLL = 'pp_lock_table_benefit_payroll';
export const PP_LOCK_TABLE_EXPENSE_APPROVAL = 'pp_lock_table_expense_approval';
export const PP_LOCK_TABLE_EXPENSE_RECORD = 'pp_lock_table_expense_record';
export const PP_LOCK_TABLE_FINAL_PAY_TERMINAL = 'pp_lock_table_final_pay_terminal';
export const PP_LOCK_TABLE_RECEIPTS = 'pp_lock_table_receipts';
export const PP_LOCK_TABLE_FINAL_PAY_RUN = 'pp_lock_table_final_pay_run';
export const PP_LOCK_TABLE_FINAL_PAY_SETTLEMENT = 'pp_lock_table_final_pay_settlement';
export const PP_LOCK_TABLE_LIFECYCLE_COMMAND = 'pp_lock_table_lifecycle_command';
export const PP_LOCK_TABLE_LEGACY_ACCESS = 'pp_lock_table_legacy_access';
export const PP_LOCK_TABLE_PACKAGE_OBLIGATION = 'pp_lock_table_package_obligation';
export const PP_LOCK_TABLE_RECEIPTS_READ = 'pp_lock_table_receipts_read';
export const PP_LOCK_TABLE_PROJECT_STARTUP = 'pp_lock_table_project_startup';
export const PP_LOCK_TABLE_QUEUED_AUTHORITY = 'pp_lock_table_queued_authority';
export const PP_LOCK_TABLE_TALENT_PACKAGE = 'pp_lock_table_talent_package';
export const PP_LOCK_TABLE_BENEFITS_PEOPLE_SOURCE = 'pp_lock_table_benefits_people_source';
export const PP_LOCK_WORKFORCE_SOURCES_SRE = 'pp_lock_workforce_sources_sre';
export const PP_LOCK_EXPENSE_AI_POLICY_ROW = 'pp_lock_expense_ai_policy_row';
export const PP_LOCK_HIRE_COMMAND_RECEIPTS_SRE = 'pp_lock_hire_command_receipts_sre';
export const PP_LOCK_LEGAL_EXPENSE_SOURCES_SRE = 'pp_lock_legal_expense_sources_sre';
export const PP_LOCK_WORKFORCE_EMPLOYEES_SHARE = 'pp_lock_workforce_employees_share';
export const PP_LOCK_LEGAL_PEOPLE_SHARE = 'pp_lock_legal_people_share';
export const PP_LOCK_LEGAL_APPROVALS_SRE = 'pp_lock_legal_approvals_sre';
export const PP_LOCK_ASSIGNMENT_SHARE = 'pp_lock_assignment_share';
export const PP_LOCK_HR_PEOPLE_SHARE = 'pp_lock_hr_people_share';
export const PP_LOCK_TABLE_TALENT_HIRE_PEOPLE_SOURCE = 'pp_lock_table_talent_hire_people_source';

export const PP_TX_SERIALIZABLE_BEGIN = 'pp_tx_serializable_begin';
export const PP_TX_REPEATABLE_READ_BEGIN = 'pp_tx_repeatable_read_begin';
export const PP_TX_COMMIT = 'pp_tx_commit';
export const PP_TX_ROLLBACK = 'pp_tx_rollback';
