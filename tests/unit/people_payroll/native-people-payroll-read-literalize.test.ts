import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');

// Lane521 literalize-first round 2: the seven largest remaining prod consumers
// of the people-payroll read bridge name their read kinds as string literals.
// Each deleted bridge constant below had this file as its sole prod consumer
// (path-resolved census); the kind literal stays byte-identical for the Rust
// read registry. PAYROLL_RECOMMENDED_LEAVE (r70) and TECH_GRANT_USER_IS_PERSON /
// TECH_REVIEWER_IS_PERSON (r66) were the lane507-kept constants: their sole
// consumers are literalized here, so they are deleted with the rest.
const literalized: Array<[string, string, string]> = [
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_ATTACH_ADVANCE_SCOPE', 'people_payroll_rd_attach_advance_scope'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_ATTACH_CASE_SCOPE', 'people_payroll_rd_attach_case_scope'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_ATTACH_FINAL_PAY_SCOPE', 'people_payroll_rd_attach_final_pay_scope'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_ATTACH_PERSON_BRANCH', 'people_payroll_rd_attach_person_branch'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_ATTACH_TASK_SCOPE', 'people_payroll_rd_attach_task_scope'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_BENEFIT_ACTIVE_PERSON', 'people_payroll_rd_benefit_active_person'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_BENEFIT_READ_IMAGE', 'people_payroll_rd_benefit_read_image'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_BENEFIT_SOURCE_WITNESS', 'people_payroll_rd_benefit_source_witness'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_EXEC_PREVIEW_ASSIGNMENT', 'people_payroll_rd_exec_preview_assignment'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_EXEC_REPORT_ACCESS', 'people_payroll_rd_exec_report_access'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_HR_ACTIVE_CALENDARS', 'people_payroll_rd_hr_active_calendars'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_HR_ACTIVE_POLICIES', 'people_payroll_rd_hr_active_policies'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_HR_ASSIGNMENTS', 'people_payroll_rd_hr_assignments'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_HR_FUTURE_LEAVES', 'people_payroll_rd_hr_future_leaves'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_HR_HOLIDAYS', 'people_payroll_rd_hr_holidays'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_IAM_ACCESS_PACKAGE', 'people_payroll_rd_iam_access_package'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_IAM_ASSIGNMENT_ACTIVE', 'people_payroll_rd_iam_assignment_active'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_IAM_CASE_GRANTS', 'people_payroll_rd_iam_case_grants'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_IAM_CASE_IMAGE', 'people_payroll_rd_iam_case_image'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_IAM_CASE_KIND_COMPANY', 'people_payroll_rd_iam_case_kind_company'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_IAM_CASE_KIND_ID', 'people_payroll_rd_iam_case_kind_id'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_IAM_ORG_POSITION', 'people_payroll_rd_iam_org_position'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_IAM_PACKAGE_REVISIONS', 'people_payroll_rd_iam_package_revisions'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_IAM_POSITION_PACKAGE', 'people_payroll_rd_iam_position_package'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_PERSON_LEGAL_NAME', 'people_payroll_rd_person_legal_name'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_PROJECT_ACTIVE_SOURCES', 'people_payroll_rd_project_active_sources'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_PROJECT_ENGAGEMENTS', 'people_payroll_rd_project_engagements'],
  ['pp-read-tail-r69-native.ts', 'PEOPLE_PAYROLL_RD_PROJECT_PEOPLE', 'people_payroll_rd_project_people'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_CAPACITY', 'people_payroll_rd_roster_capacity'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_DATA_ASSIGNMENT', 'people_payroll_rd_roster_data_assignment'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_DATA_ASSIGNMENTS', 'people_payroll_rd_roster_data_assignments'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_DATA_HISTORY', 'people_payroll_rd_roster_data_history'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_DATA_REQUESTS', 'people_payroll_rd_roster_data_requests'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_DATA_SHIFTS', 'people_payroll_rd_roster_data_shifts'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_DATA_TEMPLATES', 'people_payroll_rd_roster_data_templates'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_DATA_WEEKS', 'people_payroll_rd_roster_data_weeks'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_ISSUE_TIME', 'people_payroll_rd_roster_issue_time'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_LEAVE_ISSUE', 'people_payroll_rd_roster_leave_issue'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_NOTICE', 'people_payroll_rd_roster_notice'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_OVERLAP_ISSUE', 'people_payroll_rd_roster_overlap_issue'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_PARTICIPANTS', 'people_payroll_rd_roster_participants'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_REQUEST', 'people_payroll_rd_roster_request'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_REQUEST_PENDING', 'people_payroll_rd_roster_request_pending'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_SHIFT', 'people_payroll_rd_roster_shift'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_SHIFTS_ACTIVE', 'people_payroll_rd_roster_shifts_active'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_SHIFTS_ACTIVE_ORDER', 'people_payroll_rd_roster_shifts_active_order'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_TEMPLATE', 'people_payroll_rd_roster_template'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_TEMPLATE_ACTIVE', 'people_payroll_rd_roster_template_active'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_TIMES', 'people_payroll_rd_roster_times'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_TIMEZONE', 'people_payroll_rd_roster_timezone'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_WEEK', 'people_payroll_rd_roster_week'],
  ['people-roster.ts', 'PEOPLE_PAYROLL_RD_ROSTER_WEEK_EXISTS', 'people_payroll_rd_roster_week_exists'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_HR_ENGAGEMENT_ID_COMPANY_EXISTS', 'people_payroll_rd_hr_engagement_id_company_exists'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_ACCRUAL_COMPANIES', 'people_payroll_rd_leave_accrual_companies'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_BALANCE_EFFECT', 'people_payroll_rd_leave_balance_effect'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_CALENDAR_EXISTS', 'people_payroll_rd_leave_calendar_exists'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_NORMALIZE_LEGACY', 'people_payroll_rd_leave_normalize_legacy'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_POLICY_VERSION_ROW', 'people_payroll_rd_leave_policy_version_row'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_PREVIEW_TYPE', 'people_payroll_rd_leave_preview_type'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_1', 'people_payroll_rd_leave_report_1'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_10', 'people_payroll_rd_leave_report_10'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_11', 'people_payroll_rd_leave_report_11'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_12', 'people_payroll_rd_leave_report_12'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_13', 'people_payroll_rd_leave_report_13'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_14', 'people_payroll_rd_leave_report_14'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_15', 'people_payroll_rd_leave_report_15'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_2', 'people_payroll_rd_leave_report_2'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_3', 'people_payroll_rd_leave_report_3'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_4', 'people_payroll_rd_leave_report_4'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_5', 'people_payroll_rd_leave_report_5'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_6', 'people_payroll_rd_leave_report_6'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_7', 'people_payroll_rd_leave_report_7'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_8', 'people_payroll_rd_leave_report_8'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REPORT_9', 'people_payroll_rd_leave_report_9'],
  ['leave-self-service.ts', 'PEOPLE_PAYROLL_RD_LEAVE_TYPE_ID_COMPANY_EXISTS', 'people_payroll_rd_leave_type_id_company_exists'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_EXISTING', 'people_payroll_rd_expense_ai_existing'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_LEASE', 'people_payroll_rd_expense_ai_lease'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_PROPOSALS', 'people_payroll_rd_expense_ai_proposals'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_PROPOSAL_ROW', 'people_payroll_rd_expense_ai_proposal_row'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_QUEUED', 'people_payroll_rd_expense_ai_queued'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_DECISIONS', 'people_payroll_rd_expense_decisions'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PEOPLE_OPTIONS', 'people_payroll_rd_expense_people_options'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_CASE_ACTIVE', 'people_payroll_rd_lifecycle_case_active'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_COMPENSATION_EXISTS', 'people_payroll_rd_lifecycle_compensation_exists'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_JOB_SAVED', 'people_payroll_rd_lifecycle_job_saved'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_PRIOR_POLICY', 'people_payroll_rd_lifecycle_prior_policy'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_TECH_ACTIVE_APPLICATIONS', 'people_payroll_rd_tech_active_applications'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_TECH_APPLICATIONS', 'people_payroll_rd_tech_applications'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_TECH_DUE_OPERATIONS', 'people_payroll_rd_tech_due_operations'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_TECH_ENGAGEMENT', 'people_payroll_rd_tech_engagement'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_TECH_GRANT_USER_IS_PERSON', 'people_payroll_rd_tech_grant_user_is_person'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_TECH_PACKAGE_REVISION', 'people_payroll_rd_tech_package_revision'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_TECH_PERSON_IN_PROGRESS', 'people_payroll_rd_tech_person_in_progress'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_TECH_POSITION_PACKAGE', 'people_payroll_rd_tech_position_package'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_TECH_RESTORATION_PLACEMENT', 'people_payroll_rd_tech_restoration_placement'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_TECH_RESTORED_PLACEMENT', 'people_payroll_rd_tech_restored_placement'],
  ['pp-read-tail-r66-native.ts', 'PEOPLE_PAYROLL_RD_TECH_REVIEWER_IS_PERSON', 'people_payroll_rd_tech_reviewer_is_person'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_ACCESS_PACKAGES', 'people_payroll_rd_lifecycle_access_packages'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_ACTIVE_CASE', 'people_payroll_rd_lifecycle_active_case'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_ACTIVE_PEOPLE', 'people_payroll_rd_lifecycle_active_people'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_CASE_ROW', 'people_payroll_rd_lifecycle_case_row'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_DIRECTORY_OPERATIONS', 'people_payroll_rd_lifecycle_directory_operations'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_ENGAGEMENT_PERSON', 'people_payroll_rd_lifecycle_engagement_person'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_ENGAGEMENT_STATUS', 'people_payroll_rd_lifecycle_engagement_status'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_GPO_JOBS', 'people_payroll_rd_lifecycle_gpo_jobs'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_LEGACY_CASE_ROW', 'people_payroll_rd_lifecycle_legacy_case_row'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_MANAGER_USER', 'people_payroll_rd_lifecycle_manager_user'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_PACKAGE_ENGAGEMENTS', 'people_payroll_rd_lifecycle_package_engagements'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_PACKAGE_REVISIONS', 'people_payroll_rd_lifecycle_package_revisions'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_PACKAGE_ROW', 'people_payroll_rd_lifecycle_package_row'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_POSITION_PACKAGE', 'people_payroll_rd_lifecycle_position_package'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_POSITION_TASK', 'people_payroll_rd_lifecycle_position_task'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_REVISION_DEFINITION', 'people_payroll_rd_lifecycle_revision_definition'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_ROSTER', 'people_payroll_rd_lifecycle_roster'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_SETTINGS', 'people_payroll_rd_lifecycle_settings'],
  ['people-lifecycle.ts', 'PEOPLE_PAYROLL_RD_LIFECYCLE_SETTINGS_DEFINITION', 'people_payroll_rd_lifecycle_settings_definition'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_ACCOUNTS', 'people_payroll_rd_expense_accounts'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_ATTACHMENTS_CLAIM_CURRENT', 'people_payroll_rd_expense_attachments_claim_v2'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_ATTACHMENTS_CLAIM_LEGACY', 'people_payroll_rd_expense_attachments_claim_v1'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_ATTACHMENTS_PAYMENT_BOUND', 'people_payroll_rd_expense_attachments_payment_bound'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_ATTACHMENTS_PAYMENT_DRAFT', 'people_payroll_rd_expense_attachments_payment_draft'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_ATTACHMENTS_PAYMENT_LEGACY', 'people_payroll_rd_expense_attachments_payment_v1'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_BY_ID', 'people_payroll_rd_expense_by_id'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_CLAIM_JOURNAL', 'people_payroll_rd_expense_claim_journal'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_CLAIM_LINK', 'people_payroll_rd_expense_claim_link'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_CLAIM_LINK_DRAFT', 'people_payroll_rd_expense_claim_link_draft'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_HISTORY', 'people_payroll_rd_expense_history'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_OPEN_PERIODS', 'people_payroll_rd_expense_open_periods'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYEES', 'people_payroll_rd_expense_payees'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENTS', 'people_payroll_rd_expense_payments'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_DRAFTS', 'people_payroll_rd_expense_payment_drafts'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_POSTING_MAPPING', 'people_payroll_rd_expense_posting_mapping'],
  ['expenses.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_TREASURY_AUTHORITY', 'people_payroll_rd_expense_treasury_authority'],
  ['pp-read-tail-r70-org-native.ts', 'PEOPLE_PAYROLL_RD_IAM_PERSON_COMPANY_USER', 'people_payroll_rd_iam_person_company_user'],
  ['pp-read-tail-r70-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_CHANNEL_MEMBER', 'people_payroll_rd_org_channel_member'],
  ['pp-read-tail-r70-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_DEPARTMENT_POWER_KINDS', 'people_payroll_rd_org_department_power_kinds'],
  ['pp-read-tail-r70-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_DIRECTORY_PERSON', 'people_payroll_rd_org_directory_person'],
  ['pp-read-tail-r70-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_LEAVE_DEFAULT_CATALOG', 'people_payroll_rd_org_leave_default_catalog'],
  ['pp-read-tail-r70-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_LEVEL_POLICY', 'people_payroll_rd_org_level_policy'],
  ['pp-read-tail-r70-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_PAYROLL_PEOPLE_ROWS', 'people_payroll_rd_org_payroll_people_rows'],
  ['pp-read-tail-r70-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_POSITION_PACKAGES_BY_PACKAGE', 'people_payroll_rd_org_position_packages_by_package'],
  ['pp-read-tail-r70-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_POSITION_PACKAGES_BY_POSITION', 'people_payroll_rd_org_position_packages_by_position'],
  ['pp-read-tail-r70-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_ROSTER_ESCALATION_DEPARTMENTS', 'people_payroll_rd_org_roster_escalation_departments'],
  ['pp-read-tail-r70-org-native.ts', 'PEOPLE_PAYROLL_RD_TECH_VERIFIED_USERS', 'people_payroll_rd_tech_verified_users'],
];

describe('People Payroll lane521 literalized read kinds', () => {
  test('consumers name the literal kind and the bridge no longer exports the constant', () => {
    const bridge = src('native-people-payroll-read.ts');
    for (const [file, name, literal] of literalized) {
      const text = src(file);
      expect(text, `${file} ${name} literal`).toContain(`'${literal}'`);
      expect(text, `${file} ${name} identifier removed`).not.toMatch(new RegExp(`\\b${name}\\b`));
      expect(bridge, `${name} bridge export removed`).not.toContain(`export const ${name} = '`);
    }
    // lane655: retired r70 wrappers are deleted (zero prod consumers);
    // their kind literals remain only in the Rust read registry.
    for (const kind of [
      'people_payroll_rd_lifecycle_prior_policy', 'people_payroll_rd_org_active_engagement_count_scope',
      'people_payroll_rd_org_active_engagement_department', 'people_payroll_rd_org_authority_people',
      'people_payroll_rd_org_manager_level_probe', 'people_payroll_rd_payroll_recommended_leave',
    ]) {
      expect(src('pp-read-tail-r70-org-native.ts'), kind).not.toContain(`'${kind}'`);
      expect(src('native_read_sql.rs'), kind).toContain(`"${kind}"`);
    }
  });

  test('the import-only PERSON_EMAIL_LINKED constant had no prod use and is deleted', () => {
    expect(src('pp-read-tail-r69-native.ts')).not.toMatch(/\bPEOPLE_PAYROLL_RD_PERSON_EMAIL_LINKED\b/);
    expect(src('native-people-payroll-read.ts')).not.toContain("export const PEOPLE_PAYROLL_RD_PERSON_EMAIL_LINKED = '");
  });

  test('the EXPENSE_PAYMENT_CLAIM_INVOICE constant is deleted once both prod consumers literalize (lane588)', () => {
    expect(src('expenses.ts')).toContain("'people_payroll_rd_expense_payment_claim_invoice'");
    expect(src('native-people-payroll-read.ts')).not.toContain("export const PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CLAIM_INVOICE = '");
    expect(src('expense-payments.ts')).toContain("'people_payroll_rd_expense_payment_claim_invoice'");
    expect(src('expense-payments.ts')).not.toMatch(/\bPEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CLAIM_INVOICE\b/);
  });
});

// Lane533 literalize-first round 3: the next seven largest prod consumers
// (16/16/16/14/14/13/12 consts, path-resolved census over modules/**) name
// their read kinds as string literals; each deleted bridge constant below
// had that file as its sole prod consumer. The two remaining shared
// constants (CALENDAR_ABSENCE_WITNESS, RECORDS_REQUEST_LEGAL_NAMES_ANY)
// and EXPENSE_PAYMENT_CLAIM_INVOICE stay: they still have prod consumers.
const literalized533: Array<[string, string, string]> = [
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_APPROVED_LEAVE_DURATION_BRANCH', 'people_payroll_rd_exec_metric_approved_leave_duration_branch'],
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_APPROVED_LEAVE_DURATION_DEFAULT', 'people_payroll_rd_exec_metric_approved_leave_duration_default'],
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_APPROVED_LEAVE_DURATION_DEPARTMENT', 'people_payroll_rd_exec_metric_approved_leave_duration_department'],
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_AUTHORIZED_OVERTIME_DURATION_BRANCH', 'people_payroll_rd_exec_metric_authorized_overtime_duration_branch'],
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_AUTHORIZED_OVERTIME_DURATION_DEFAULT', 'people_payroll_rd_exec_metric_authorized_overtime_duration_default'],
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_AUTHORIZED_OVERTIME_DURATION_DEPARTMENT', 'people_payroll_rd_exec_metric_authorized_overtime_duration_department'],
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_HEADCOUNT_BRANCH', 'people_payroll_rd_exec_metric_headcount_branch'],
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_HEADCOUNT_DEFAULT', 'people_payroll_rd_exec_metric_headcount_default'],
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_HEADCOUNT_DEPARTMENT', 'people_payroll_rd_exec_metric_headcount_department'],
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_HEADCOUNT_LEVEL', 'people_payroll_rd_exec_metric_headcount_level'],
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_PAYROLL_SUMMARY_DEFAULT', 'people_payroll_rd_exec_metric_payroll_summary_default'],
  ['executive-metric-projections.ts', 'PEOPLE_PAYROLL_RD_EXEC_METRIC_PAYROLL_SUMMARY_MONTH', 'people_payroll_rd_exec_metric_payroll_summary_month'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_DEV_EXPENSE_HR', 'people_payroll_rd_financial_product_entry_dev_expense_hr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_DEV_EXPENSE_NOHR', 'people_payroll_rd_financial_product_entry_dev_expense_nohr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_DEV_PAYROLL_HR', 'people_payroll_rd_financial_product_entry_dev_payroll_hr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_DEV_PAYROLL_NOHR', 'people_payroll_rd_financial_product_entry_dev_payroll_nohr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_BUILT_EXPENSE_HR', 'people_payroll_rd_financial_product_entry_prod_built_expense_hr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_BUILT_EXPENSE_NOHR', 'people_payroll_rd_financial_product_entry_prod_built_expense_nohr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_BUILT_PAYROLL_HR', 'people_payroll_rd_financial_product_entry_prod_built_payroll_hr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_BUILT_PAYROLL_NOHR', 'people_payroll_rd_financial_product_entry_prod_built_payroll_nohr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_ENG_EXPENSE_HR', 'people_payroll_rd_financial_product_entry_prod_eng_expense_hr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_ENG_EXPENSE_NOHR', 'people_payroll_rd_financial_product_entry_prod_eng_expense_nohr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_ENG_PAYROLL_HR', 'people_payroll_rd_financial_product_entry_prod_eng_payroll_hr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_ENG_PAYROLL_NOHR', 'people_payroll_rd_financial_product_entry_prod_eng_payroll_nohr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_UNBUILT_EXPENSE_HR', 'people_payroll_rd_financial_product_entry_prod_unbuilt_expense_hr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_UNBUILT_EXPENSE_NOHR', 'people_payroll_rd_financial_product_entry_prod_unbuilt_expense_nohr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_UNBUILT_PAYROLL_HR', 'people_payroll_rd_financial_product_entry_prod_unbuilt_payroll_hr'],
  ['financial-product-entry.ts', 'PEOPLE_PAYROLL_RD_FINANCIAL_PRODUCT_ENTRY_PROD_UNBUILT_PAYROLL_NOHR', 'people_payroll_rd_financial_product_entry_prod_unbuilt_payroll_nohr'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_EDIT_ROW', 'people_payroll_rd_adj_edit_row'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_INPUTS_ENGAGEMENT', 'people_payroll_rd_adj_inputs_engagement'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_INPUTS_ROW', 'people_payroll_rd_adj_inputs_row'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_ORIGINAL_ITEM', 'people_payroll_rd_adj_original_item'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_ORIGINAL_RUN', 'people_payroll_rd_adj_original_run'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_ORIGINAL_SLIPS', 'people_payroll_rd_adj_original_slips'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_PANEL_ADJUSTMENTS', 'people_payroll_rd_adj_panel_adjustments'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_PANEL_REVISIONS', 'people_payroll_rd_adj_panel_revisions'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_PANEL_RUN', 'people_payroll_rd_adj_panel_run'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_PANEL_SOURCE', 'people_payroll_rd_adj_panel_source'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_PANEL_TIME_OPTIONS', 'people_payroll_rd_adj_panel_time_options'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_PRIOR_ADJUSTMENTS', 'people_payroll_rd_adj_prior_adjustments'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_SOURCE_FRESH_ROW', 'people_payroll_rd_adj_source_fresh_row'],
  ['payroll-adjustments.ts', 'PEOPLE_PAYROLL_RD_ADJ_TIME_SOURCES', 'people_payroll_rd_adj_time_sources'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_ASSESSMENTS', 'people_payroll_rd_evaluation_assessments'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_COMPENSATION_DRAFT', 'people_payroll_rd_evaluation_compensation_draft'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_COMPENSATION_DRAFT_BY_ID', 'people_payroll_rd_evaluation_compensation_draft_by_id'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_DEFINITIONS', 'people_payroll_rd_evaluation_definitions'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_DETAIL_EVIDENCE', 'people_payroll_rd_evaluation_detail_evidence'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_DETAIL_HISTORY', 'people_payroll_rd_evaluation_detail_history'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_DETAIL_SALARY', 'people_payroll_rd_evaluation_detail_salary'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_ENGAGEMENT', 'people_payroll_rd_evaluation_engagement'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_EVIDENCE_BY_ID', 'people_payroll_rd_evaluation_evidence_by_id'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_EVIDENCE_PROJECTION', 'people_payroll_rd_evaluation_evidence_projection'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_LAST_RUN', 'people_payroll_rd_evaluation_last_run'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVAL_DETAIL_SALARY', 'people_payroll_rd_eval_detail_salary'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVAL_DRAFT_WAGES', 'people_payroll_rd_eval_draft_wages'],
  ['people-evaluation.ts', 'PEOPLE_PAYROLL_RD_EVAL_WORKSPACE_WAGES', 'people_payroll_rd_eval_workspace_wages'],
  ['pp-read-tail-r71-org-native.ts', 'PEOPLE_PAYROLL_RD_IAM_LIFECYCLE_CASES_HR', 'people_payroll_rd_iam_lifecycle_cases_hr'],
  ['pp-read-tail-r71-org-native.ts', 'PEOPLE_PAYROLL_RD_IAM_LIFECYCLE_CASES_RESTRICTED', 'people_payroll_rd_iam_lifecycle_cases_restricted'],
  ['pp-read-tail-r71-org-native.ts', 'PEOPLE_PAYROLL_RD_IAM_LIFECYCLE_CLEARANCE_OWNERS', 'people_payroll_rd_iam_lifecycle_clearance_owners'],
  ['pp-read-tail-r71-org-native.ts', 'PEOPLE_PAYROLL_RD_IAM_LIFECYCLE_LINKED_ACCOUNTS', 'people_payroll_rd_iam_lifecycle_linked_accounts'],
  ['pp-read-tail-r71-org-native.ts', 'PEOPLE_PAYROLL_RD_IAM_LIFECYCLE_PREPARATION', 'people_payroll_rd_iam_lifecycle_preparation'],
  ['pp-read-tail-r71-org-native.ts', 'PEOPLE_PAYROLL_RD_IAM_SERVICE_PEOPLE_SCOPE', 'people_payroll_rd_iam_service_people_scope'],
  ['pp-read-tail-r71-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_AUTHORITY_SEAT_OVERVIEW', 'people_payroll_rd_org_authority_seat_overview'],
  ['pp-read-tail-r71-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_ENGAGEMENT_ACTIVE_LEVEL_ABSENT', 'people_payroll_rd_org_engagement_active_level_absent'],
  ['pp-read-tail-r71-org-native.ts', 'PEOPLE_PAYROLL_RD_ORG_POSITION_PACKAGE_BY_POSITION', 'people_payroll_rd_org_position_package_by_position'],
  ['record-purchases.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_NOTIFICATION_ADVANCE_AUTHORIZED', 'people_payroll_rd_payroll_notification_advance_authorized'],
  ['record-purchases.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_NOTIFICATION_ADVANCE_DENIED', 'people_payroll_rd_payroll_notification_advance_denied'],
  ['record-purchases.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_NOTIFICATION_CORRECTION_AUTHORIZED', 'people_payroll_rd_payroll_notification_correction_authorized'],
  ['record-purchases.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_NOTIFICATION_CORRECTION_DENIED', 'people_payroll_rd_payroll_notification_correction_denied'],
  ['record-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_WORK_SOURCE_MANAGE_AUTH_IAM_AUTH_FRAG', 'people_payroll_rd_people_work_source_manage_auth_iam_auth_frag'],
  ['record-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_WORK_SOURCE_MANAGE_AUTH_IAM_DENIED_FRAG', 'people_payroll_rd_people_work_source_manage_auth_iam_denied_frag'],
  ['record-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_WORK_SOURCE_MANAGE_DENIED_IAM_AUTH_FRAG', 'people_payroll_rd_people_work_source_manage_denied_iam_auth_frag'],
  ['record-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_WORK_SOURCE_MANAGE_DENIED_IAM_DENIED_FRAG', 'people_payroll_rd_people_work_source_manage_denied_iam_denied_frag'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_GUARD_WORKFORCE_FLOW_SOURCE_EVIDENCE_AUTH_HR', 'pp_guard_workforce_flow_source_evidence_auth_hr'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_GUARD_WORKFORCE_FLOW_SOURCE_EVIDENCE_AUTH_NOHR', 'pp_guard_workforce_flow_source_evidence_auth_nohr'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_GUARD_WORKFORCE_FLOW_SOURCE_EVIDENCE_NOAUTH_HR', 'pp_guard_workforce_flow_source_evidence_noauth_hr'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_GUARD_WORKFORCE_FLOW_SOURCE_EVIDENCE_NOAUTH_NOHR', 'pp_guard_workforce_flow_source_evidence_noauth_nohr'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_GUARD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_AUTH_HR', 'pp_guard_workforce_flow_source_noevidence_auth_hr'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_GUARD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_AUTH_NOHR', 'pp_guard_workforce_flow_source_noevidence_auth_nohr'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_GUARD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_NOAUTH_HR', 'pp_guard_workforce_flow_source_noevidence_noauth_nohr'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_GUARD_WORKFORCE_FLOW_SOURCE_NOEVIDENCE_NOAUTH_NOHR', 'pp_guard_workforce_flow_source_noevidence_noauth_nohr'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_FLOW_ASSIGN_RECEIPT', 'people_payroll_rd_workforce_flow_assign_receipt'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_RECORD_LEAVE_PURCHASED_FRAG', 'people_payroll_rd_workforce_record_leave_purchased_frag'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_RECORD_LEAVE_UNPURCHASED_FRAG', 'people_payroll_rd_workforce_record_leave_unpurchased_frag'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_RECORD_OVERTIME_PURCHASED_FRAG', 'people_payroll_rd_workforce_record_overtime_purchased_frag'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_RECORD_OVERTIME_UNPURCHASED_FRAG', 'people_payroll_rd_workforce_record_overtime_unpurchased_frag'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_RECORD_TIME_PURCHASED_FRAG', 'people_payroll_rd_workforce_record_time_purchased_frag'],
  ['workforce-record-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_RECORD_TIME_UNPURCHASED_FRAG', 'people_payroll_rd_workforce_record_time_unpurchased_frag'],
];

describe('People Payroll lane533 literalized read kinds', () => {
  test('consumers name the literal kind and the bridge no longer exports the constant', () => {
    const bridge = src('native-people-payroll-read.ts');
    for (const [file, name, literal] of literalized533) {
      const text = src(file);
      expect(text, `${file} ${name} literal`).toContain(`'${literal}'`);
      expect(text, `${file} ${name} identifier removed`).not.toMatch(new RegExp(`\\b${name}\\b`));
      expect(bridge, `${name} bridge export removed`).not.toContain(`export const ${name} = '`);
    }
    // Retired workspace-record gates are deleted (zero prod consumers);
    // their kind literals remain only in the Rust read registry.
    for (const kind of [
      'people_payroll_rd_payroll_record_actual', 'people_payroll_rd_payroll_record_allowed_read_auth_frag', 'people_payroll_rd_payroll_record_allowed_read_denied_frag',
      'people_payroll_rd_people_record_actual', 'people_payroll_rd_people_record_allowed_manage_auth_enforced_frag', 'people_payroll_rd_people_record_allowed_manage_auth_other_frag',
      'people_payroll_rd_people_record_allowed_manage_denied_enforced_frag', 'people_payroll_rd_people_record_allowed_manage_denied_other_frag',
    ]) {
      expect(src('record-purchases.ts'), kind).not.toContain(`'${kind}'`);
      expect(src('native_read_sql.rs'), kind).toContain(`"${kind}"`);
    }
    expect(src('workforce-record-purchases.ts'), 'people_payroll_rd_workforce_record_actual').not.toContain(`'people_payroll_rd_workforce_record_actual'`);
    expect(src('native_read_sql.rs'), 'people_payroll_rd_workforce_record_actual').toContain(`"people_payroll_rd_workforce_record_actual"`);
    // lane655: retired r71 wrappers are deleted (zero prod consumers);
    // their kind literals remain only in the Rust read registry.
    for (const kind of [
      'people_payroll_rd_org_active_reservation_department', 'people_payroll_rd_org_level_policy_version',
      'people_payroll_rd_org_manager_level_compare', 'people_payroll_rd_org_roster_notify_managers',
    ]) {
      expect(src('pp-read-tail-r71-org-native.ts'), kind).not.toContain(`'${kind}'`);
      expect(src('native_read_sql.rs'), kind).toContain(`"${kind}"`);
    }
  });
});

// Lane543 literalize-first round 4: the next eight largest prod consumers
// (11/10/10/9/9/8/7/7 consts, path-resolved census over modules/** with
// 133 bridge importers) name their read kinds as string literals; each
// deleted bridge constant below had that file as its sole prod consumer.
// PEOPLE_PAYROLL_RD_PEOPLE_REFERENCE_ROWS was import-only in
// people-purchases.ts (no prod use) and is deleted with the rest. The
// shared constants EXPENSE_PAYMENT_CLAIM_INVOICE,
// CALENDAR_ABSENCE_WITNESS and RECORDS_REQUEST_LEGAL_NAMES_ANY stay:
// they still have prod consumers.
const literalized543: Array<[string, string, string]> = [
  ['pp-read-tail-r26-native.ts', 'PEOPLE_PAYROLL_RD_OVERTIME_ELIGIBILITY', 'people_payroll_rd_overtime_eligibility'],
  ['pp-read-tail-r26-native.ts', 'PEOPLE_PAYROLL_RD_OVERTIME_OVERLAP', 'people_payroll_rd_overtime_overlap'],
  ['pp-read-tail-r26-native.ts', 'PEOPLE_PAYROLL_RD_OVERTIME_PREVIEW_TIME', 'people_payroll_rd_overtime_preview_time'],
  ['pp-read-tail-r26-native.ts', 'PEOPLE_PAYROLL_RD_OVERTIME_RECORD', 'people_payroll_rd_overtime_record'],
  ['pp-read-tail-r26-native.ts', 'PEOPLE_PAYROLL_RD_OVERTIME_REVIEWER', 'people_payroll_rd_overtime_reviewer'],
  ['pp-read-tail-r26-native.ts', 'PEOPLE_PAYROLL_RD_OVERTIME_ROSTER_SHIFT_EFFECT', 'people_payroll_rd_overtime_roster_shift_effect'],
  ['pp-read-tail-r26-native.ts', 'PEOPLE_PAYROLL_RD_OVERTIME_TIME_CONFLICT', 'people_payroll_rd_overtime_time_conflict'],
  ['pp-read-tail-r26-native.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_CONTRACTOR_COUNT', 'people_payroll_rd_payroll_contractor_count'],
  ['pp-read-tail-r26-native.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_PENDING_TIME_COUNT', 'people_payroll_rd_payroll_pending_time_count'],
  ['pp-read-tail-r26-native.ts', 'PEOPLE_PAYROLL_RD_THAI_PAYROLL_PRIOR_ITEMS', 'people_payroll_rd_thai_payroll_prior_items'],
  ['pp-read-tail-r26-native.ts', 'PEOPLE_PAYROLL_RD_THAI_PAYROLL_PROFILE', 'people_payroll_rd_thai_payroll_profile'],
  ['attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_READ_HR_EVALUATION_ASSESSMENT', 'people_payroll_rd_attachment_read_hr_evaluation_assessment'],
  ['attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_READ_HR_PERSON', 'people_payroll_rd_attachment_read_hr_person'],
  ['attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_READ_OVERTIME_REQUEST', 'people_payroll_rd_attachment_read_overtime_request'],
  ['attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_READ_PAYROLL_ADVANCE', 'people_payroll_rd_attachment_read_payroll_advance'],
  ['attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_READ_PAYROLL_FINAL_PAY', 'people_payroll_rd_attachment_read_payroll_final_pay'],
  ['attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_READ_PAYROLL_RUN', 'people_payroll_rd_attachment_read_payroll_run'],
  ['attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_READ_PEOPLE_CLEARANCE_TASK', 'people_payroll_rd_attachment_read_people_clearance_task'],
  ['attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_READ_PEOPLE_LIFECYCLE_CASE', 'people_payroll_rd_attachment_read_people_lifecycle_case'],
  ['attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_READ_PEOPLE_PROVISION_OPERATION', 'people_payroll_rd_attachment_read_people_provision_operation'],
  ['attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_READ_TIME_ENTRY', 'people_payroll_rd_attachment_read_time_entry'],
  ['project-worker-startup-state.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_ACCOUNT_LEARN', 'people_payroll_rd_project_worker_account_learn'],
  ['project-worker-startup-state.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_ACCOUNT_PROJECTS', 'people_payroll_rd_project_worker_account_projects'],
  ['project-worker-startup-state.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_MARKED_LEARN', 'people_payroll_rd_project_worker_marked_learn'],
  ['project-worker-startup-state.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_MARKED_PROJECTS', 'people_payroll_rd_project_worker_marked_projects'],
  ['project-worker-startup-state.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_PERSON', 'people_payroll_rd_project_worker_person'],
  ['project-worker-startup-state.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_PERSON_USER', 'people_payroll_rd_project_worker_person_user'],
  ['project-worker-startup-state.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_PLACEMENTS_LEARN', 'people_payroll_rd_project_worker_placements_learn'],
  ['project-worker-startup-state.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_PLACEMENTS_PROJECTS', 'people_payroll_rd_project_worker_placements_projects'],
  ['project-worker-startup-state.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_STARTER_LEARN', 'people_payroll_rd_project_worker_starter_learn'],
  ['project-worker-startup-state.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_STARTER_PROJECTS', 'people_payroll_rd_project_worker_starter_projects'],
  ['people-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_CURRENT_ALLOWED_FRAG', 'people_payroll_rd_people_current_allowed_frag'],
  ['people-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_PREPARATION_SOURCE', 'people_payroll_rd_people_preparation_source'],
  ['people-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_PREPARATION_SOURCE_COMPLETE', 'people_payroll_rd_people_preparation_source_complete'],
  ['people-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_PREPARATION_TASK', 'people_payroll_rd_people_preparation_task'],
  ['people-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_SOURCE_COMPENSATION', 'people_payroll_rd_people_source_compensation'],
  ['people-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_SOURCE_ENGAGEMENT', 'people_payroll_rd_people_source_engagement'],
  ['people-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_SOURCE_LIFECYCLE', 'people_payroll_rd_people_source_lifecycle'],
  ['people-purchases.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_SOURCE_PERSON', 'people_payroll_rd_people_source_person'],
  ['workflow-document-sources.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_DOCUMENT_EXPENSE_OPEN', 'people_payroll_rd_document_expense_open'],
  ['workflow-document-sources.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_DOCUMENT_EXPENSE_SCOPED', 'people_payroll_rd_document_expense_scoped'],
  ['workflow-document-sources.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_DOCUMENT_LEAVE', 'people_payroll_rd_document_leave'],
  ['workflow-document-sources.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_DOCUMENT_PAGE_EXPENSE_OPEN', 'people_payroll_rd_document_page_expense_open'],
  ['workflow-document-sources.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_DOCUMENT_PAGE_EXPENSE_SCOPED', 'people_payroll_rd_document_page_expense_scoped'],
  ['workflow-document-sources.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_DOCUMENT_PAGE_LEAVE', 'people_payroll_rd_document_page_leave'],
  ['workflow-document-sources.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_DOCUMENT_PAGE_PAYROLL', 'people_payroll_rd_document_page_payroll'],
  ['workflow-document-sources.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_DOCUMENT_PAYROLL', 'people_payroll_rd_document_payroll'],
  ['workflow-document-sources.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_REFERENCE_PAYROLL', 'people_payroll_rd_workflow_reference_payroll'],
  ['project-worker-startup-entry.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_STARTUP_ENTRY_DEV_LEARN', 'people_payroll_rd_project_worker_startup_entry_dev_learn'],
  ['project-worker-startup-entry.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_STARTUP_ENTRY_DEV_PROJECTS', 'people_payroll_rd_project_worker_startup_entry_dev_projects'],
  ['project-worker-startup-entry.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_STARTUP_ENTRY_PROD_BUILT_LEARN', 'people_payroll_rd_project_worker_startup_entry_prod_built_learn'],
  ['project-worker-startup-entry.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_STARTUP_ENTRY_PROD_BUILT_PROJECTS', 'people_payroll_rd_project_worker_startup_entry_prod_built_projects'],
  ['project-worker-startup-entry.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_STARTUP_ENTRY_PROD_ENG_LEARN', 'people_payroll_rd_project_worker_startup_entry_prod_eng_learn'],
  ['project-worker-startup-entry.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_STARTUP_ENTRY_PROD_ENG_PROJECTS', 'people_payroll_rd_project_worker_startup_entry_prod_eng_projects'],
  ['project-worker-startup-entry.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_STARTUP_ENTRY_PROD_UNBUILT_LEARN', 'people_payroll_rd_project_worker_startup_entry_prod_unbuilt_learn'],
  ['project-worker-startup-entry.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_STARTUP_ENTRY_PROD_UNBUILT_PROJECTS', 'people_payroll_rd_project_worker_startup_entry_prod_unbuilt_projects'],
  ['expense-read.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AUDIT_ASSIGNMENT', 'people_payroll_rd_expense_audit_assignment'],
  ['expense-read.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_LEGACY_IDS', 'people_payroll_rd_expense_legacy_ids'],
  ['expense-read.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_LEGACY_VERSION_ROW', 'people_payroll_rd_expense_legacy_version_row'],
  ['expense-read.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PARTICIPANT', 'people_payroll_rd_expense_participant'],
  ['expense-read.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_VISIBLE_IDS', 'people_payroll_rd_expense_visible_ids'],
  ['expense-read.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_VISIBLE_LIST', 'people_payroll_rd_expense_visible_list'],
  ['expense-read.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_VISIBLE_ROW', 'people_payroll_rd_expense_visible_row'],
  ['project-worker-startup-jobs.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_ENGAGEMENT', 'people_payroll_rd_project_worker_engagement'],
  ['project-worker-startup-jobs.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_JOB_PREFLIGHT', 'people_payroll_rd_project_worker_job_preflight'],
  ['project-worker-startup-jobs.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_JOB_SOURCE', 'people_payroll_rd_project_worker_job_source'],
  ['project-worker-startup-jobs.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_JOB_STATUS', 'people_payroll_rd_project_worker_job_status'],
  ['project-worker-startup-jobs.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_RETAINED_LEARN', 'people_payroll_rd_project_worker_retained_learn'],
  ['project-worker-startup-jobs.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_RETAINED_PROJECTS', 'people_payroll_rd_project_worker_retained_projects'],
  ['project-worker-startup-jobs.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_TERMINAL', 'people_payroll_rd_project_worker_terminal'],
];

describe('People Payroll lane543 literalized read kinds', () => {
  test('consumers name the literal kind and the bridge no longer exports the constant', () => {
    const bridge = src('native-people-payroll-read.ts');
    for (const [file, name, literal] of literalized543) {
      const text = src(file);
      expect(text, `${file} ${name} literal`).toContain(`'${literal}'`);
      expect(text, `${file} ${name} identifier removed`).not.toMatch(new RegExp(`\\b${name}\\b`));
      expect(bridge, `${name} bridge export removed`).not.toContain(`export const ${name} = '`);
    }
  });

  test('the import-only PEOPLE_REFERENCE_ROWS constant had no prod use and is deleted', () => {
    expect(src('people-purchases.ts')).not.toMatch(/\bPEOPLE_PAYROLL_RD_PEOPLE_REFERENCE_ROWS\b/);
    expect(src('native-people-payroll-read.ts')).not.toContain("export const PEOPLE_PAYROLL_RD_PEOPLE_REFERENCE_ROWS = '");
  });

  test('the shared constants are deleted once all prod consumers literalize (lane597)', () => {
    const bridge = src('native-people-payroll-read.ts');
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_CALENDAR_ABSENCE_WITNESS = '");
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_RECORDS_REQUEST_LEGAL_NAMES_ANY = '");
  });
});

// Lane557 literalize-first round 5: the next eight largest clean prod consumers
// of the people-payroll read bridge name their read kinds as string literals.
// Files at the same tier whose constants are still imported or string-asserted
// by the read-tail dedupe tests (pp-read-tail-r53-native via r15/r53,
// department-override-facts via r23, base-attachment-purchases via r41,
// expense-purchases via r32) stay for a later round, as does expense-payments,
// the sole consumer of the kept PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CLAIM_INVOICE.
// The import-only PEOPLE_PAYROLL_RD_LEARNING_WORKER_PLACEMENT had no prod use
// and is deleted with its import name.
const literalized557: Array<[string, string, string]> = [
  ['addon-package-obligations.ts', 'PEOPLE_PAYROLL_RD_ADDON_EVIDENCE_EXPENSE', 'people_payroll_rd_addon_evidence_expense'],
  ['addon-package-obligations.ts', 'PEOPLE_PAYROLL_RD_ADDON_EVIDENCE_PAYROLL', 'people_payroll_rd_addon_evidence_payroll'],
  ['addon-package-obligations.ts', 'PEOPLE_PAYROLL_RD_ADDON_FACTS_EXPENSE', 'people_payroll_rd_addon_facts_expense'],
  ['addon-package-obligations.ts', 'PEOPLE_PAYROLL_RD_ADDON_FACTS_PAYROLL', 'people_payroll_rd_addon_facts_payroll'],
  ['addon-package-obligations.ts', 'PEOPLE_PAYROLL_RD_ADDON_RECEIPTS_EXPENSE', 'people_payroll_rd_addon_receipts_expense'],
  ['addon-package-obligations.ts', 'PEOPLE_PAYROLL_RD_ADDON_RECEIPTS_PAYROLL', 'people_payroll_rd_addon_receipts_payroll'],
  ['expense-ai.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_ACCOUNTS', 'people_payroll_rd_expense_ai_accounts'],
  ['expense-ai.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_PERIODS', 'people_payroll_rd_expense_ai_periods'],
  ['expense-ai.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_POLICY', 'people_payroll_rd_expense_ai_policy'],
  ['expense-ai.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_POLICY_VERSION', 'people_payroll_rd_expense_ai_policy_version'],
  ['expense-ai.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_QUOTA', 'people_payroll_rd_expense_ai_quota'],
  ['expense-ai.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AUTHORITY_PROBE', 'people_payroll_rd_expense_authority_probe'],
  ['worker-startup.ts', 'PEOPLE_PAYROLL_RD_WORKER_STARTUP_PEOPLE', 'people_payroll_rd_worker_startup_people'],
  ['worker-startup.ts', 'PEOPLE_PAYROLL_RD_WORKER_STARTUP_PLACEMENT_LEARN', 'people_payroll_rd_worker_startup_placement_learn'],
  ['worker-startup.ts', 'PEOPLE_PAYROLL_RD_WORKER_STARTUP_PLACEMENT_PROJECTS', 'people_payroll_rd_worker_startup_placement_projects'],
  ['worker-startup.ts', 'PEOPLE_PAYROLL_RD_WORKER_STARTUP_RECEIPT', 'people_payroll_rd_worker_startup_receipt'],
  ['worker-startup.ts', 'PEOPLE_PAYROLL_RD_WORKER_STARTUP_SOURCE_LEARN', 'people_payroll_rd_worker_startup_source_learn'],
  ['worker-startup.ts', 'PEOPLE_PAYROLL_RD_WORKER_STARTUP_SOURCE_PROJECTS', 'people_payroll_rd_worker_startup_source_projects'],
  ['attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_SOURCE_EXPENSE_CLAIM', 'people_payroll_rd_attachment_source_expense_claim'],
  ['attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_SOURCE_EXPENSE_PAYMENT', 'people_payroll_rd_attachment_source_expense_payment'],
  ['attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_SOURCE_PAYROLL_ADVANCE', 'people_payroll_rd_attachment_source_payroll_advance'],
  ['attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_SOURCE_PAYROLL_FINAL_PAY', 'people_payroll_rd_attachment_source_payroll_final_pay'],
  ['attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_SOURCE_PAYROLL_RUN', 'people_payroll_rd_attachment_source_payroll_run'],
  ['expense-ai-source.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_ACTOR', 'people_payroll_rd_expense_ai_actor'],
  ['expense-ai-source.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_APPROVERS', 'people_payroll_rd_expense_ai_approvers'],
  ['expense-ai-source.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_CLAIM', 'people_payroll_rd_expense_ai_claim'],
  ['expense-ai-source.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_DRAFT_PAYMENT', 'people_payroll_rd_expense_ai_draft_payment'],
  ['expense-ai-source.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_PAYMENT', 'people_payroll_rd_expense_ai_payment'],
  ['executive-report-sources.ts', 'PEOPLE_PAYROLL_RD_EXEC_ACTIVE_PERSON', 'people_payroll_rd_exec_active_person'],
  ['executive-report-sources.ts', 'PEOPLE_PAYROLL_RD_EXEC_ACTIVE_SHARE', 'people_payroll_rd_exec_active_share'],
  ['executive-report-sources.ts', 'PEOPLE_PAYROLL_RD_EXEC_LIBRARY_ACCESS', 'people_payroll_rd_exec_library_access'],
  ['executive-report-sources.ts', 'PEOPLE_PAYROLL_RD_EXEC_OWNERSHIP_CANDIDATES', 'people_payroll_rd_exec_ownership_candidates'],
  ['executive-report-sources.ts', 'PEOPLE_PAYROLL_RD_EXEC_RECIPIENTS', 'people_payroll_rd_exec_recipients'],
  ['calendar-leave-facts.ts', 'PEOPLE_PAYROLL_RD_CAL_HOLIDAYS_ENFORCED', 'people_payroll_rd_cal_holidays_enforced'],
  ['calendar-leave-facts.ts', 'PEOPLE_PAYROLL_RD_CAL_HOLIDAYS_OPEN', 'people_payroll_rd_cal_holidays_open'],
  ['calendar-leave-facts.ts', 'PEOPLE_PAYROLL_RD_CAL_LEAVE_ROWS_ENFORCED', 'people_payroll_rd_cal_leave_rows_enforced'],
  ['calendar-leave-facts.ts', 'PEOPLE_PAYROLL_RD_CAL_LEAVE_ROWS_OPEN', 'people_payroll_rd_cal_leave_rows_open'],
  ['calendar-roster-facts.ts', 'PEOPLE_PAYROLL_RD_ROSTER_ASSIGNMENTS_ENFORCED', 'people_payroll_rd_roster_assignments_enforced'],
  ['calendar-roster-facts.ts', 'PEOPLE_PAYROLL_RD_ROSTER_ASSIGNMENTS_OPEN', 'people_payroll_rd_roster_assignments_open'],
  ['calendar-roster-facts.ts', 'PEOPLE_PAYROLL_RD_ROSTER_SHIFTS_ENFORCED', 'people_payroll_rd_roster_shifts_enforced'],
  ['calendar-roster-facts.ts', 'PEOPLE_PAYROLL_RD_ROSTER_SHIFTS_OPEN', 'people_payroll_rd_roster_shifts_open'],
];

describe('People Payroll lane557 literalized read kinds', () => {
  test('consumers name the literal kind and the bridge no longer exports the constant', () => {
    const bridge = src('native-people-payroll-read.ts');
    for (const [file, name, literal] of literalized557) {
      const text = src(file);
      expect(text, `${file} ${name} literal`).toContain(`'${literal}'`);
      expect(text, `${file} ${name} identifier removed`).not.toMatch(new RegExp(`\\b${name}\\b`));
      expect(bridge, `${name} bridge export removed`).not.toContain(`export const ${name} = '`);
    }
  });

  test('the import-only LEARNING_WORKER_PLACEMENT constant had no prod use and is deleted', () => {
    expect(src('learning-worker-references.ts')).not.toMatch(/\bPEOPLE_PAYROLL_RD_LEARNING_WORKER_PLACEMENT\b/);
    expect(src('native-people-payroll-read.ts')).not.toContain("export const PEOPLE_PAYROLL_RD_LEARNING_WORKER_PLACEMENT = '");
  });

  test('the shared constants are deleted once all prod consumers literalize (lane597)', () => {
    const bridge = src('native-people-payroll-read.ts');
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_CALENDAR_ABSENCE_WITNESS = '");
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_RECORDS_REQUEST_LEGAL_NAMES_ANY = '");
  });
});

// Lane563 literalize-first round 6: the next eight largest prod consumers
// (5/5/5/5/4/4/4/4 consts, path-resolved census over modules/** with 133
// bridge importers) name their read kinds as string literals; each deleted
// bridge constant below had that file as its sole prod consumer. The four
// lane557-skipped files are taken here with their dedupe pins literalized
// too (r41 base-attachment clearance type, r23 department-override approver
// name, r32 expense-purchase status stage, r53/r15 pp-read-tail-r53 kinds
// now local literals in those tests). The corrected census (minified
// imports included) found no zero-prod bridge constant: overtime-read.ts
// is the sole consumer of its two kinds and stays for a later round, as do
// expense-payments and the two multi-consumer files, so the shared
// constants EXPENSE_PAYMENT_CLAIM_INVOICE, CALENDAR_ABSENCE_WITNESS and
// RECORDS_REQUEST_LEGAL_NAMES_ANY stay.
const literalized563: Array<[string, string, string]> = [
  ['base-attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_BASE_ATTACHMENT_SOURCE_ASSESSMENT', 'people_payroll_rd_base_attachment_source_assessment'],
  ['base-attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_BASE_ATTACHMENT_SOURCE_PERSON', 'people_payroll_rd_base_attachment_source_person'],
  ['base-attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_BASE_ATTACHMENT_SOURCE_LIFECYCLE', 'people_payroll_rd_base_attachment_source_lifecycle'],
  ['base-attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_BASE_ATTACHMENT_SOURCE_CLEARANCE', 'people_payroll_rd_base_attachment_source_clearance'],
  ['base-attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_BASE_ATTACHMENT_CLEARANCE_TYPE', 'people_payroll_rd_base_attachment_clearance_type'],
  ['department-override-facts.ts', 'PEOPLE_PAYROLL_RD_DEPARTMENT_OVERRIDE_APPROVER_NAME', 'people_payroll_rd_department_override_approver_name'],
  ['department-override-facts.ts', 'PEOPLE_PAYROLL_RD_DEPARTMENT_OVERRIDE_EXPENSE_VERSION', 'people_payroll_rd_department_override_expense_version'],
  ['department-override-facts.ts', 'PEOPLE_PAYROLL_RD_DEPARTMENT_OVERRIDE_LEAVE_VERSION', 'people_payroll_rd_department_override_leave_version'],
  ['department-override-facts.ts', 'PEOPLE_PAYROLL_RD_DEPARTMENT_OVERRIDE_OVERTIME_VERSION', 'people_payroll_rd_department_override_overtime_version'],
  ['department-override-facts.ts', 'PEOPLE_PAYROLL_RD_DEPARTMENT_OVERRIDE_OVERTIME_STATE', 'people_payroll_rd_department_override_overtime_state'],
  ['expense-purchases.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PURCHASE_AUTHORITY', 'people_payroll_rd_expense_purchase_authority'],
  ['expense-purchases.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PURCHASE_AUTHORITY_CONTEXT', 'people_payroll_rd_expense_purchase_authority_context'],
  ['expense-purchases.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PURCHASE_COMMAND_RECEIPT', 'people_payroll_rd_expense_purchase_command_receipt'],
  ['expense-purchases.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PURCHASE_STATUS_STAGE', 'people_payroll_rd_expense_purchase_status_stage'],
  ['expense-purchases.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PURCHASE_APPROVAL_IMAGE', 'people_payroll_rd_expense_purchase_approval_image'],
  ['pp-read-tail-r53-native.ts', 'PEOPLE_PAYROLL_RD_ACTIVE_PAYEE', 'people_payroll_rd_active_payee'],
  ['pp-read-tail-r53-native.ts', 'PEOPLE_PAYROLL_RD_COMMAND_RECEIPT_PRIOR', 'people_payroll_rd_command_receipt_prior'],
  ['pp-read-tail-r53-native.ts', 'PEOPLE_PAYROLL_RD_FINAL_PAY_VALID', 'people_payroll_rd_final_pay_valid'],
  ['pp-read-tail-r53-native.ts', 'PEOPLE_PAYROLL_RD_ROSTER_ASSIGNMENT_BY_ID', 'people_payroll_rd_roster_assignment_by_id'],
  ['pp-read-tail-r53-native.ts', 'PEOPLE_PAYROLL_RD_ROSTER_ASSIGNMENT_BY_SHIFT', 'people_payroll_rd_roster_assignment_by_shift'],
  ['executive-main-evidence-sources.ts', 'PEOPLE_PAYROLL_RD_EXEC_PAYROLL_SUMMARY', 'people_payroll_rd_exec_payroll_summary'],
  ['executive-main-evidence-sources.ts', 'PEOPLE_PAYROLL_RD_EXEC_APPROVED_LEAVE', 'people_payroll_rd_exec_approved_leave'],
  ['executive-main-evidence-sources.ts', 'PEOPLE_PAYROLL_RD_EXEC_AUTHORIZED_OVERTIME', 'people_payroll_rd_exec_authorized_overtime'],
  ['executive-main-evidence-sources.ts', 'PEOPLE_PAYROLL_RD_EXEC_LEAVE_VISIBILITY', 'people_payroll_rd_exec_leave_visibility'],
  ['expense-batch-facts.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_BATCH_AUDIT', 'people_payroll_rd_expense_batch_audit'],
  ['expense-batch-facts.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_BATCH_PARTICIPANTS', 'people_payroll_rd_expense_batch_participants'],
  ['expense-batch-facts.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_BATCH_RECEIPT_LEGACY', 'people_payroll_rd_expense_batch_receipt_legacy'],
  ['expense-batch-facts.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_BATCH_RECEIPT_CURRENT', 'people_payroll_rd_expense_batch_receipt_current'],
  ['work-read-facts.ts', 'PEOPLE_PAYROLL_RD_WORK_PENDING_LEAVE_OPEN', 'people_payroll_rd_work_pending_leave_open'],
  ['work-read-facts.ts', 'PEOPLE_PAYROLL_RD_WORK_PENDING_LEAVE_ENFORCED', 'people_payroll_rd_work_pending_leave_enforced'],
  ['work-read-facts.ts', 'PEOPLE_PAYROLL_RD_WORK_VISIBLE_LEAVE_OPEN', 'people_payroll_rd_work_visible_leave_open'],
  ['work-read-facts.ts', 'PEOPLE_PAYROLL_RD_WORK_VISIBLE_LEAVE_ENFORCED', 'people_payroll_rd_work_visible_leave_enforced'],
  ['workforce-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_SOURCE_TIME', 'people_payroll_rd_workforce_source_time'],
  ['workforce-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_SOURCE_LEAVE', 'people_payroll_rd_workforce_source_leave'],
  ['workforce-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_SOURCE_OVERTIME', 'people_payroll_rd_workforce_source_overtime'],
  ['workforce-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_SOURCE_CONFIGURATION', 'people_payroll_rd_workforce_source_configuration'],
];

describe('People Payroll lane563 literalized read kinds', () => {
  test('consumers name the literal kind and the bridge no longer exports the constant', () => {
    const bridge = src('native-people-payroll-read.ts');
    for (const [file, name, literal] of literalized563) {
      const text = src(file);
      expect(text, `${file} ${name} literal`).toContain(`'${literal}'`);
      expect(text, `${file} ${name} identifier removed`).not.toMatch(new RegExp(`\\b${name}\\b`));
      expect(bridge, `${name} bridge export removed`).not.toContain(`export const ${name} = '`);
    }
  });

  test('the shared constants are deleted once all prod consumers literalize (lane597)', () => {
    const bridge = src('native-people-payroll-read.ts');
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_CALENDAR_ABSENCE_WITNESS = '");
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_RECORDS_REQUEST_LEGAL_NAMES_ANY = '");
  });
});

// Lane574 literalize-first round 7: the next six largest prod consumers
// (4/4/4/4/4/4 consts, path-resolved census over modules/** with 133
// bridge importers, minified-import file overtime-read.ts included)
// name their read kinds as string literals; each deleted bridge constant
// below had that file as its sole prod consumer. The census found no
// zero-prod bridge constant (overtime-read.ts is the sole consumer of
// PEOPLE_PAYROLL_RD_OVERTIME_ROW / PEOPLE_PAYROLL_RD_OVERTIME_HANDOFF and
// stays for a later round, as does expense-payments.ts, the sole remaining
// consumer of the kept PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CLAIM_INVOICE),
// so the three shared constants stay. Dedupe pins in r23/r32/r40/r41/r44/
// r52/r60 and the bridge-count pin in r53 (166 -> 142) are literalized to
// match.
const literalized574: Array<[string, string, string]> = [
  ['calendar-commands-facts.ts', 'PEOPLE_PAYROLL_RD_CALENDAR_TASK_ROW', 'people_payroll_rd_calendar_task_row'],
  ['calendar-commands-facts.ts', 'PEOPLE_PAYROLL_RD_CALENDAR_PERSON_ID', 'people_payroll_rd_calendar_person_id'],
  ['calendar-commands-facts.ts', 'PEOPLE_PAYROLL_RD_CALENDAR_TASK_ASSIGNEE', 'people_payroll_rd_calendar_task_assignee'],
  ['calendar-commands-facts.ts', 'PEOPLE_PAYROLL_RD_CALENDAR_UNLINKED_USER', 'people_payroll_rd_calendar_unlinked_user'],
  ['expense-payment-cancellation.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CANCEL_IMAGE_TERMINAL', 'people_payroll_rd_expense_payment_cancel_image_terminal'],
  ['expense-payment-cancellation.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CANCEL_IMAGE_CURRENT', 'people_payroll_rd_expense_payment_cancel_image_current'],
  ['expense-payment-cancellation.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CANCEL_VALIDITY_HISTORY', 'people_payroll_rd_expense_payment_cancel_validity_history'],
  ['expense-payment-cancellation.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CANCEL_VALIDITY_FINAL', 'people_payroll_rd_expense_payment_cancel_validity_final'],
  ['expense-record-purchases.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_RECORD_PREFLIGHT', 'people_payroll_rd_expense_record_preflight'],
  ['expense-record-purchases.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_RECORD_CANDIDATES', 'people_payroll_rd_expense_record_candidates'],
  ['expense-record-purchases.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_RECORD_AUTHORITY_PROBE', 'people_payroll_rd_expense_record_authority_probe'],
  ['hire-handoff-pay-group.ts', 'PEOPLE_PAYROLL_RD_HIRE_HANDOFF_CONSUMED', 'people_payroll_rd_hire_handoff_consumed'],
  ['hire-handoff-pay-group.ts', 'PEOPLE_PAYROLL_RD_HIRE_PAY_GROUPS', 'people_payroll_rd_hire_pay_groups'],
  ['hire-handoff-pay-group.ts', 'PEOPLE_PAYROLL_RD_HIRE_COMMAND_RECEIPT', 'people_payroll_rd_hire_command_receipt'],
  ['hire-handoff-pay-group.ts', 'PEOPLE_PAYROLL_RD_HIRE_PAY_GROUP_IMAGE', 'people_payroll_rd_hire_pay_group_image'],
  ['hire-handoff-workspace.ts', 'PEOPLE_PAYROLL_RD_HIRE_HANDOFF_RECEIPT', 'people_payroll_rd_hire_handoff_receipt'],
  ['hire-handoff-workspace.ts', 'PEOPLE_PAYROLL_RD_HIRE_HANDOFF_PAY_GROUPS', 'people_payroll_rd_hire_handoff_pay_groups'],
  ['hire-handoff-workspace.ts', 'PEOPLE_PAYROLL_RD_HIRE_HANDOFF_PEOPLE', 'people_payroll_rd_hire_handoff_people'],
  ['hire-handoff-workspace.ts', 'PEOPLE_PAYROLL_RD_HIRE_HANDOFF_OFFER', 'people_payroll_rd_hire_handoff_offer'],
  ['people-iam-purchases.ts', 'PEOPLE_PAYROLL_RD_IAM_REVIEW_BY_ID', 'people_payroll_rd_iam_review_by_id'],
  ['people-iam-purchases.ts', 'PEOPLE_PAYROLL_RD_IAM_PURCHASE_RECEIPT', 'people_payroll_rd_iam_purchase_receipt'],
  ['people-iam-purchases.ts', 'PEOPLE_PAYROLL_RD_IAM_PURCHASE_AUTHORITY', 'people_payroll_rd_iam_purchase_authority'],
  ['people-iam-purchases.ts', 'PEOPLE_PAYROLL_RD_IAM_PACKAGE_REVISION', 'people_payroll_rd_iam_package_revision'],
];

describe('People Payroll lane574 literalized read kinds', () => {
  test('consumers name the literal kind and the bridge no longer exports the constant', () => {
    const bridge = src('native-people-payroll-read.ts');
    for (const [file, name, literal] of literalized574) {
      const text = src(file);
      expect(text, `${file} ${name} literal`).toContain(`'${literal}'`);
      expect(text, `${file} ${name} identifier removed`).not.toMatch(new RegExp(`\\b${name}\\b`));
      expect(bridge, `${name} bridge export removed`).not.toMatch(new RegExp(`export const ${name} = '`));
    expect(src('expense-record-purchases.ts'), 'people_payroll_rd_expense_record_claim_id').not.toContain(`'people_payroll_rd_expense_record_claim_id'`);
    expect(src('native_read_sql.rs'), 'people_payroll_rd_expense_record_claim_id').toContain(`"people_payroll_rd_expense_record_claim_id"`);
    }
  });

  test('the shared constants are deleted once all prod consumers literalize (lane597)', () => {
    const bridge = src('native-people-payroll-read.ts');
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_CALENDAR_ABSENCE_WITNESS = '");
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_RECORDS_REQUEST_LEGAL_NAMES_ANY = '");
    expect(src('expense-payments.ts')).toContain("'people_payroll_rd_expense_payment_claim_invoice'");
    expect(src('expense-payments.ts')).not.toMatch(/\bPEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CLAIM_INVOICE\b/);
    expect(src('calendar-appointments-facts.ts')).toContain("'people_payroll_rd_calendar_absence_witness'");
    expect(src('calendar-index-facts.ts')).toContain("'people_payroll_rd_calendar_absence_witness'");
    expect(src('records-request-preview-facts.ts')).toContain("'people_payroll_rd_records_request_legal_names_any'");
    expect(src('finance-group-person-facts.ts')).toContain("'people_payroll_rd_records_request_legal_names_any'");
  });
});

// Lane582 literalize-first round 8: overtime-read.ts (the lane574-noted sole
// consumer of OVERTIME_ROW / OVERTIME_HANDOFF, minified import) plus the next
// largest clean sole-consumer files (3 consts each, path-resolved census over
// modules/** with 133 bridge importers) name their read kinds as string
// literals; each deleted bridge constant below had that file as its sole prod
// consumer. The census found no zero-prod bridge constant. Files at the same
// tier whose constants are still imported or string-asserted by tests
// (payroll-other-remittance-sources via the read-plan test, pp-read-tail-r65
// via r65, package-obligations via r21/r29, workflow-projection-source via
// r27) and expense-payments.ts stay for a later round, so the three shared
// constants EXPENSE_PAYMENT_CLAIM_INVOICE, CALENDAR_ABSENCE_WITNESS and
// RECORDS_REQUEST_LEGAL_NAMES_ANY stay. The r33 overtime pin and the r53
// bridge-count pin (142 -> 110) are literalized to match.
const literalized582: Array<[string, string, string]> = [
  ['overtime-read.ts', 'PEOPLE_PAYROLL_RD_OVERTIME_ROW', 'people_payroll_rd_overtime_row'],
  ['overtime-read.ts', 'PEOPLE_PAYROLL_RD_OVERTIME_HANDOFF', 'people_payroll_rd_overtime_handoff'],
  ['leave.ts', 'PEOPLE_PAYROLL_RD_LEAVE_DECISION_EVIDENCE_RULE', 'people_payroll_rd_leave_decision_evidence_rule'],
  ['leave.ts', 'PEOPLE_PAYROLL_RD_LEAVE_DECISION_ROW', 'people_payroll_rd_leave_decision_row'],
  ['leave.ts', 'PEOPLE_PAYROLL_RD_LEAVE_CANCELLATION_ROW', 'people_payroll_rd_leave_cancellation_row'],
  ['workflow-approvals-facts.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_LEGACY_TWO_COLUMN', 'people_payroll_rd_expense_legacy_two_column'],
  ['workflow-approvals-facts.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_REROUTE_EFFECT', 'people_payroll_rd_expense_reroute_effect'],
  ['workflow-approvals-facts.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_REROUTE_CLAIM', 'people_payroll_rd_expense_reroute_claim'],
  ['operations-staff-settings-facts.ts', 'PEOPLE_PAYROLL_RD_STAFF_SETTINGS_LEVELS', 'people_payroll_rd_staff_settings_levels'],
  ['operations-staff-settings-facts.ts', 'PEOPLE_PAYROLL_RD_STAFF_SETTINGS_SAVE_EFFECT', 'people_payroll_rd_staff_settings_save_effect'],
  ['operations-staff-settings-facts.ts', 'PEOPLE_PAYROLL_RD_STAFF_SETTINGS_ENGAGEMENT', 'people_payroll_rd_staff_settings_engagement'],
  ['project-worker-startup-unit.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_OWNED_SOURCE_PROJECTS', 'people_payroll_rd_project_worker_owned_source_projects'],
  ['project-worker-startup-unit.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_OWNED_SOURCE_LEARN', 'people_payroll_rd_project_worker_owned_source_learn'],
  ['project-worker-startup-unit.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_SCHEMA', 'people_payroll_rd_project_worker_schema'],
  ['expense-requirements.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_ACTIVE_LEVEL', 'people_payroll_rd_expense_active_level'],
  ['expense-requirements.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_ATTACHMENT_V2', 'people_payroll_rd_expense_attachment_v2'],
  ['expense-requirements.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_ATTACHMENT_V1', 'people_payroll_rd_expense_attachment_v1'],
  ['work-report-candidates.ts', 'PEOPLE_PAYROLL_RD_WORK_REPORT_EXPENSE_OPEN', 'people_payroll_rd_work_report_expense_open'],
  ['work-report-candidates.ts', 'PEOPLE_PAYROLL_RD_WORK_REPORT_EXPENSE_ENFORCED', 'people_payroll_rd_work_report_expense_enforced'],
  ['work-report-candidates.ts', 'PEOPLE_PAYROLL_RD_WORK_REPORT_LEAVE', 'people_payroll_rd_work_report_leave'],
  ['workforce-attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_ATTACHMENT_LEAVE', 'people_payroll_rd_workforce_attachment_leave'],
  ['workforce-attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_ATTACHMENT_OVERTIME', 'people_payroll_rd_workforce_attachment_overtime'],
  ['workforce-attachment-purchases.ts', 'PEOPLE_PAYROLL_RD_WORKFORCE_ATTACHMENT_TIME', 'people_payroll_rd_workforce_attachment_time'],
  ['attachment-migration-owner.ts', 'PEOPLE_PAYROLL_RD_LEGACY_ATTACHMENT_LEAVE', 'people_payroll_rd_legacy_attachment_leave'],
  ['attachment-migration-owner.ts', 'PEOPLE_PAYROLL_RD_LEGACY_ATTACHMENT_EXPENSE', 'people_payroll_rd_legacy_attachment_expense'],
  ['attachment-migration-owner.ts', 'PEOPLE_PAYROLL_RD_LEGACY_ATTACHMENT_PAYMENT', 'people_payroll_rd_legacy_attachment_payment'],
  ['legal-attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_LEGAL_ATTACHMENT_LEAVE', 'people_payroll_rd_legal_attachment_leave'],
  ['legal-attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_LEGAL_ATTACHMENT_CLAIM', 'people_payroll_rd_legal_attachment_claim'],
  ['legal-attachment-read-sources.ts', 'PEOPLE_PAYROLL_RD_LEGAL_ATTACHMENT_PAYMENT', 'people_payroll_rd_legal_attachment_payment'],
  ['people/directory-repository.ts', 'PEOPLE_PAYROLL_RD_DIRECTORY_ARCHIVED', 'people_payroll_rd_directory_archived'],
  ['people/directory-repository.ts', 'PEOPLE_PAYROLL_RD_DIRECTORY_SELECTED_CURRENT', 'people_payroll_rd_directory_selected_current'],
  ['people/directory-repository.ts', 'PEOPLE_PAYROLL_RD_DIRECTORY_SELECTED_ARCHIVED', 'people_payroll_rd_directory_selected_archived'],
];

describe('People Payroll lane582 literalized read kinds', () => {
  test('consumers name the literal kind and the bridge no longer exports the constant', () => {
    const bridge = src('native-people-payroll-read.ts');
    for (const [file, name, literal] of literalized582) {
      const text = src(file);
      expect(text, `${file} ${name} literal`).toContain(`'${literal}'`);
      expect(text, `${file} ${name} identifier removed`).not.toMatch(new RegExp(`\\b${name}\\b`));
      expect(bridge, `${name} bridge export removed`).not.toMatch(new RegExp(`export const ${name} = '`));
    }
  });

  test('the shared constants are deleted once all prod consumers literalize (lane597)', () => {
    const bridge = src('native-people-payroll-read.ts');
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_CALENDAR_ABSENCE_WITNESS = '");
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_RECORDS_REQUEST_LEGAL_NAMES_ANY = '");
    expect(src('expense-payments.ts')).toContain("'people_payroll_rd_expense_payment_claim_invoice'");
    expect(src('expense-payments.ts')).not.toMatch(/\bPEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CLAIM_INVOICE\b/);
    expect(src('calendar-appointments-facts.ts')).toContain("'people_payroll_rd_calendar_absence_witness'");
    expect(src('calendar-index-facts.ts')).toContain("'people_payroll_rd_calendar_absence_witness'");
    expect(src('records-request-preview-facts.ts')).toContain("'people_payroll_rd_records_request_legal_names_any'");
    expect(src('finance-group-person-facts.ts')).toContain("'people_payroll_rd_records_request_legal_names_any'");
  });
});

// Lane588 literalize-first round 9: the lane582-skipped tier
// (payroll-other-remittance-sources, pp-read-tail-r65-native,
// package-obligations, workflow-projection-source, 3 consts each) and
// expense-payments.ts (5 consts) plus the next clean sole-consumer tier
// (17 files, 2 consts each; path-resolved census over modules/** with
// 110 bridge consts, no zero-prod const, no consumer outside
// people-payroll) name their read kinds as string literals; each deleted
// bridge constant below had that file as its sole prod consumer. The
// read-plan payroll-other pin, the r65 bridge imports, and the r21/r29
// package-obligation and r27 workflow-projection string pins are
// literalized to match, as is the r53 bridge-count pin (110 -> 59).
// EXPENSE_PAYMENT_CLAIM_INVOICE is deleted: expense-payments.ts was its
// sole remaining prod identifier consumer (expenses.ts already named
// the literal). The two multi-consumer constants
// CALENDAR_ABSENCE_WITNESS and RECORDS_REQUEST_LEGAL_NAMES_ANY stay.
const literalized588: Array<[string, string, string]> = [
  ['expense-payments.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_SLIP_SETS', 'people_payroll_rd_expense_payment_slip_sets'],
  ['expense-payments.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_LINK', 'people_payroll_rd_expense_payment_link'],
  ['expense-payments.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CLAIM_INVOICE', 'people_payroll_rd_expense_payment_claim_invoice'],
  ['expense-payments.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_SLIP_PRESENCE', 'people_payroll_rd_expense_payment_slip_exists_v2'],
  ['expense-payments.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_SLIP_PRESENCE_LEGACY', 'people_payroll_rd_expense_payment_slip_exists_v1'],
  ['payroll-other-remittance-sources.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_OTHER_SCHEMA_AVAILABLE', 'people_payroll_rd_payroll_other_schema_available'],
  ['payroll-other-remittance-sources.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_OTHER_SOURCE', 'people_payroll_rd_payroll_other_source'],
  ['payroll-other-remittance-sources.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_OTHER_ITEMS', 'people_payroll_rd_payroll_other_items'],
  ['pp-read-tail-r65-native.ts', 'PEOPLE_PAYROLL_RD_COUNTRY_PACKS', 'people_payroll_rd_country_packs'],
  ['pp-read-tail-r65-native.ts', 'PEOPLE_PAYROLL_RD_THAI_STATUTORY_EMPLOYEES', 'people_payroll_rd_thai_statutory_employees'],
  ['pp-read-tail-r65-native.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_POSTING_ACCOUNT_MAPPINGS', 'people_payroll_rd_payroll_posting_account_mappings'],
  ['package-obligations.ts', 'PEOPLE_PAYROLL_RD_PACKAGE_OBLIGATION_FACTS', 'people_payroll_rd_package_obligation_facts'],
  ['package-obligations.ts', 'PEOPLE_PAYROLL_RD_PACKAGE_OBLIGATION_DUE', 'people_payroll_rd_package_obligation_due'],
  ['package-obligations.ts', 'PEOPLE_PAYROLL_RD_PACKAGE_OBLIGATION_LEDGER', 'people_payroll_rd_package_obligation_ledger'],
  ['workflow-projection-source.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_PROJECTION_OVERTIME', 'people_payroll_rd_workflow_projection_overtime'],
  ['workflow-projection-source.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_PROJECTION_LEAVE', 'people_payroll_rd_workflow_projection_leave'],
  ['workflow-projection-source.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_PROJECTION_PAYROLL', 'people_payroll_rd_workflow_projection_payroll'],
  ['expense-drafts.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_DRAFT_CLAIMANT', 'people_payroll_rd_expense_draft_claimant'],
  ['expense-drafts.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_DRAFT_ENGAGEMENT', 'people_payroll_rd_expense_draft_engagement'],
  ['attachments-finance-facts.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_TIME_ENTRY', 'people_payroll_rd_attachment_time_entry'],
  ['attachments-finance-facts.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_PROVISION', 'people_payroll_rd_attachment_provision'],
  ['attachments-sensitive-facts.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_PAYROLL_RUN', 'people_payroll_rd_attachment_payroll_run'],
  ['attachments-sensitive-facts.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_PERSON', 'people_payroll_rd_attachment_person'],
  ['leave-read.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REQUEST_LEGACY', 'people_payroll_rd_leave_request_legacy'],
  ['leave-read.ts', 'PEOPLE_PAYROLL_RD_LEAVE_REQUEST_ROW', 'people_payroll_rd_leave_request_row'],
  ['calendar-lifecycle-facts.ts', 'PEOPLE_PAYROLL_RD_CALENDAR_LIFECYCLE_TASKS', 'people_payroll_rd_calendar_lifecycle_tasks'],
  ['calendar-lifecycle-facts.ts', 'PEOPLE_PAYROLL_RD_CALENDAR_LIFECYCLE_CASES', 'people_payroll_rd_calendar_lifecycle_cases'],
  ['flow-settings-facts.ts', 'PEOPLE_PAYROLL_RD_ACTIVE_LEAVE_POLICY', 'people_payroll_rd_active_leave_policy'],
  ['flow-settings-facts.ts', 'PEOPLE_PAYROLL_RD_LEAVE_POLICY_HISTORY', 'people_payroll_rd_leave_policy_history'],
  ['performance-package-obligations.ts', 'PEOPLE_PAYROLL_RD_PERFORMANCE_OBLIGATIONS', 'people_payroll_rd_performance_obligations'],
  ['performance-package-obligations.ts', 'PEOPLE_PAYROLL_RD_PERFORMANCE_RECEIPTS', 'people_payroll_rd_performance_receipts'],
  ['project-package-obligations.ts', 'PEOPLE_PAYROLL_RD_PROJECT_PACKAGE_FACTS', 'people_payroll_rd_project_package_facts'],
  ['project-package-obligations.ts', 'PEOPLE_PAYROLL_RD_PROJECT_PACKAGE_SOURCES', 'people_payroll_rd_project_package_sources'],
  ['overtime.ts', 'PEOPLE_PAYROLL_RD_OVERTIME_LIST', 'people_payroll_rd_overtime_list'],
  ['overtime.ts', 'PEOPLE_PAYROLL_RD_OVERTIME_ELIGIBILITY_VERSION', 'people_payroll_rd_overtime_eligibility_version'],
  ['learning-package-obligations.ts', 'PEOPLE_PAYROLL_RD_LEARNING_OBLIGATIONS', 'people_payroll_rd_learning_obligations'],
  ['learning-package-obligations.ts', 'PEOPLE_PAYROLL_RD_LEARNING_SOURCES', 'people_payroll_rd_learning_sources'],
  ['payroll-recoveries.ts', 'PEOPLE_PAYROLL_RD_RECOVERY_EVENTS', 'people_payroll_rd_recovery_events'],
  ['payroll-recoveries.ts', 'PEOPLE_PAYROLL_RD_RECOVERY_REPAYMENTS', 'people_payroll_rd_recovery_repayments'],
  ['payroll-posting-prerequisite-sources.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_POSTING_GROUP', 'people_payroll_rd_payroll_posting_group'],
  ['payroll-posting-prerequisite-sources.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_POSTING_MAPPING', 'people_payroll_rd_payroll_posting_mapping'],
  ['people-evaluation-ai.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_AI_STATUS', 'people_payroll_rd_evaluation_ai_status'],
  ['people-evaluation-ai.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_AI_DRAIN', 'people_payroll_rd_evaluation_ai_drain'],
  ['performance-purchases.ts', 'PEOPLE_PAYROLL_RD_PERFORMANCE_SOURCE_IMAGE', 'people_payroll_rd_performance_source_image'],
  ['performance-purchases.ts', 'PEOPLE_PAYROLL_RD_PERFORMANCE_DEFINITION_CYCLE', 'people_payroll_rd_performance_definition_cycle'],
  ['workflow-approval-effects.ts', 'PEOPLE_PAYROLL_RD_LEGACY_APPROVAL_LEAVE_VERSION', 'people_payroll_rd_legacy_approval_leave_version'],
  ['workflow-approval-effects.ts', 'PEOPLE_PAYROLL_RD_LEGACY_APPROVAL_EXPENSE_VERSION', 'people_payroll_rd_legacy_approval_expense_version'],
  ['records-self-service-owned-facts.ts', 'PEOPLE_PAYROLL_RD_RECORDS_SELF_SERVICE_SUMMARY_OPEN', 'people_payroll_rd_records_self_service_summary_open'],
  ['records-self-service-owned-facts.ts', 'PEOPLE_PAYROLL_RD_RECORDS_SELF_SERVICE_SUMMARY_ENFORCED', 'people_payroll_rd_records_self_service_summary_enforced'],
  ['finance-ai-receipt-candidates.ts', 'PEOPLE_PAYROLL_RD_FINANCE_AI_RECEIPT_CANDIDATES_OPEN', 'people_payroll_rd_finance_ai_receipt_candidates_open'],
  ['finance-ai-receipt-candidates.ts', 'PEOPLE_PAYROLL_RD_FINANCE_AI_RECEIPT_CANDIDATES_ENFORCED', 'people_payroll_rd_finance_ai_receipt_candidates_enforced'],
];

describe('People Payroll lane588 literalized read kinds', () => {
  test('consumers name the literal kind and the bridge no longer exports the constant', () => {
    const bridge = src('native-people-payroll-read.ts');
    for (const [file, name, literal] of literalized588) {
      const text = src(file);
      expect(text, `${file} ${name} literal`).toContain(`'${literal}'`);
      expect(text, `${file} ${name} identifier removed`).not.toMatch(new RegExp(`\\b${name}\\b`));
      expect(bridge, `${name} bridge export removed`).not.toMatch(new RegExp(`export const ${name} = '`));
    }
  });

  test('the shared constants are deleted once all prod consumers literalize (lane597)', () => {
    const bridge = src('native-people-payroll-read.ts');
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_CALENDAR_ABSENCE_WITNESS = '");
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_RECORDS_REQUEST_LEGAL_NAMES_ANY = '");
    expect(src('calendar-appointments-facts.ts')).toContain("'people_payroll_rd_calendar_absence_witness'");
    expect(src('calendar-index-facts.ts')).toContain("'people_payroll_rd_calendar_absence_witness'");
    expect(src('records-request-preview-facts.ts')).toContain("'people_payroll_rd_records_request_legal_names_any'");
    expect(src('finance-group-person-facts.ts')).toContain("'people_payroll_rd_records_request_legal_names_any'");
  });

  test('EXPENSE_PAYMENT_CLAIM_INVOICE is deleted with both prod consumers on the literal', () => {
    const bridge = src('native-people-payroll-read.ts');
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CLAIM_INVOICE = '");
    expect(src('expense-payments.ts')).toContain("'people_payroll_rd_expense_payment_claim_invoice'");
    expect(src('expense-payments.ts')).not.toMatch(/\bPEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_CLAIM_INVOICE\b/);
    expect(src('expenses.ts')).toContain("'people_payroll_rd_expense_payment_claim_invoice'");
  });
});

// Lane597 literalize-first round 10: the nine remaining 2-const sole-consumer
// files, plus ALL prod consumers of the two multi-consumer constants
// (CALENDAR_ABSENCE_WITNESS: calendar-appointments-facts,
// calendar-index-facts; RECORDS_REQUEST_LEGAL_NAMES_ANY:
// records-request-preview-facts, finance-group-person-facts), name their
// read kinds as string literals. Path-resolved census over modules/**
// (59 bridge consts, 52 prod consumer files, no overlap with prior-lane
// files, no zero-prod const, no consumer outside people-payroll) found each
// deleted constant below sole-consumed by its named file(s), except the two
// shared constants, now zero-prod after this round and deleted. The
// read-plan imports, the r19/r27 calendar-absence, r28 records-names, r22
// self-service-scope, r32/r41 batch/route/clearance, r70 org-draft pins,
// and the r53
// bridge-count pin (59 -> 39) are literalized to match. The remaining
// 39 one-const sole-consumer files stay for the final round.
const literalized597: Array<[string, string, string]> = [
  ['attachment-migration-facts.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_MIGRATION_PAYMENT_EXPORTS', 'people_payroll_rd_attachment_migration_payment_exports'],
  ['attachment-migration-facts.ts', 'PEOPLE_PAYROLL_RD_ATTACHMENT_MIGRATION_PAYROLL_REVIEW_EXPORTS', 'people_payroll_rd_attachment_migration_payroll_review_exports'],
  ['clearance-document-sources.ts', 'PEOPLE_PAYROLL_RD_CLEARANCE_DOCUMENT_PAYROLL', 'people_payroll_rd_clearance_document_payroll'],
  ['clearance-document-sources.ts', 'PEOPLE_PAYROLL_RD_CLEARANCE_DOCUMENT_EXPENSE', 'people_payroll_rd_clearance_document_expense'],
  ['expense-routing.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AUTHORITY_SNAPSHOT', 'people_payroll_rd_expense_authority_snapshot'],
  ['expense-routing.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_ROUTE_CLAIM', 'people_payroll_rd_expense_route_claim'],
  ['final-pay-cancellation-sources.ts', 'PEOPLE_PAYROLL_RD_FINAL_PAY_CANCELLATION_SCHEMA_AVAILABLE', 'people_payroll_rd_final_pay_cancellation_schema_available'],
  ['final-pay-cancellation-sources.ts', 'PEOPLE_PAYROLL_RD_FINAL_PAY_CANCELLATION_SOURCE', 'people_payroll_rd_final_pay_cancellation_source'],
  ['organization-draft-facts.ts', 'PEOPLE_PAYROLL_RD_ORGANIZATION_DRAFT_LIFECYCLE_CASES', 'people_payroll_rd_organization_draft_lifecycle_cases'],
  ['organization-draft-facts.ts', 'PEOPLE_PAYROLL_RD_ORGANIZATION_DRAFT_LEAVE_ASSIGNMENTS', 'people_payroll_rd_organization_draft_leave_assignments'],
  ['payroll-purchases.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_BATCH_SOURCE', 'people_payroll_rd_payroll_batch_source'],
  ['payroll-purchases.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_BATCH_SOURCE_TYPE', 'people_payroll_rd_payroll_batch_source_type'],
  ['people-evaluation-native-read.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_ENGAGEMENT_TIMEZONE', 'people_payroll_rd_evaluation_engagement_timezone'],
  ['people-evaluation-native-read.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_PAY_BASIS_ROW', 'people_payroll_rd_evaluation_pay_basis_row'],
  ['self-service-product-entry.ts', 'PEOPLE_PAYROLL_RD_SELF_SERVICE_ENTRY_SCOPE_BASE', 'people_payroll_rd_self_service_entry_scope_base'],
  ['self-service-product-entry.ts', 'PEOPLE_PAYROLL_RD_SELF_SERVICE_ENTRY_SCOPE_HR', 'people_payroll_rd_self_service_entry_scope_hr'],
  ['workflow-flow-routing-facts.ts', 'PEOPLE_PAYROLL_RD_FLOW_ROUTING_PERSON_LEGAL_NAME', 'people_payroll_rd_flow_routing_person_legal_name'],
  ['workflow-flow-routing-facts.ts', 'PEOPLE_PAYROLL_RD_WORKFLOW_FLOW_ROUTING_PEOPLE', 'people_payroll_rd_workflow_flow_routing_people'],
  ['calendar-appointments-facts.ts', 'PEOPLE_PAYROLL_RD_CALENDAR_ABSENCE_WITNESS', 'people_payroll_rd_calendar_absence_witness'],
  ['calendar-index-facts.ts', 'PEOPLE_PAYROLL_RD_CALENDAR_ABSENCE_WITNESS', 'people_payroll_rd_calendar_absence_witness'],
  ['records-request-preview-facts.ts', 'PEOPLE_PAYROLL_RD_RECORDS_REQUEST_LEGAL_NAMES_ANY', 'people_payroll_rd_records_request_legal_names_any'],
  ['finance-group-person-facts.ts', 'PEOPLE_PAYROLL_RD_RECORDS_REQUEST_LEGAL_NAMES_ANY', 'people_payroll_rd_records_request_legal_names_any'],
];

describe('People Payroll lane597 literalized read kinds', () => {
  test('consumers name the literal kind and the bridge no longer exports the constant', () => {
    const bridge = src('native-people-payroll-read.ts');
    for (const [file, name, literal] of literalized597) {
      const text = src(file);
      expect(text, `${file} ${name} literal`).toContain(`'${literal}'`);
      expect(text, `${file} ${name} identifier removed`).not.toMatch(new RegExp(`\\b${name}\\b`));
      expect(bridge, `${name} bridge export removed`).not.toMatch(new RegExp(`export const ${name} = '`));
    }
  });

  test('expense-routing carries no dead single-use hospitality projection imports (W321)', () => {
    expect(src('expense-routing.ts')).not.toContain('identity_accessProjectionSources');
    expect(src('expense-routing.ts')).not.toContain('organizationProjectionSources');
  });

  test('the shared constants are deleted once all prod consumers literalize', () => {
    const bridge = src('native-people-payroll-read.ts');
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_CALENDAR_ABSENCE_WITNESS = '");
    expect(bridge).not.toContain("export const PEOPLE_PAYROLL_RD_RECORDS_REQUEST_LEGAL_NAMES_ANY = '");
    for (const f of ['calendar-appointments-facts.ts', 'calendar-index-facts.ts']) {
      expect(src(f)).toContain("'people_payroll_rd_calendar_absence_witness'");
      expect(src(f)).not.toMatch(/\bPEOPLE_PAYROLL_RD_CALENDAR_ABSENCE_WITNESS\b/);
    }
    for (const f of ['records-request-preview-facts.ts', 'finance-group-person-facts.ts']) {
      expect(src(f)).toContain("'people_payroll_rd_records_request_legal_names_any'");
      expect(src(f)).not.toMatch(/\bPEOPLE_PAYROLL_RD_RECORDS_REQUEST_LEGAL_NAMES_ANY\b/);
    }
  });
});

// Lane609 literalize-first round 11 (final): the 39 remaining one-const
// sole-consumer files name their read kinds as string literals.
// Path-resolved census over modules/** (39 bridge consts, 39 prod consumer
// files, no multi-consumer const, no zero-prod const, no consumer outside
// people-payroll) found each deleted constant below sole-consumed by its
// named file. The read-plan imports and uses, the r21/r22/r25/r35/r40/r41/
// r42/r66/r70 pins, and the r53 bridge-count pin (39 -> 0) are literalized
// to match. The bridge now exports no PEOPLE_PAYROLL_RD_* read-kind const.
const literalized609: Array<[string, string, string]> = [
  ['records-record-details-owned-facts.ts', 'PEOPLE_PAYROLL_RD_RECORD_SUPPLEMENT_ROWS', 'people_payroll_rd_record_supplement_rows'],
  ['expense-ai-purchases.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_AI_JOB_SOURCE', 'people_payroll_rd_expense_ai_job_source'],
  ['commerce-expense-payment-effects.ts', 'PEOPLE_PAYROLL_RD_COMMERCE_EXPENSE_EFFECTS_READ', 'people_payroll_rd_commerce_expense_effects_read'],
  ['payroll-deductions.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_DEDUCTION_ITEMS', 'people_payroll_rd_payroll_deduction_items'],
  ['people-directory.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_ACCESS_CUTOFF', 'people_payroll_rd_people_access_cutoff'],
  ['organization-roster-facts.ts', 'PEOPLE_PAYROLL_RD_ORG_ROSTER_EXIT_ENGAGEMENT_IDS', 'people_payroll_rd_org_roster_exit_engagement_ids'],
  ['work-report-facts.ts', 'PEOPLE_PAYROLL_RD_WORK_REPORT_PEOPLE', 'people_payroll_rd_work_report_people'],
  ['document-page-payment-source.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_DRAFT_EXPENSE_ID', 'people_payroll_rd_expense_payment_draft_expense_id'],
  ['operations-leave-legacy-facts.ts', 'PEOPLE_PAYROLL_RD_LEAVE_LEGACY_EMPLOYEE', 'people_payroll_rd_leave_legacy_employee'],
  ['payroll-item-source-read.ts', 'PEOPLE_PAYROLL_RD_PAYROLL_ITEM_SOURCE_ROWS', 'people_payroll_rd_payroll_item_source_rows'],
  ['people-placement-batch.ts', 'PEOPLE_PAYROLL_RD_PLACEMENT_CURRENT_EMPLOYEES', 'people_payroll_rd_placement_current_employees'],
  ['payroll-remittance.ts', 'PEOPLE_PAYROLL_RD_STATUTORY_REMITTED', 'people_payroll_rd_statutory_remitted'],
  ['final-pay-cancellation.ts', 'PEOPLE_PAYROLL_RD_CANCELLATION_RECEIPT_PRIOR', 'people_payroll_rd_cancellation_receipt_prior'],
  ['expense-posting-setup-sources.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_POSTING_SETUP', 'people_payroll_rd_expense_posting_setup'],
  ['project-worker-references.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_REFERENCE', 'people_payroll_rd_project_worker_reference'],
  ['people-access.ts', 'PEOPLE_PAYROLL_RD_PEOPLE_ACCESS_PEOPLE', 'people_payroll_rd_people_access_people'],
  ['benefits-package-obligations.ts', 'PEOPLE_PAYROLL_RD_BENEFITS_PACKAGE_OBLIGATIONS', 'people_payroll_rd_benefits_package_obligations'],
  ['work-review-facts.ts', 'PEOPLE_PAYROLL_RD_WORK_REVIEW_REQUESTER_LEGAL_NAME', 'people_payroll_rd_work_review_requester_legal_name'],
  ['technology-provisioning-facts.ts', 'PEOPLE_PAYROLL_RD_TECH_OPERATIONS', 'people_payroll_rd_tech_operations'],
  ['talent-package-obligations.ts', 'PEOPLE_PAYROLL_RD_TALENT_PACKAGE_OBLIGATIONS', 'people_payroll_rd_talent_package_obligations'],
  ['project-worker-startup-binding.ts', 'PEOPLE_PAYROLL_RD_PROJECT_WORKER_SELF_DIRECTORY_IMAGE', 'people_payroll_rd_project_worker_self_directory_image'],
  ['profile-work.ts', 'PEOPLE_PAYROLL_RD_PROFILE_WORK_MEMBER', 'people_payroll_rd_profile_work_member'],
  ['people-evaluation-read.ts', 'PEOPLE_PAYROLL_RD_EVALUATION_EMPLOYEES_ROWS', 'people_payroll_rd_evaluation_employees_rows'],
  ['people-directory-page.ts', 'PEOPLE_PAYROLL_RD_DIRECTORY_PAGE_SELECTED', 'people_payroll_rd_directory_page_selected'],
  ['people-directory-page.ts', 'PEOPLE_PAYROLL_RD_DIRECTORY_PAGE_CTE', 'people_payroll_rd_directory_page_cte'],
  ['organization-person-links.ts', 'PEOPLE_PAYROLL_RD_ORGANIZATION_PERSON_LINKS', 'people_payroll_rd_organization_person_links'],
  ['final-pay-cancellation-terminal-sources.ts', 'PEOPLE_PAYROLL_RD_FINAL_PAY_CANCELLATION_TERMINAL', 'people_payroll_rd_final_pay_cancellation_terminal'],
  ['expense-workflow-read.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_WORKFLOW_APPROVED_PEOPLE', 'people_payroll_rd_expense_workflow_approved_people'],
  ['expense-payment-read.ts', 'PEOPLE_PAYROLL_RD_EXPENSE_PAYMENT_DRAFT_BY_ID_COMPANY', 'people_payroll_rd_expense_payment_draft_by_id_company'],
  ['executive-engagement-source.ts', 'PEOPLE_PAYROLL_RD_EXECUTIVE_ENGAGEMENT_SOURCE', 'people_payroll_rd_executive_engagement_source'],
  ['company-acceptance-facts.ts', 'PEOPLE_PAYROLL_RD_COMPANY_ACCEPTANCE_INCOMPLETE_PLACEMENT', 'people_payroll_rd_company_acceptance_incomplete_placement'],
  ['leave-evidence.ts', 'PEOPLE_PAYROLL_RD_LEAVE_EVIDENCE_TARGET', 'people_payroll_rd_leave_evidence_target'],
  ['iam-subject-facts.ts', 'PEOPLE_PAYROLL_RD_IAM_SUBJECT_FACTS', 'people_payroll_rd_iam_subject_facts'],
  ['organization-authority-people.ts', 'PEOPLE_PAYROLL_RD_ORGANIZATION_AUTHORITY_SELECTOR_PERSON', 'people_payroll_rd_organization_authority_selector_person'],
  ['operations-staff-tasks-facts.ts', 'PEOPLE_PAYROLL_RD_OPERATIONS_STAFF_TASK_DELEGATION_HISTORY', 'people_payroll_rd_operations_staff_task_delegation_history'],
  ['operations-people-evaluation-facts.ts', 'PEOPLE_PAYROLL_RD_OPERATIONS_PEOPLE_EVALUATION_ROLE_PERIOD_HISTORY', 'people_payroll_rd_operations_people_evaluation_role_period_history'],
  ['operations-leave-self-service-facts.ts', 'PEOPLE_PAYROLL_RD_OPERATIONS_LEAVE_SELF_SERVICE_EMPLOYEE', 'people_payroll_rd_operations_leave_self_service_employee'],
  ['commercial-seat-cutoff.ts', 'PEOPLE_PAYROLL_RD_COMMERCIAL_SEAT_CUTOFF_DEPENDENCY', 'people_payroll_rd_commercial_seat_cutoff_dependency'],
  ['beta-invitation-sources.ts', 'PEOPLE_PAYROLL_RD_BETA_INVITATION_EXISTING_MEMBER', 'people_payroll_rd_beta_invitation_existing_member'],
];

describe('People Payroll lane609 literalized read kinds', () => {
  test('consumers name the literal kind and the bridge no longer exports the constant', () => {
    const bridge = src('native-people-payroll-read.ts');
    for (const [file, name, literal] of literalized609) {
      const text = src(file);
      expect(text, `${file} ${name} literal`).toContain(`'${literal}'`);
      expect(text, `${file} ${name} identifier removed`).not.toMatch(new RegExp(`\\b${name}\\b`));
      expect(bridge, `${name} bridge export removed`).not.toMatch(new RegExp(`export const ${name} = '`));
    }
  });

  test('the bridge exports no read-kind constants', () => {
    expect(src('native-people-payroll-read.ts').match(/export const PEOPLE_PAYROLL_RD_/g) ?? []).toHaveLength(0);
  });

  test('the retired learning worker witness is owned by the Rust read registry, not TS', () => {
    const reads = src('native_read_sql.rs');
    expect(reads).toContain('pub const RD_LEARNING_WORKER_WITNESS: &str = "people_payroll_rd_learning_worker_witness";');
    expect(reads).toContain('READ_RD_LEARNING_WORKER_WITNESS');
    expect(src('learning-worker-references.ts')).not.toContain('people_payroll_rd_learning_worker_witness');
    expect(src('learning-worker-references.ts')).not.toContain('learningWorkerReferenceWitness');
  });
});

// Lane857: the expense-ai evidence manifest statement (v1 / v2-bound /
// v2-draft variants) is planned by the owner read registry and its
// caller-unit equality assertion by the owner guard registry; the TS
// statement builder, its db.prepare execution and the workflow assertion
// SQL text are gone.
describe('People Payroll lane857 expense-ai evidence kinds', () => {
  test('consumer names literal read kinds and guard consts, with no local SQL', () => {
    const text = src('expense-ai-source.ts');
    for (const literal of ['people_payroll_rd_expense_ai_evidence_v1', 'people_payroll_rd_expense_ai_evidence_v2_bound', 'people_payroll_rd_expense_ai_evidence_v2_draft']) {
      expect(text, literal).toContain(`'${literal}'`);
    }
    for (const name of ['PP_GUARD_EXPENSE_AI_EVIDENCE_V1', 'PP_GUARD_EXPENSE_AI_EVIDENCE_V2_BOUND', 'PP_GUARD_EXPENSE_AI_EVIDENCE_V2_DRAFT']) {
      expect(text, name).toContain(name);
      expect(src('pp-read-tail-r69-native.ts'), `${name} const`).toContain(`export const ${name} = '`);
    }
    expect(text).not.toContain('expenseEvidenceSql');
    expect(text).not.toContain('evidenceSql');
    expect(text).not.toContain('db.prepare');
    expect(text).not.toContain('filesProjectionSources');
    expect(text).not.toContain('assertion(db');
  });

  test('owner registries carry the kinds', () => {
    const reads = src('native_read_sql.rs'), guards = src('native_guard_sql.rs');
    for (const literal of ['people_payroll_rd_expense_ai_evidence_v1', 'people_payroll_rd_expense_ai_evidence_v2_bound', 'people_payroll_rd_expense_ai_evidence_v2_draft']) {
      expect(reads, literal).toContain(`"${literal}"`);
    }
    for (const literal of ['pp_guard_expense_ai_evidence_v1', 'pp_guard_expense_ai_evidence_v2_bound', 'pp_guard_expense_ai_evidence_v2_draft']) {
      expect(guards, literal).toContain(`"${literal}"`);
    }
  });
});
