import { describe, expect, test, vi, beforeEach, afterEach } from 'vitest';
vi.mock('server-only', () => ({}));
const { nativeRequest } = vi.hoisted(() => ({ nativeRequest: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest }));
import { readFileSync } from 'node:fs';
import {
  PP_GUARD_THAI_ENGAGEMENT_VERSION,
  PP_GUARD_THAI_PROFILE_VERSION,
  PP_GUARD_THAI_PROFILE_OVERLAP,
  PP_GUARD_THAI_PACK_EFFECTIVE,
  PP_GUARD_THAI_PROFILE_APPROVED,
  PP_GUARD_THAI_RETAINED_YTD_COUNT,
  PP_GUARD_THAI_RETAINED_YTD_ITEM,
  thaiPayrollProfile,
  thaiPayrollPriorItems,
  overtimeEligibility,
  overtimePreviewTime,
  overtimeOverlap,
  overtimeRosterShiftEffect,
  overtimeReviewer,
  overtimeRecord,
  overtimeTimeConflict,
  payrollPendingTimeCount,
  payrollContractorCount,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r26-native';
import {
  expenseDecisions,
  expensePeopleOptions,
  expenseAiProposals,
  expenseAiExisting,
  expenseAiProposalRow,
  expenseAiLease,
  expenseAiQueued,
  techApplications,
  techActiveApplications,
  techEngagement,
  techRestorationPlacement,
  techPositionPackage,
  techPackageRevision,
  techPersonInProgress,
  techReviewerIsPerson,
  techGrantUserIsPerson,
  techDueOperations,
  techRestoredPlacement,
  lifecycleJobSaved,
  lifecycleCompensationExists,
  lifecyclePriorPolicy,
  lifecycleCaseActive,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r66-native';
import {
  PP_GUARD_EXPENSE_ACCOUNTING_APPROVAL_VERSION,
  PP_GUARD_EXPENSE_ACCOUNTING_VERSION,
  PP_GUARD_EXPENSE_APPROVED_VERSION,
  PP_GUARD_EXPENSE_CANCEL_VERSION,
  PP_GUARD_EXPENSE_DECISION_VERSION,
  PP_GUARD_EXPENSE_GL_RETURN_VERSION,
  PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION,
  PP_GUARD_EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION,
  PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION,
  PP_GUARD_EXPENSE_POSTED_VERSION,
  PP_GUARD_EXPENSE_REVIEW_VERSION,
  PP_GUARD_READINESS_ADVANCE_REPAYMENT,
  PP_GUARD_READINESS_ENGAGEMENT_VERSION,
  PP_GUARD_READINESS_PAY_GROUP_VERSION,
  PP_GUARD_READINESS_RUN_PREVIEW,
  PP_GUARD_READINESS_TIME_ENTRY_ROW,
  PP_GUARD_RECOVERY_CURRENT_MAPPING,
  PP_GUARD_RECOVERY_OWN_CONSENT,
  PP_GUARD_RECOVERY_RECOGNITION_VERSION,
  PP_GUARD_RECOVERY_REVIEW_VERSION,
  PP_GUARD_RECOVERY_SOURCE_BOUND,
  PP_LOCK_ADVISORY,
  PP_LOCK_HOLDING_TEMPLATE_ROW,
  PP_LOCK_LIFECYCLE_CASE_CLAIM,
  PP_LOCK_LIFECYCLE_CASE_PENDING_REVIEW,
  PP_LOCK_LIFECYCLE_CASE_ROW,
  PP_LOCK_LIFECYCLE_ENGAGEMENT_ROW,
  PP_LOCK_LIFECYCLE_GRANT_ROW,
  PP_LOCK_LIFECYCLE_PACKAGE_ROW,
  PP_LOCK_LIFECYCLE_PERSON_ROW,
  PP_LOCK_LIFECYCLE_SCHEDULED_CLAIM,
  PP_LOCK_LIFECYCLE_SETTINGS_ROW,
  PP_LOCK_LIFECYCLE_WORKER_TRY,
  PP_LOCK_PAY_GROUP_IMAGE_RUN,
  PP_LOCK_PAY_GROUP_IMAGE_SCHEDULE,
  PP_LOCK_PAYROLL_PREVIEW_RUN,
  PP_LOCK_RECOVERY_ROW,
  PP_LOCK_TECH_GRANT,
  PP_LOCK_TECH_OPERATION,
  PP_LOCK_TECH_PLACEMENT,
  PP_LOCK_TECH_RETRY_OPERATION,
  PP_GUARD_HIRE_EMAIL_RECONCILE,
  PP_GUARD_HIRE_PERSON_VERSION,
  clearanceAccessEnded,
  clearanceCaseRow,
  clearanceCaseTasks,
  clearanceCountryPacks,
  clearanceFinalPayOptions,
  clearanceFinalPays,
  clearanceTasks,
  drainScheduledEngagements,
  hireMatches,
  hirePayGroup,
  hirePerson,
  ppLockRows,
  techAccessCutoff,
  techEffectiveCutoff,
  drainScheduledIncomplete,
  evaluationAssessmentRow,
  evaluationDefinitionRow,
  holdingTemplate,
  holdingTemplatesAdopted,
  lifecycleCaseSourceImage,
  lifecycleGrantUnassigned,
  lifecyclePersonUserOk,
  lifecyclePersonUserSame,
  lifecyclePositionEngagements,
  lifecyclePreparationTasks,
  lifecyclePublishedPackage,
  lifecycleRevisionByKey,
  recoveryConsentName,
  recoveryRecognizeMapping,
  recoveryRequestEmployee,
  recoveryRequestPaid,
  recoveryRow,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r67-native';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8',
);
const rustReads = () => src('native_read_sql.rs');
const rustGuards = () => src('native_guard_sql.rs');

// Verbatim retired literals from expenses.ts, expense-ai.ts,
// technology-provisioning-facts.ts and people-lifecycle-jobs.ts. `$n` binds
// became positional `?` binds. Byte-identity oracles only.
const DECISIONS = "SELECT d.*,COALESCE(p.legal_name,d.actor_id) actor_name FROM expense_decisions d LEFT JOIN hr_people p ON p.user_id=d.actor_id AND p.company_id=? AND p.merged_into_id IS NULL WHERE d.expense_id=? ORDER BY d.created_at DESC";
const PEOPLE = "SELECT p.id,p.legal_name,p.user_id,e.branch_id FROM hr_people p JOIN hr_engagements e ON e.id=(SELECT id FROM hr_engagements WHERE person_id=p.id AND status='active' ORDER BY start_date DESC LIMIT 1) WHERE p.company_id=? AND p.status='active' AND p.merged_into_id IS NULL AND (p.user_id=? OR ((?::text IS NULL OR e.branch_id=?) AND (?::text IS NULL OR e.department_id=?) AND ?=1)) ORDER BY p.legal_name";
const AI_PROPOSALS = "SELECT * FROM expense_ai_proposals WHERE expense_id=? AND company_id=? AND payment_draft_id IS NOT DISTINCT FROM ? ORDER BY created_at DESC LIMIT 5";
const AI_EXISTING = "SELECT id,state FROM expense_ai_proposals WHERE company_id=? AND expense_id=? AND payment_draft_id IS NOT DISTINCT FROM ? AND stage=? AND source_version=? AND evidence_digest=? AND provider_json=? AND actor_json=? ORDER BY created_at DESC LIMIT 1";
const AI_ROW = "SELECT * FROM expense_ai_proposals WHERE id=?";
const AI_LEASE = "SELECT 1 FROM expense_ai_proposals WHERE id=? AND state='running' AND lease_token=?";
const AI_QUEUED = "SELECT id FROM expense_ai_proposals WHERE (state='queued' OR (state='running' AND claim_until<?)) AND (?::text IS NULL OR expense_id=?) ORDER BY created_at LIMIT 2";
const TECH_APPLICATIONS = "SELECT ap.*,people_application_active(ap.id,?) active FROM people_applied_packages ap WHERE company_id=? ORDER BY created_at DESC";
const TECH_ACTIVE = "SELECT ap.* FROM people_applied_packages ap WHERE company_id=? AND ended_at IS NULL ORDER BY id";
const TECH_ENGAGEMENT = "SELECT e.*,p.legal_name,p.user_id,p.status person_status FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.id=? AND e.company_id=? AND p.merged_into_id IS NULL";
const TECH_RESTORATION = "SELECT 1 FROM people_lifecycle_cases c WHERE c.company_id=? AND c.engagement_id=? AND c.status='completed' AND c.workflow='placement' AND c.kind IN ('onboarding','transfer') AND c.effective_at>(SELECT max(effective_at) FROM people_access_cutoffs WHERE company_id=? AND person_id=? AND cancelled_at IS NULL AND restored_at IS NULL)";
const TECH_POSITION = "SELECT package_id,revision FROM people_position_packages WHERE company_id=? AND position_id=?";
const TECH_REVISION = "SELECT r.definition FROM people_package_revisions r WHERE r.company_id=? AND r.package_id=? AND r.revision=?";
const TECH_IN_PROGRESS = "SELECT 1 FROM people_provision_operations op, jsonb_array_elements(op.evidence->'plans') p WHERE op.company_id=? AND op.status IN ('queued','running','retry','pending_review') AND p->>'personId'=?";
const TECH_REVIEWER = "SELECT people_person_user(?,?,?) same";
const TECH_GRANT_USER = "SELECT people_person_user(?,?,?) ok";
const TECH_DUE = "SELECT id FROM people_provision_operations WHERE status IN ('queued','running','retry') ORDER BY created_at LIMIT 30";
const TECH_RESTORED = "SELECT 1 FROM people_lifecycle_cases WHERE company_id=? AND engagement_id=? AND status='completed' AND workflow='placement' AND kind IN ('onboarding','transfer') AND effective_at>?";
const JOB_SAVED = "SELECT review_snapshot FROM people_lifecycle_cases WHERE id=?";
const JOB_COMPENSATION = "SELECT 1 FROM hr_compensation_revisions WHERE engagement_id=? LIMIT 1";
const JOB_POLICY = "SELECT a.id,a.effective_from,a.effective_to,p.policy_key FROM leave_policy_assignments a JOIN leave_policy_versions p ON p.id=a.policy_version_id WHERE a.company_id=? AND a.engagement_id=? AND (a.effective_to IS NULL OR a.effective_to>=?) ORDER BY a.effective_from DESC LIMIT 1";
const JOB_ACTIVE = "SELECT people_case_active(?,?) ok";
// r26 tail literals retired from payroll-statutory.ts, overtime.ts and
// payroll-readiness.ts. Byte-identity oracles only.
const THAI_PROFILE = 'SELECT * FROM hr_thai_payroll_profiles WHERE id=? AND company_id=?';
const THAI_PRIOR = "SELECT i.id,i.run_id,r.version run_version,r.input_digest,i.result_json,r.pay_date FROM hr_payroll_items i JOIN hr_payroll_runs r ON r.id=i.run_id WHERE r.company_id=? AND i.engagement_id=? AND r.status='posted' AND r.currency='THB' AND r.pay_date>? AND r.pay_date<=? AND r.id<>? AND r.pay_date>=? ORDER BY r.pay_date,i.id";
const OT_ELIGIBLE = 'SELECT eligible FROM overtime_eligibility WHERE company_id=? AND engagement_id=?';
const OT_PREVIEW = 'SELECT (extract(epoch FROM (?::timestamp AT TIME ZONE ?))*1000)::bigint starts_at,(extract(epoch FROM (?::timestamp AT TIME ZONE ?))*1000)::bigint ends_at,\n to_char((?::timestamp AT TIME ZONE ?) AT TIME ZONE ?,\'YYYY-MM-DD"T"HH24:MI\') local_start,to_char((?::timestamp AT TIME ZONE ?) AT TIME ZONE ?,\'YYYY-MM-DD"T"HH24:MI\') local_end';
const OT_OVERLAP = "SELECT id FROM overtime_requests WHERE company_id=? AND engagement_id=? AND id IS DISTINCT FROM ? AND state NOT IN ('draft','withdrawn','rejected') AND starts_at<? AND ends_at>? LIMIT 1";
const OT_ROSTER = "SELECT 1 FROM people_roster_shifts s JOIN people_roster_weeks w ON w.id=s.week_id JOIN people_roster_assignments a ON a.shift_id=s.id WHERE s.id=? AND w.company_id=? AND w.state='published' AND s.state='active' AND a.state='assigned' AND a.engagement_id=?";
const OT_REVIEWER = 'SELECT legal_name FROM hr_people WHERE company_id=? AND user_id=?';
const OT_RECORD = 'SELECT * FROM overtime_requests WHERE id=? AND company_id=?';
const OT_CONFLICT = "SELECT id FROM hr_time_entries WHERE company_id=? AND engagement_id=? AND work_date BETWEEN ? AND ? AND overtime_hours>0 AND status IN ('draft','submitted','approved') LIMIT 1";
const PENDING_TIME = "SELECT COUNT(*) AS count FROM hr_time_entries t JOIN hr_engagements e ON e.id=t.engagement_id WHERE e.company_id=? AND e.pay_group_id=? AND t.work_date BETWEEN ? AND ? AND t.status IN ('draft','submitted')";
const CONTRACTORS = "SELECT COUNT(*) AS count FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=? AND e.pay_group_id=? AND e.worker_type='contractor' AND e.status IN ('active','ended') AND p.status='active' AND e.start_date<=? AND (e.end_date IS NULL OR e.end_date>=?)";

const cases = [
  { name: 'expense-decisions', kind: 'people_payroll_rd_expense_decisions', sql: DECISIONS, values: ['company', 'expense-1'], rs: 'EXPENSE_DECISIONS', run: (db: never) => expenseDecisions(db, 'company', 'expense-1') },
  { name: 'expense-people', kind: 'people_payroll_rd_expense_people_options', sql: PEOPLE, values: ['company', 'user-1', 'branch-1', 'branch-1', 'dep-1', 'dep-1', 1], rs: 'EXPENSE_PEOPLE_OPTIONS', run: (db: never) => expensePeopleOptions(db, 'company', 'user-1', 'branch-1', 'dep-1', 1) },
  { name: 'ai-proposals', kind: 'people_payroll_rd_expense_ai_proposals', sql: AI_PROPOSALS, values: ['expense-1', 'company', 'draft-1'], rs: 'EXPENSE_AI_PROPOSALS', run: (db: never) => expenseAiProposals(db, 'expense-1', 'company', 'draft-1') },
  { name: 'ai-existing', kind: 'people_payroll_rd_expense_ai_existing', sql: AI_EXISTING, values: ['company', 'expense-1', null, 'draft', 3, 'digest', '{}', '{}'], rs: 'EXPENSE_AI_EXISTING', run: (db: never) => expenseAiExisting(db, 'company', 'expense-1', null, 'draft', 3, 'digest', '{}', '{}') },
  { name: 'ai-row', kind: 'people_payroll_rd_expense_ai_proposal_row', sql: AI_ROW, values: ['proposal-1'], rs: 'EXPENSE_AI_PROPOSAL_ROW', run: (db: never) => expenseAiProposalRow(db, 'proposal-1') },
  { name: 'ai-lease', kind: 'people_payroll_rd_expense_ai_lease', sql: AI_LEASE, values: ['proposal-1', 'lease-1'], rs: 'EXPENSE_AI_LEASE', run: (db: never) => expenseAiLease(db, 'proposal-1', 'lease-1') },
  { name: 'ai-queued', kind: 'people_payroll_rd_expense_ai_queued', sql: AI_QUEUED, values: [1000, null, null], rs: 'EXPENSE_AI_QUEUED', run: (db: never) => expenseAiQueued(db, 1000, null) },
  { name: 'tech-applications', kind: 'people_payroll_rd_tech_applications', sql: TECH_APPLICATIONS, values: [1000, 'company'], rs: 'TECH_APPLICATIONS', run: (db: never) => techApplications(db, 'company', 1000) },
  { name: 'tech-active-applications', kind: 'people_payroll_rd_tech_active_applications', sql: TECH_ACTIVE, values: ['company'], rs: 'TECH_ACTIVE_APPLICATIONS', run: (db: never) => techActiveApplications(db, 'company') },
  { name: 'tech-engagement', kind: 'people_payroll_rd_tech_engagement', sql: TECH_ENGAGEMENT, values: ['eng-1', 'company'], rs: 'TECH_ENGAGEMENT', run: (db: never) => techEngagement(db, 'eng-1', 'company') },
  { name: 'tech-restoration', kind: 'people_payroll_rd_tech_restoration_placement', sql: TECH_RESTORATION, values: ['company', 'eng-1', 'company', 'person-1'], rs: 'TECH_RESTORATION_PLACEMENT', run: (db: never) => techRestorationPlacement(db, 'company', 'eng-1', 'person-1') },
  { name: 'tech-position', kind: 'people_payroll_rd_tech_position_package', sql: TECH_POSITION, values: ['company', 'position-1'], rs: 'TECH_POSITION_PACKAGE', run: (db: never) => techPositionPackage(db, 'company', 'position-1') },
  { name: 'tech-revision', kind: 'people_payroll_rd_tech_package_revision', sql: TECH_REVISION, values: ['company', 'package-1', 2], rs: 'TECH_PACKAGE_REVISION', run: (db: never) => techPackageRevision(db, 'company', 'package-1', 2) },
  { name: 'tech-in-progress', kind: 'people_payroll_rd_tech_person_in_progress', sql: TECH_IN_PROGRESS, values: ['company', 'person-1'], rs: 'TECH_PERSON_IN_PROGRESS', run: (db: never) => techPersonInProgress(db, 'company', 'person-1') },
  { name: 'tech-reviewer', kind: 'people_payroll_rd_tech_reviewer_is_person', sql: TECH_REVIEWER, values: ['company', 'person-1', 'user-1'], rs: 'TECH_REVIEWER_IS_PERSON', run: (db: never) => techReviewerIsPerson(db, 'company', 'person-1', 'user-1') },
  { name: 'tech-grant-user', kind: 'people_payroll_rd_tech_grant_user_is_person', sql: TECH_GRANT_USER, values: ['company', 'person-1', 'user-1'], rs: 'TECH_GRANT_USER_IS_PERSON', run: (db: never) => techGrantUserIsPerson(db, 'company', 'person-1', 'user-1') },
  { name: 'tech-due', kind: 'people_payroll_rd_tech_due_operations', sql: TECH_DUE, values: [], rs: 'TECH_DUE_OPERATIONS', run: (db: never) => techDueOperations(db) },
  { name: 'tech-restored', kind: 'people_payroll_rd_tech_restored_placement', sql: TECH_RESTORED, values: ['company', 'eng-1', 500], rs: 'TECH_RESTORED_PLACEMENT', run: (db: never) => techRestoredPlacement(db, 'company', 'eng-1', 500) },
  { name: 'job-saved', kind: 'people_payroll_rd_lifecycle_job_saved', sql: JOB_SAVED, values: ['case-1'], rs: 'LIFECYCLE_JOB_SAVED', run: (db: never) => lifecycleJobSaved(db, 'case-1') },
  { name: 'job-compensation', kind: 'people_payroll_rd_lifecycle_compensation_exists', sql: JOB_COMPENSATION, values: ['eng-1'], rs: 'LIFECYCLE_COMPENSATION_EXISTS', run: (db: never) => lifecycleCompensationExists(db, 'eng-1') },
  { name: 'job-policy', kind: 'people_payroll_rd_lifecycle_prior_policy', sql: JOB_POLICY, values: ['company', 'eng-1', '2026-01-01'], rs: 'LIFECYCLE_PRIOR_POLICY', run: (db: never) => lifecyclePriorPolicy(db, 'company', 'eng-1', '2026-01-01') },
  { name: 'job-active', kind: 'people_payroll_rd_lifecycle_case_active', sql: JOB_ACTIVE, values: ['case-1', 1000], rs: 'LIFECYCLE_CASE_ACTIVE', run: (db: never) => lifecycleCaseActive(db, 'case-1', 1000) },
  { name: 'thai-profile', kind: 'people_payroll_rd_thai_payroll_profile', sql: THAI_PROFILE, values: ['profile-1', 'company'], rs: 'THAI_PAYROLL_PROFILE', run: (db: never) => thaiPayrollProfile(db, 'profile-1', 'company') },
  { name: 'thai-prior', kind: 'people_payroll_rd_thai_payroll_prior_items', sql: THAI_PRIOR, values: ['company', 'eng-1', '2026-01-01', '2026-12-31', 'item-1', '2026-03-01'], rs: 'THAI_PAYROLL_PRIOR_ITEMS', run: (db: never) => thaiPayrollPriorItems(db, 'company', 'eng-1', '2026-01-01', '2026-12-31', 'item-1', '2026-03-01') },
  { name: 'ot-eligibility', kind: 'people_payroll_rd_overtime_eligibility', sql: OT_ELIGIBLE, values: ['company', 'eng-1'], rs: 'OVERTIME_ELIGIBILITY', run: (db: never) => overtimeEligibility(db, 'company', 'eng-1') },
  { name: 'ot-preview', kind: 'people_payroll_rd_overtime_preview_time', sql: OT_PREVIEW, values: ['2026-01-01T09:00', 'Asia/Bangkok', '2026-01-01T18:00', 'Asia/Bangkok', '2026-01-01T09:00', 'Asia/Bangkok', 'Asia/Bangkok', '2026-01-01T18:00', 'Asia/Bangkok', 'Asia/Bangkok'], rs: 'OVERTIME_PREVIEW_TIME', run: (db: never) => overtimePreviewTime(db, '2026-01-01T09:00', 'Asia/Bangkok', '2026-01-01T18:00', 'Asia/Bangkok', '2026-01-01T09:00', 'Asia/Bangkok', 'Asia/Bangkok', '2026-01-01T18:00', 'Asia/Bangkok', 'Asia/Bangkok') },
  { name: 'ot-overlap', kind: 'people_payroll_rd_overtime_overlap', sql: OT_OVERLAP, values: ['company', 'eng-1', 'ot-1', 200, 100], rs: 'OVERTIME_OVERLAP', run: (db: never) => overtimeOverlap(db, 'company', 'eng-1', 'ot-1', 200, 100) },
  { name: 'ot-roster', kind: 'people_payroll_rd_overtime_roster_shift_effect', sql: OT_ROSTER, values: ['shift-1', 'company', 'eng-1'], rs: 'OVERTIME_ROSTER_SHIFT_EFFECT', run: (db: never) => overtimeRosterShiftEffect(db, 'shift-1', 'company', 'eng-1') },
  { name: 'ot-reviewer', kind: 'people_payroll_rd_overtime_reviewer', sql: OT_REVIEWER, values: ['company', 'user-1'], rs: 'OVERTIME_REVIEWER', run: (db: never) => overtimeReviewer(db, 'company', 'user-1') },
  { name: 'ot-record', kind: 'people_payroll_rd_overtime_record', sql: OT_RECORD, values: ['ot-1', 'company'], rs: 'OVERTIME_RECORD', run: (db: never) => overtimeRecord(db, 'ot-1', 'company') },
  { name: 'ot-conflict', kind: 'people_payroll_rd_overtime_time_conflict', sql: OT_CONFLICT, values: ['company', 'eng-1', '2026-01-01', '2026-01-31'], rs: 'OVERTIME_TIME_CONFLICT', run: (db: never) => overtimeTimeConflict(db, 'company', 'eng-1', '2026-01-01', '2026-01-31') },
  { name: 'pending-time', kind: 'people_payroll_rd_payroll_pending_time_count', sql: PENDING_TIME, values: ['company', 'group-1', '2026-01-01', '2026-01-31'], rs: 'PAYROLL_PENDING_TIME_COUNT', run: (db: never) => payrollPendingTimeCount(db, 'company', 'group-1', '2026-01-01', '2026-01-31') },
  { name: 'contractors', kind: 'people_payroll_rd_payroll_contractor_count', sql: CONTRACTORS, values: ['company', 'group-1', '2026-01-31', '2026-01-01'], rs: 'PAYROLL_CONTRACTOR_COUNT', run: (db: never) => payrollContractorCount(db, 'company', 'group-1', '2026-01-31', '2026-01-01') },
];

const guards = [
  { kind: 'pp_guard_expense_independent_claimant', rs: 'EXPENSE_INDEPENDENT_CLAIMANT', condition: "EXISTS(SELECT 1 FROM finance_expenses x JOIN hr_people p ON p.id=x.employee_id WHERE x.id=? AND p.user_id IS DISTINCT FROM ?)", binds: 2 },
  { kind: 'pp_guard_expense_required_inputs', rs: 'EXPENSE_REQUIRED_INPUTS', condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND length(business_purpose)>=5 AND length(receipt_reference)>=2)", binds: 1 },
  { kind: 'pp_guard_expense_unclaimed', rs: 'EXPENSE_UNCLAIMED', condition: "NOT EXISTS(SELECT 1 FROM hr_payment_batches WHERE source_type='expense' AND source_id=? AND status!='cancelled')", binds: 1 },
  { kind: PP_GUARD_THAI_ENGAGEMENT_VERSION, rs: 'THAI_ENGAGEMENT_VERSION', condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND version=? AND currency='THB' AND worker_type='employee')", binds: 3 },
  { kind: PP_GUARD_THAI_PROFILE_VERSION, rs: 'THAI_PROFILE_VERSION', condition: "EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND status=? AND version=?)", binds: 4 },
  { kind: PP_GUARD_THAI_PROFILE_OVERLAP, rs: 'THAI_PROFILE_OVERLAP', condition: "NOT EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE engagement_id=? AND company_id=? AND tax_year=? AND status='approved' AND effective_from<=? AND effective_to>=?)", binds: 5 },
  { kind: PP_GUARD_THAI_PACK_EFFECTIVE, rs: 'THAI_PACK_EFFECTIVE', condition: "EXISTS(SELECT 1 FROM hr_country_packs WHERE id=? AND status='active' AND record_version=? AND source_digest=? AND rules_json=?)", binds: 4 },
  { kind: PP_GUARD_THAI_PROFILE_APPROVED, rs: 'THAI_PROFILE_APPROVED', condition: "EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND engagement_id=? AND status='approved' AND version=?)", binds: 4 },
  { kind: PP_GUARD_THAI_RETAINED_YTD_COUNT, rs: 'THAI_RETAINED_YTD_COUNT', condition: "(SELECT COUNT(*) FROM hr_payroll_items i JOIN hr_payroll_runs r ON r.id=i.run_id WHERE r.company_id=? AND i.engagement_id=? AND r.status='posted' AND r.currency='THB' AND r.pay_date>? AND r.pay_date<=? AND r.id<>? AND r.pay_date>=?)=?", binds: 7 },
  { kind: PP_GUARD_THAI_RETAINED_YTD_ITEM, rs: 'THAI_RETAINED_YTD_ITEM', condition: "EXISTS(SELECT 1 FROM hr_payroll_items i JOIN hr_payroll_runs r ON r.id=i.run_id WHERE i.id=? AND i.run_id=? AND r.version=? AND r.status='posted' AND r.input_digest=? AND i.result_json=?)", binds: 5 },
];

const envKey = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
const original = process.env[envKey];
beforeEach(() => {
  process.env[envKey] = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44993', timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
  });
});
afterEach(() => {
  if (original === undefined) delete process.env[envKey];
  else process.env[envKey] = original;
  nativeRequest.mockReset();
});

const fakeDb = () => {
  const prepared: string[] = [];
  const bound: unknown[][] = [];
  const db = {
    prepare(sql: string) {
      prepared.push(sql);
      return {
        bind(...values: unknown[]) { bound.push(values); return this; },
        async all() { return { results: [{ ok: true }], success: true, meta: { changes: 0, duration: 0 } }; },
      };
    },
  };
  return { db, prepared, bound };
};

describe('People Payroll r66 native point reads and guards', () => {
  test('every bridge constant is an allow-listed kind, never SQL', () => {
    for (const c of cases) {
      expect(c.kind, c.name).toBe(`people_payroll_rd_${c.rs.toLowerCase()}`);
      expect(c.kind, c.name).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR\s+UPDATE|FOR\s+SHARE/);
    }
  });

  test('the Rust read registry plans each retired literal byte-for-byte with exact binds', () => {
    const registry = rustReads();
    for (const c of cases) {
      expect(c.sql.match(/\?/g) ?? [], c.name).toHaveLength(c.values.length);
      expect(registry, c.name + ' kind').toContain(`"${c.kind}"`);
      expect(registry, c.name + ' literal').toContain(`const SQL_${c.rs}: &str = ${JSON.stringify(c.sql)};`);
      const start = registry.indexOf(`const READ_${c.rs}: NativeReadStatement`);
      expect(start, c.name + ' statement').toBeGreaterThan(-1);
      expect(registry.slice(start, start + 420), c.name + ' bind count').toContain(`bind_count: ${c.values.length},`);
      expect(registry, c.name + ' registry entry').toContain(`READ_${c.rs},`);
    }
    expect(registry).toContain('assert_eq!(READS.len(), 706);');
  });

  test('the Rust guard registry owns each retired condition and bind arity', () => {
    const registry = rustGuards();
    for (const g of guards) {
      expect(registry, g.rs).toContain(`const PP_GUARD_${g.rs}: &str = "${g.kind}";`);
      expect(registry, g.rs).toContain(`condition: ${JSON.stringify(g.condition)}`);
      const start = registry.indexOf(`kind: PP_GUARD_${g.rs}`);
      expect(start, g.rs).toBeGreaterThan(-1);
      expect(registry.slice(start, start + 500), g.rs).toContain(`bind_count: ${g.binds},`);
    }
    expect(registry).toContain('assert_eq!(GUARDS.len(), 211);');
    expect(registry).toContain('NativeGuardStatement');
  });

  test('each wrapper sends its exact kind and binds and runs the planned statement on the caller unit', async () => {
    for (const c of cases) {
      const bodies: { kind: string; values: unknown[] }[] = [];
      nativeRequest.mockImplementationOnce(async (_url: URL, init: RequestInit) => {
        const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
        bodies.push({ kind: body.kind, values: body.values });
        return new Response(JSON.stringify({
          data: { statements: [{ sql: c.sql, values: body.values }] },
        }), { status: 200, headers: { 'content-type': 'application/json' } });
      });
      const { db, prepared, bound } = fakeDb();
      await c.run(db as never);

      expect(bodies, c.name).toEqual([{ kind: c.kind, values: c.values }]);
      expect(bound, c.name + ' caller binds').toEqual([c.values]);
      expect(prepared, c.name + ' planned literal').toEqual([c.sql]);
      const [url, init] = nativeRequest.mock.calls.at(-1) as unknown as [URL, { headers: Record<string, string> }];
      expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/people-payroll/command-plan');
      expect(init.headers.origin).toBe('https://acme.example.com');
      expect(init.headers['x-erpx-context-company']).toBe('company');
    }
  });

  test('the expense callers keep no retired SQL and route their fixed guards natively', () => {
    const expenses = src('expenses.ts');
    for (const literal of [DECISIONS, PEOPLE]) expect(expenses, literal.slice(0, 40)).not.toContain(literal);
    expect(expenses).toContain("import { expenseDecisions, expensePeopleOptions } from './pp-read-tail-r66-native';");
    expect(expenses).toContain('expenseDecisions<ExpenseRow>(write, actor.companyId, id)');
    expect(expenses).toContain('expensePeopleOptions<ExpenseRow>(write, actor.companyId, actor.userId');
    expect(expenses).toContain('pp_guard_expense_independent_claimant');
    expect(expenses).toContain('pp_guard_expense_required_inputs');
    expect(expenses).toContain('"pp_guard_expense_unclaimed"');
    expect(expenses).not.toContain('PP_RD24_UNCLAIMED_EXPENSE_GUARD');
    expect(expenses).toContain('nativePpGuard(');

    const ai = src('expense-ai.ts');
    for (const literal of [AI_PROPOSALS, AI_EXISTING, AI_ROW, AI_LEASE, AI_QUEUED]) expect(ai).not.toContain(literal);
    expect(ai).toContain("import { expenseAiProposals, expenseAiExisting, expenseAiProposalRow, expenseAiLease, expenseAiQueued } from './pp-read-tail-r66-native';");
    expect(ai).toContain('expenseAiProposals<Proposal>(db, id, actor.companyId, paymentId)');
    expect(ai).toContain('expenseAiExisting<{ id: string; state: string }>(');
    expect(ai).toContain('expenseAiProposalRow<Proposal>(db, id)');
    expect(ai).toContain('expenseAiLease<Record<string, unknown>>(db, id, lease)');
    expect(ai).toContain('expenseAiQueued<{ id: string }>(db, Date.now(), id ?? null)');
  });

  test('the technology and lifecycle callers keep no retired SQL while locks and projections stay', () => {
    const tech = src('technology-provisioning-facts.ts');
    for (const literal of [TECH_APPLICATIONS, TECH_ACTIVE, TECH_ENGAGEMENT, TECH_RESTORATION, TECH_REVISION, TECH_IN_PROGRESS, TECH_REVIEWER, TECH_GRANT_USER, TECH_DUE, TECH_RESTORED]) {
      expect(tech, literal.slice(0, 40)).not.toContain(literal);
    }
    expect(tech).not.toContain('ppRd36NumberedTwoPred');
    expect(tech).not.toContain('PP_RD24_PEOPLE_PERSON_USER');
    expect(tech).toContain('transactionDatabase(c)');
    expect(tech).toContain('PP_LOCK_TECH_GRANT');
    expect(tech).toContain('PP_LOCK_TECH_OPERATION');
    expect(tech).toContain('PP_LOCK_TECH_PLACEMENT');
    expect(tech).toContain('PP_LOCK_TECH_RETRY_OPERATION');
    expect(tech).not.toContain('technologyPendingReviewProjection()');
    expect(tech).toContain('people_payroll_rd_tech_operations');
    expect(tech).toContain('techAccessCutoff<');
    expect(tech).toContain('techEffectiveCutoff<');
    expect(tech).not.toContain('ppRd43EffectiveCutoffProjection');

    const jobs = src('people-lifecycle-jobs.ts');
    for (const literal of [JOB_SAVED, JOB_COMPENSATION, JOB_POLICY, JOB_ACTIVE]) expect(jobs).not.toContain(literal);
    expect(jobs).toContain("import { lifecycleJobSaved, lifecycleCompensationExists, lifecyclePriorPolicy, lifecycleCaseActive } from './pp-read-tail-r66-native';");
    expect(jobs).toContain('lifecycleJobSaved<{ review_snapshot: unknown }>(database, id)');
    expect(jobs).toContain('lifecycleCompensationExists<Record<string, unknown>>(database, engagement_id)');
    expect(jobs).toContain('lifecyclePriorPolicy<{');
    expect(jobs).toContain('lifecycleCaseActive<{ ok: boolean }>(database, id, now)');
    expect(jobs).toContain('PP_LOCK_LIFECYCLE_WORKER_TRY');
    expect(jobs).toContain('PP_LOCK_LIFECYCLE_SCHEDULED_CLAIM');
    expect(jobs).toContain('PP_LOCK_LIFECYCLE_CASE_CLAIM');
    expect(jobs).toContain('PP_TX_SERIALIZABLE_BEGIN');
  });

  test('the r26 statutory, overtime and readiness callers keep no retired SQL', () => {
    const statutory = src('payroll-statutory.ts');
    for (const literal of [THAI_PROFILE, THAI_PRIOR]) expect(statutory, literal.slice(0, 40)).not.toContain(literal);
    expect(statutory).toContain('thaiPayrollProfile<Profile>(database, id, companyId)');
    expect(statutory).toContain('thaiPayrollPriorItems<PriorItem>(');
    expect(statutory).toContain('nativePpGuard(PP_GUARD_THAI_ENGAGEMENT_VERSION');
    expect(statutory).toContain('nativePpGuard(PP_GUARD_THAI_PROFILE_VERSION');
    expect(statutory).toContain('nativePpGuard(PP_GUARD_THAI_PROFILE_OVERLAP');
    expect(statutory).toContain('nativePpGuard(PP_GUARD_THAI_PACK_EFFECTIVE');
    expect(statutory).toContain('nativePpGuard(PP_GUARD_THAI_PROFILE_APPROVED');
    expect(statutory).toContain('nativePpGuard(PP_GUARD_THAI_RETAINED_YTD_COUNT');
    expect(statutory).toContain('nativePpGuard(PP_GUARD_THAI_RETAINED_YTD_ITEM');
    expect(statutory).not.toContain("assertion(database");
    expect(statutory).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(statutory).toContain('thaiProfilesOptional');

    const overtime = src('overtime.ts');
    for (const literal of [OT_ELIGIBLE, OT_PREVIEW, OT_OVERLAP, OT_ROSTER, OT_REVIEWER, OT_RECORD, OT_CONFLICT]) expect(overtime).not.toContain(literal);
    expect(overtime).toContain("import {PP_LOCK_OVERTIME_ENGAGEMENT_ROW, PP_LOCK_OVERTIME_REQUEST_ROW, ppLockFirst} from './pp-lock-tail-r68-native';");
    expect(overtime).toContain('overtimeEligibility<{');
    expect(overtime).toContain('overtimePreviewTime<{');
    expect(overtime).toContain('overtimeOverlap<Record<string, unknown>>(database');
    expect(overtime).toContain('overtimeRosterShiftEffect<Record<string, unknown>>(database');
    expect(overtime).toContain('overtimeReviewer<{');
    expect(overtime).toContain('overtimeRecord<OvertimeRow>(database, id, companyId)');
    expect(overtime).toContain('overtimeTimeConflict<Record<string, unknown>>(database');
    expect(overtime).not.toContain('participantSql');
    expect(overtime).toContain('PP_LOCK_OVERTIME_REQUEST_ROW');

    const readiness = src('payroll-readiness.ts');
    for (const literal of [PENDING_TIME, CONTRACTORS]) expect(readiness).not.toContain(literal);
    expect(readiness).toContain('payrollPendingTimeCount<{');
    expect(readiness).toContain('payrollContractorCount<{');
    expect(readiness).not.toContain('PP_RD28_PENDING_TIME_COUNT_SQL');
    expect(readiness).not.toContain('PP_RD28_CONTRACTOR_COUNT_SQL');
  });
});

// Verbatim retired literals from payroll-recoveries.ts, payroll-readiness.ts and
// people-lifecycle.ts. `$n` binds became positional `?` binds. Byte-identity
// oracles only.
const R67_EMPLOYEE = "SELECT e.person_id,p.user_id,p.legal_name FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.id=? AND e.company_id=? AND e.status='active' AND p.status='active' AND p.user_id IS NOT NULL";
const R67_PAID = "SELECT b.id batch_id,s.id settlement_id,s.journal_id,i.reference,i.amount_minor,i.settled_at FROM hr_payment_batches b JOIN hr_payment_batch_items i ON i.batch_id=b.id JOIN hr_payroll_payment_settlements s ON s.batch_id=b.id AND s.batch_item_id=i.id WHERE b.company_id=? AND b.source_type='payroll' AND b.source_id=? AND b.status='settled' AND i.person_id=? AND i.status='settled' ORDER BY s.id";
const R67_CONSENT = "SELECT legal_name FROM hr_people WHERE id=? AND company_id=? AND user_id=? AND status='active' AND merged_into_id IS NULL";
const R67_MAPPING = "SELECT id,version,chart_id,accounts_json FROM hr_payroll_account_mappings WHERE company_id=? AND pay_group_id=? AND status='approved' ORDER BY created_at DESC LIMIT 1";
const R67_ENGAGEMENTS = "SELECT e.id,e.version,e.person_id,e.worker_type,e.employment_type,e.start_date,e.end_date,e.job_title,e.branch_id,e.department_id\n          FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=? AND e.pay_group_id=? AND e.currency=?\n            AND e.worker_type='employee' AND e.status IN ('active','ended') AND p.status='active' AND p.merged_into_id IS NULL\n            AND e.start_date<=? AND (e.end_date IS NULL OR e.end_date>=?) ORDER BY e.id";
const R67_INCOMPLETE = "SELECT COUNT(*) AS count FROM hr_engagements e WHERE e.company_id=? AND e.pay_group_id=? AND e.currency=?\n          AND e.worker_type='employee' AND e.status IN ('active','ended') AND e.start_date<=? AND (e.end_date IS NULL OR e.end_date>=?)\n          AND NOT EXISTS(SELECT 1 FROM hr_compensation_revisions c WHERE c.engagement_id=e.id AND c.currency=?\n            AND c.status IN ('active','approved') AND c.effective_from<=? AND (c.effective_to IS NULL OR c.effective_to>=?))";
const R67_TASKS = 'SELECT * FROM people_preparation_tasks WHERE company_id=? ORDER BY updated_at DESC,id';
const R67_TASKS_DIRECTORY = "SELECT id,position_id,case_id,kind,title,status,assignee_id,version,updated_at,application_id,clearance_type FROM people_preparation_tasks WHERE company_id=? AND (clearance_type IS NULL OR clearance_type='directory') ORDER BY updated_at DESC,id";
const R67_PACKAGE = "SELECT r.* FROM people_package_revisions r JOIN people_access_packages p ON p.company_id=r.company_id AND p.id=r.package_id AND p.published_revision=r.revision WHERE r.company_id=? AND r.package_id=? AND r.revision=?";
const R67_POSITION = "SELECT p.legal_name,e.id,e.version FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=? AND e.position_id=? AND e.status!='ended' ORDER BY e.id";
const R67_DEFINITION = "SELECT definition FROM people_package_revisions WHERE company_id=? AND package_id=? AND revision=?";
const R67_RECOVERY_ROW = 'SELECT * FROM hr_payroll_recoveries WHERE id=? AND company_id=?';
const R67_GRANT_UNASSIGNED = 'SELECT 1 FROM people_lifecycle_grants WHERE case_id=? AND assignment_id IS NULL';
const R67_EVAL_HISTORY = 'SELECT id,kind,version,payload_json,created_at updated_at FROM hr_evaluation_definition_history WHERE id=? AND kind=? AND company_id=? AND version=?';
const R67_EVAL_CURRENT = 'SELECT id,kind,version,payload_json,updated_at FROM hr_evaluation_definitions WHERE id=? AND kind=? AND company_id=?';
const R67_EVAL_ASSESSMENT = 'SELECT * FROM hr_evaluation_assessments WHERE id=? AND company_id=?';
const R67_TEMPLATES = 'SELECT t.*,a.template_version adopted_version FROM people_holding_templates t LEFT JOIN people_template_adoptions a ON a.template_id=t.id AND a.company_id=? WHERE t.holding_id=? ORDER BY t.name';
const R67_TEMPLATE = 'SELECT * FROM people_holding_templates WHERE id=? AND holding_id=?';
const R67_SOURCE_IMAGE = "SELECT (to_jsonb(c)-'status'-'version'-'updated_at'-'attempts'-'last_error'-'next_attempt_at')::text image FROM people_lifecycle_cases c WHERE id=?";
const R67_HIRE_MATCHES = 'SELECT id,version,status,merged_into_id FROM hr_people WHERE company_id=? AND lower(email)=lower(?)';
const R67_HIRE_PAY_GROUP = "SELECT id,currency,frequency FROM hr_pay_groups WHERE id=? AND company_id=? AND status='active'";
const R67_HIRE_PERSON = 'SELECT id,version,status,merged_into_id FROM hr_people WHERE id=? AND company_id=?';
const R67_TECH_ACCESS_CUTOFF = "SELECT 1 FROM people_access_cutoffs WHERE company_id=? AND person_id=? AND cancelled_at IS NULL AND restored_at IS NULL AND effective_at<=?";
const R67_TECH_EFFECTIVE_CUTOFF = "SELECT max(effective_at) at FROM people_access_cutoffs WHERE company_id=? AND person_id=? AND cancelled_at IS NULL AND restored_at IS NULL AND effective_at<=?";
const R67_RETIREMENT_TASKS = "SELECT t.*,p.legal_name,c.status case_status,e.branch_id,e.department_id FROM people_preparation_tasks t JOIN people_lifecycle_cases c ON c.id=t.case_id AND c.company_id=t.company_id JOIN hr_engagements e ON e.id=c.engagement_id AND e.company_id=c.company_id JOIN hr_people p ON p.id=c.person_id AND p.company_id=c.company_id WHERE t.company_id=? AND t.clearance_type IS NOT NULL AND (?::text IS NULL OR e.branch_id=?) AND (?::text IS NULL OR e.department_id=?)";
const R67_RETIREMENT_CASE_ROW = 'SELECT c.id,c.status,c.effective_at,c.definition,p.legal_name FROM people_lifecycle_cases c JOIN hr_people p ON p.id=c.person_id AND p.company_id=c.company_id WHERE c.id=? AND c.company_id=?';
const R67_RETIREMENT_CASE_TASKS = 'SELECT * FROM people_preparation_tasks WHERE case_id=? AND company_id=? ORDER BY id';
const R67_RETIREMENT_FINAL_PAYS = "SELECT fp.task_id,fp.id preparation_id,fp.run_id,fp.status,fp.version,r.pay_group_id,r.currency,r.period_start,r.period_end,r.pay_date,r.status run_status,r.version run_version\n   FROM hr_payroll_final_pay_preparations fp JOIN hr_payroll_runs r ON r.id=fp.run_id\n   WHERE fp.company_id=? AND fp.case_id=? ORDER BY fp.created_at DESC";
const R67_RETIREMENT_FINAL_PAY_OPTIONS = "SELECT t.id task_id,e.pay_group_id,e.currency,COALESCE(e.end_date,c.definition->>'lastWorkingDate') last_working_date\n   FROM people_preparation_tasks t JOIN people_lifecycle_cases c ON c.id=t.case_id AND c.company_id=t.company_id JOIN hr_engagements e ON e.id=c.engagement_id AND e.company_id=c.company_id\n   WHERE t.company_id=? AND t.case_id=? AND t.clearance_type='payroll'";
const R67_RETIREMENT_ACCESS_ENDED = 'SELECT 1 FROM people_access_cutoffs WHERE company_id=? AND case_id=? AND cancelled_at IS NULL AND effective_at<=? AND restored_at IS NULL';
const R67_RETIREMENT_COUNTRY_PACKS = "SELECT id,version,effective_from,effective_to FROM hr_country_packs WHERE country_code='TH' AND status='active' AND adapter_id='thai-payroll-v1' ORDER BY effective_from DESC,id";
const R67_PREVIEW_RUN = "SELECT r.id,r.company_id,r.pay_group_id,r.period_start,r.period_end,r.pay_date,r.currency,r.status,r.version,r.revision,g.timezone,\n          g.overtime_multiplier_bps,g.proration_method FROM hr_payroll_runs r JOIN hr_pay_groups g ON g.id=r.pay_group_id\n          WHERE r.id=? AND r.mode='preview' AND r.created_by='system:payroll-schedule' AND r.status IN ('draft','failed')\n            AND g.status='active' AND g.schedule_enabled=TRUE FOR UPDATE OF r SKIP LOCKED";
const r67Locks = [
  { kind: PP_LOCK_LIFECYCLE_WORKER_TRY, sql: 'SELECT pg_try_advisory_xact_lock(821039320) AS available', values: [] },
  { kind: PP_LOCK_LIFECYCLE_SCHEDULED_CLAIM, sql: "SELECT * FROM people_lifecycle_cases WHERE status='scheduled' AND effective_at<=? AND next_attempt_at<=? ORDER BY effective_at,id FOR UPDATE SKIP LOCKED LIMIT 1", values: [1, 1] },
  { kind: PP_LOCK_LIFECYCLE_PERSON_ROW, sql: 'SELECT * FROM hr_people WHERE id=? AND company_id=? FOR UPDATE', values: ['p', 'company'] },
  { kind: PP_LOCK_LIFECYCLE_ENGAGEMENT_ROW, sql: 'SELECT * FROM hr_engagements WHERE id=? AND person_id=? AND company_id=? FOR UPDATE', values: ['e', 'p', 'company'] },
  { kind: PP_LOCK_LIFECYCLE_CASE_CLAIM, sql: "SELECT c.* FROM people_lifecycle_cases c WHERE c.id=? AND c.company_id=? AND c.status='scheduled' AND c.effective_at<=? AND c.next_attempt_at<=? FOR UPDATE OF c SKIP LOCKED", values: ['c', 'company', 1, 1] },
  { kind: PP_LOCK_PAY_GROUP_IMAGE_SCHEDULE, sql: "SELECT to_jsonb(g)::text image FROM hr_pay_groups g WHERE g.id=? AND g.company_id=? AND g.status='active' AND g.schedule_enabled AND g.schedule_version=? FOR SHARE", values: ['g', 'company', 1] },
  { kind: PP_LOCK_PAY_GROUP_IMAGE_RUN, sql: "SELECT to_jsonb(g)::text image FROM hr_pay_groups g WHERE g.id=? AND g.company_id=? AND g.status='active' AND g.schedule_enabled AND g.timezone=? AND g.overtime_multiplier_bps=? AND g.proration_method=? FOR SHARE", values: ['g', 'company', 'Asia/Bangkok', 10000, 'calendar_days'] },
  { kind: PP_LOCK_PAYROLL_PREVIEW_RUN, sql: R67_PREVIEW_RUN, values: ['r'] },
  { kind: PP_LOCK_RECOVERY_ROW, sql: 'SELECT id FROM hr_payroll_recoveries WHERE id=? FOR UPDATE', values: ['r'] },
  { kind: PP_LOCK_LIFECYCLE_PACKAGE_ROW, sql: 'SELECT * FROM people_access_packages WHERE company_id=? AND id=? FOR UPDATE', values: ['company', 'p'] },
  { kind: PP_LOCK_LIFECYCLE_CASE_ROW, sql: 'SELECT * FROM people_lifecycle_cases WHERE company_id=? AND id=? FOR UPDATE', values: ['company', 'c'] },
  { kind: PP_LOCK_LIFECYCLE_CASE_PENDING_REVIEW, sql: "SELECT * FROM people_lifecycle_cases WHERE company_id=? AND id=? AND status='pending_review' FOR UPDATE", values: ['company', 'c'] },
  { kind: PP_LOCK_LIFECYCLE_GRANT_ROW, sql: 'SELECT * FROM people_lifecycle_grants WHERE id=? AND company_id=? AND case_id=? FOR UPDATE', values: ['g', 'company', 'c'] },
  { kind: PP_LOCK_HOLDING_TEMPLATE_ROW, sql: 'SELECT * FROM people_holding_templates WHERE id=? AND holding_id=? FOR UPDATE', values: ['t', 'h'] },
  { kind: PP_LOCK_LIFECYCLE_SETTINGS_ROW, sql: 'SELECT * FROM people_lifecycle_settings WHERE company_id=? FOR UPDATE', values: ['company'] },
  { kind: PP_LOCK_TECH_GRANT, sql: 'SELECT g.*,ap.person_id,ap.company_id,ap.ended_at,op.status FROM people_provision_grants g JOIN people_applied_packages ap ON ap.id=g.application_id JOIN people_provision_operations op ON op.id=g.operation_id WHERE g.id=? AND ap.company_id=? FOR UPDATE OF g', values: ['g', 'company'] },
  { kind: PP_LOCK_TECH_OPERATION, sql: "SELECT * FROM people_provision_operations WHERE id=? AND status IN ('queued','running','retry') FOR UPDATE SKIP LOCKED", values: ['o'] },
  { kind: PP_LOCK_TECH_PLACEMENT, sql: 'SELECT e.version,e.status,p.status person_status FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.id=? AND e.company_id=? FOR UPDATE OF e', values: ['e', 'company'] },
  { kind: PP_LOCK_TECH_RETRY_OPERATION, sql: 'SELECT * FROM people_provision_operations WHERE id=? AND company_id=? FOR UPDATE', values: ['o', 'company'] },
];

const r67Cases = [
  { name: 'recovery-employee', kind: 'people_payroll_rd_recovery_request_employee', rs: 'RECOVERY_REQUEST_EMPLOYEE', sql: R67_EMPLOYEE, values: ['eng-1', 'company'], run: (db: never) => recoveryRequestEmployee(db, 'eng-1', 'company') },
  { name: 'recovery-paid', kind: 'people_payroll_rd_recovery_request_paid', rs: 'RECOVERY_REQUEST_PAID', sql: R67_PAID, values: ['company', 'run-1', 'person-1'], run: (db: never) => recoveryRequestPaid(db, 'company', 'run-1', 'person-1') },
  { name: 'recovery-consent', kind: 'people_payroll_rd_recovery_consent_name', rs: 'RECOVERY_CONSENT_NAME', sql: R67_CONSENT, values: ['person-1', 'company', 'user-1'], run: (db: never) => recoveryConsentName(db, 'person-1', 'company', 'user-1') },
  { name: 'recovery-mapping', kind: 'people_payroll_rd_recovery_recognize_mapping', rs: 'RECOVERY_RECOGNIZE_MAPPING', sql: R67_MAPPING, values: ['company', 'group-1'], run: (db: never) => recoveryRecognizeMapping(db, 'company', 'group-1') },
  { name: 'drain-engagements', kind: 'people_payroll_rd_drain_scheduled_engagements', rs: 'DRAIN_SCHEDULED_ENGAGEMENTS', sql: R67_ENGAGEMENTS, values: ['company', 'group-1', 'THB', '2026-01-31', '2026-01-01'], run: (db: never) => drainScheduledEngagements(db, 'company', 'group-1', 'THB', '2026-01-31', '2026-01-01') },
  { name: 'drain-incomplete', kind: 'people_payroll_rd_drain_scheduled_incomplete', rs: 'DRAIN_SCHEDULED_INCOMPLETE', sql: R67_INCOMPLETE, values: ['company', 'group-1', 'THB', '2026-01-31', '2026-01-01', 'THB', '2026-01-01', '2026-01-31'], run: (db: never) => drainScheduledIncomplete(db, 'company', 'group-1', 'THB', '2026-01-31', '2026-01-01', 'THB', '2026-01-01', '2026-01-31') },
  { name: 'tasks', kind: 'people_payroll_rd_lifecycle_preparation_tasks', rs: 'LIFECYCLE_PREPARATION_TASKS', sql: R67_TASKS, values: ['company'], run: (db: never) => lifecyclePreparationTasks(db, 'company', true) },
  { name: 'tasks-directory', kind: 'people_payroll_rd_lifecycle_preparation_tasks_directory', rs: 'LIFECYCLE_PREPARATION_TASKS_DIRECTORY', sql: R67_TASKS_DIRECTORY, values: ['company'], run: (db: never) => lifecyclePreparationTasks(db, 'company', false) },
  { name: 'published-package', kind: 'people_payroll_rd_lifecycle_published_package', rs: 'LIFECYCLE_PUBLISHED_PACKAGE', sql: R67_PACKAGE, values: ['company', 'pkg-1', 2], run: (db: never) => lifecyclePublishedPackage(db, 'company', 'pkg-1', 2) },
  { name: 'position-engagements', kind: 'people_payroll_rd_lifecycle_position_engagements', rs: 'LIFECYCLE_POSITION_ENGAGEMENTS', sql: R67_POSITION, values: ['company', 'position-1'], run: (db: never) => lifecyclePositionEngagements(db, 'company', 'position-1') },
  { name: 'revision-by-key', kind: 'people_payroll_rd_lifecycle_revision_by_key', rs: 'LIFECYCLE_REVISION_BY_KEY', sql: R67_DEFINITION, values: ['company', 'pkg-1', 2], run: (db: never) => lifecycleRevisionByKey(db, 'company', 'pkg-1', 2) },
  { name: 'recovery-row', kind: 'people_payroll_rd_recovery_row', rs: 'RECOVERY_ROW', sql: R67_RECOVERY_ROW, values: ['rec-1', 'company'], run: (db: never) => recoveryRow(db, 'rec-1', 'company') },
  { name: 'grant-unassigned', kind: 'people_payroll_rd_lifecycle_grant_unassigned', rs: 'LIFECYCLE_GRANT_UNASSIGNED', sql: R67_GRANT_UNASSIGNED, values: ['case-1'], run: (db: never) => lifecycleGrantUnassigned(db, 'case-1') },
  { name: 'person-user-same', kind: 'people_payroll_rd_tech_reviewer_is_person', rs: 'TECH_REVIEWER_IS_PERSON', sql: 'SELECT people_person_user(?,?,?) same', values: ['company', 'person-1', 'user-1'], run: (db: never) => lifecyclePersonUserSame(db, 'company', 'person-1', 'user-1') },
  { name: 'person-user-ok', kind: 'people_payroll_rd_tech_grant_user_is_person', rs: 'TECH_GRANT_USER_IS_PERSON', sql: 'SELECT people_person_user(?,?,?) ok', values: ['company', 'person-1', 'user-1'], run: (db: never) => lifecyclePersonUserOk(db, 'company', 'person-1', 'user-1') },
  { name: 'eval-history', kind: 'people_payroll_rd_evaluation_definition_history', rs: 'EVALUATION_DEFINITION_HISTORY', sql: R67_EVAL_HISTORY, values: ['def-1', 'skill', 'company', 2], run: (db: never) => evaluationDefinitionRow(db, 'def-1', 'skill', 'company', [2], 2) },
  { name: 'eval-current', kind: 'people_payroll_rd_evaluation_definition_current', rs: 'EVALUATION_DEFINITION_CURRENT', sql: R67_EVAL_CURRENT, values: ['def-1', 'skill', 'company'], run: (db: never) => evaluationDefinitionRow(db, 'def-1', 'skill', 'company', [], undefined) },
  { name: 'eval-assessment', kind: 'people_payroll_rd_evaluation_assessment', rs: 'EVALUATION_ASSESSMENT', sql: R67_EVAL_ASSESSMENT, values: ['assess-1', 'company'], run: (db: never) => evaluationAssessmentRow(db, 'assess-1', 'company') },
  { name: 'templates', kind: 'people_payroll_rd_holding_templates_adopted', rs: 'HOLDING_TEMPLATES_ADOPTED', sql: R67_TEMPLATES, values: ['company', 'holding-1'], run: (db: never) => holdingTemplatesAdopted(db, 'company', 'holding-1') },
  { name: 'template', kind: 'people_payroll_rd_holding_template', rs: 'HOLDING_TEMPLATE', sql: R67_TEMPLATE, values: ['template-1', 'holding-1'], run: (db: never) => holdingTemplate(db, 'template-1', 'holding-1') },
  { name: 'source-image', kind: 'people_payroll_rd_lifecycle_case_source_image', rs: 'LIFECYCLE_CASE_SOURCE_IMAGE', sql: R67_SOURCE_IMAGE, values: ['case-1'], run: (db: never) => lifecycleCaseSourceImage(db, 'case-1') },
  { name: 'hire-matches', kind: 'people_payroll_rd_hire_matches', rs: 'HIRE_MATCHES', sql: R67_HIRE_MATCHES, values: ['company', 'a@b'], run: (db: never) => hireMatches(db, 'company', 'a@b') },
  { name: 'hire-pay-group', kind: 'people_payroll_rd_hire_pay_group', rs: 'HIRE_PAY_GROUP', sql: R67_HIRE_PAY_GROUP, values: ['group-1', 'company'], run: (db: never) => hirePayGroup(db, 'group-1', 'company') },
  { name: 'hire-person', kind: 'people_payroll_rd_hire_person', rs: 'HIRE_PERSON', sql: R67_HIRE_PERSON, values: ['person-1', 'company'], run: (db: never) => hirePerson(db, 'person-1', 'company') },
  { name: 'tech-access-cutoff', kind: 'people_payroll_rd_tech_access_cutoff', rs: 'TECH_ACCESS_CUTOFF', sql: R67_TECH_ACCESS_CUTOFF, values: ['company', 'person-1', 1], run: (db: never) => techAccessCutoff(db, 'company', 'person-1', 1) },
  { name: 'tech-effective-cutoff', kind: 'people_payroll_rd_tech_effective_cutoff', rs: 'TECH_EFFECTIVE_CUTOFF', sql: R67_TECH_EFFECTIVE_CUTOFF, values: ['company', 'person-1', 1], run: (db: never) => techEffectiveCutoff(db, 'company', 'person-1', 1) },
  { name: 'retirement-tasks', kind: 'people_payroll_rd_retirement_tasks', rs: 'RETIREMENT_TASKS', sql: R67_RETIREMENT_TASKS, values: ['company', null, null, null, null], run: (db: never) => clearanceTasks(db, 'company', null, null, null, null) },
  { name: 'retirement-case-row', kind: 'people_payroll_rd_retirement_case_row', rs: 'RETIREMENT_CASE_ROW', sql: R67_RETIREMENT_CASE_ROW, values: ['case-1', 'company'], run: (db: never) => clearanceCaseRow(db, 'case-1', 'company') },
  { name: 'retirement-case-tasks', kind: 'people_payroll_rd_retirement_case_tasks', rs: 'RETIREMENT_CASE_TASKS', sql: R67_RETIREMENT_CASE_TASKS, values: ['case-1', 'company'], run: (db: never) => clearanceCaseTasks(db, 'case-1', 'company') },
  { name: 'retirement-final-pays', kind: 'people_payroll_rd_retirement_final_pays', rs: 'RETIREMENT_FINAL_PAYS', sql: R67_RETIREMENT_FINAL_PAYS, values: ['company', 'case-1'], run: (db: never) => clearanceFinalPays(db, 'company', 'case-1') },
  { name: 'retirement-final-pay-options', kind: 'people_payroll_rd_retirement_final_pay_options', rs: 'RETIREMENT_FINAL_PAY_OPTIONS', sql: R67_RETIREMENT_FINAL_PAY_OPTIONS, values: ['company', 'case-1'], run: (db: never) => clearanceFinalPayOptions(db, 'company', 'case-1') },
  { name: 'retirement-access-ended', kind: 'people_payroll_rd_retirement_access_ended', rs: 'RETIREMENT_ACCESS_ENDED', sql: R67_RETIREMENT_ACCESS_ENDED, values: ['company', 'case-1', 1], run: (db: never) => clearanceAccessEnded(db, 'company', 'case-1', 1) },
  { name: 'retirement-country-packs', kind: 'people_payroll_rd_retirement_country_packs', rs: 'RETIREMENT_COUNTRY_PACKS', sql: R67_RETIREMENT_COUNTRY_PACKS, values: [], run: (db: never) => clearanceCountryPacks(db) },
];

const r67Guards = [
  { kind: PP_GUARD_RECOVERY_SOURCE_BOUND, rs: 'RECOVERY_SOURCE_BOUND', condition: "?+(SELECT COALESCE(SUM(amount_minor),0) FROM hr_payroll_recoveries WHERE original_item_id=? AND status NOT IN ('declined','rejected','cancelled'))<=(SELECT net_minor FROM hr_payroll_items WHERE id=? AND status='posted')", binds: 3 },
  { kind: PP_GUARD_RECOVERY_OWN_CONSENT, rs: 'RECOVERY_OWN_CONSENT', condition: "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=? AND company_id=? AND version=? AND status='consent_pending' AND employee_user_id=?)", binds: 4 },
  { kind: PP_GUARD_RECOVERY_RECOGNITION_VERSION, rs: 'RECOVERY_RECOGNITION_VERSION', condition: "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=? AND company_id=? AND version=? AND status='approved' AND consent_sha256=?)", binds: 4 },
  { kind: PP_GUARD_EXPENSE_REVIEW_VERSION, rs: 'EXPENSE_REVIEW_VERSION', condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('in_review'))", binds: 3 },
  { kind: PP_GUARD_EXPENSE_APPROVED_VERSION, rs: 'EXPENSE_APPROVED_VERSION', condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('approved'))", binds: 3 },
  { kind: PP_GUARD_EXPENSE_POSTED_VERSION, rs: 'EXPENSE_POSTED_VERSION', condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('posted'))", binds: 3 },
  { kind: PP_GUARD_EXPENSE_CANCEL_VERSION, rs: 'EXPENSE_CANCEL_VERSION', condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND cancelled_at IS NULL AND status IN ('draft','rejected','in_review'))", binds: 3 },
  { kind: PP_GUARD_EXPENSE_ACCOUNTING_VERSION, rs: 'EXPENSE_ACCOUNTING_VERSION', condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND workflow_stage='accounts_review' AND cancelled_at IS NULL)", binds: 3 },
  { kind: PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION, rs: 'EXPENSE_PAYMENT_DRAFT_VERSION', condition: "EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND version=? AND status='draft')", binds: 2 },
  { kind: PP_GUARD_EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION, rs: 'EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION', condition: "EXISTS(SELECT 1 FROM expense_payment_drafts WHERE id=? AND company_id=? AND version=? AND status='draft')", binds: 3 },
  { kind: PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION, rs: 'EXPENSE_PAYMENT_CLAIM_VERSION', condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='posted' AND workflow_stage='payment')", binds: 3 },
  { kind: PP_GUARD_EXPENSE_GL_RETURN_VERSION, rs: 'EXPENSE_GL_RETURN_VERSION', condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='approved' AND workflow_stage='gl_posting' AND journal_id IS NULL)", binds: 3 },
  { kind: PP_GUARD_EXPENSE_ACCOUNTING_APPROVAL_VERSION, rs: 'EXPENSE_ACCOUNTING_APPROVAL_VERSION', condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='in_review' AND workflow_stage='accounts_approval' AND cancelled_at IS NULL)", binds: 3 },
  { kind: PP_GUARD_EXPENSE_DECISION_VERSION, rs: 'EXPENSE_DECISION_VERSION', condition: "EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND version=? AND status='in_review' AND cancelled_at IS NULL)", binds: 3 },
  { kind: PP_GUARD_RECOVERY_REVIEW_VERSION, rs: 'RECOVERY_REVIEW_VERSION', condition: "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=? AND company_id=? AND version=? AND status=?)", binds: 4 },
  { kind: PP_GUARD_RECOVERY_CURRENT_MAPPING, rs: 'RECOVERY_CURRENT_MAPPING', condition: "EXISTS(SELECT 1 FROM hr_payroll_account_mappings WHERE id=? AND company_id=? AND version=? AND status='approved')", binds: 3 },
  { kind: PP_GUARD_READINESS_PAY_GROUP_VERSION, rs: 'READINESS_PAY_GROUP_VERSION', condition: "EXISTS(SELECT 1 FROM hr_pay_groups WHERE id=? AND company_id=? AND status='active' AND overtime_multiplier_bps=? AND proration_method=?)", binds: 4 },
  { kind: PP_GUARD_READINESS_ENGAGEMENT_VERSION, rs: 'READINESS_ENGAGEMENT_VERSION', condition: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND pay_group_id=? AND currency=? AND worker_type='employee' AND version=? AND status IN ('active','ended'))", binds: 5 },
  { kind: PP_GUARD_READINESS_TIME_ENTRY_ROW, rs: 'READINESS_TIME_ENTRY_ROW', condition: "EXISTS(SELECT 1 FROM hr_time_entries WHERE id=? AND engagement_id=? AND version=? AND status='approved' AND work_date=? AND regular_hours=? AND overtime_hours=? AND cost_assignment_id IS NOT DISTINCT FROM ? AND cost_branch_id IS NOT DISTINCT FROM ? AND cost_department_id IS NOT DISTINCT FROM ?)", binds: 9 },
  { kind: PP_GUARD_READINESS_ADVANCE_REPAYMENT, rs: 'READINESS_ADVANCE_REPAYMENT', condition: "EXISTS(SELECT 1 FROM hr_payroll_advance_repayments WHERE id=? AND version=? AND status IN ('open','reserved'))", binds: 2 },
  { kind: PP_GUARD_READINESS_RUN_PREVIEW, rs: 'READINESS_RUN_PREVIEW', condition: "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='preview' AND version=? AND input_digest=?)", binds: 4 },
  { kind: PP_GUARD_HIRE_EMAIL_RECONCILE, rs: 'HIRE_EMAIL_RECONCILE', condition: "NOT EXISTS(SELECT 1 FROM hr_people WHERE company_id=? AND lower(email)=lower(?) AND id<>?)", binds: 3 },
  { kind: PP_GUARD_HIRE_PERSON_VERSION, rs: 'HIRE_PERSON_VERSION', condition: "EXISTS(SELECT 1 FROM hr_people WHERE id=? AND company_id=? AND version=? AND status='active' AND merged_into_id IS NULL)", binds: 3 },
];

describe('People Payroll r67 native point reads and guards', () => {
  test('every bridge constant is an allow-listed kind, never SQL', () => {
    for (const c of r67Cases) {
      expect(c.kind, c.name).toBe(`people_payroll_rd_${c.rs.toLowerCase()}`);
      expect(c.kind, c.name).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR\s+UPDATE|FOR\s+SHARE/);
    }
  });

  test('the Rust read registry plans each retired literal byte-for-byte with exact binds', () => {
    const registry = rustReads();
    for (const c of r67Cases) {
      expect(c.sql.match(/\?/g) ?? [], c.name).toHaveLength(c.values.length);
      expect(registry, c.name + ' kind').toContain(`"${c.kind}"`);
      expect(registry, c.name + ' literal').toContain(`const SQL_${c.rs}: &str = ${JSON.stringify(c.sql)};`);
      const start = registry.indexOf(`const READ_${c.rs}: NativeReadStatement`);
      expect(start, c.name + ' statement').toBeGreaterThan(-1);
      expect(registry.slice(start, start + 420), c.name + ' bind count').toContain(`bind_count: ${c.values.length},`);
      expect(registry, c.name + ' registry entry').toContain(`READ_${c.rs},`);
    }
  });

  test('the Rust guard registry owns each retired condition and bind arity', () => {
    const registry = rustGuards();
    for (const g of r67Guards) {
      expect(registry, g.rs).toContain(`const PP_GUARD_${g.rs}: &str = "${g.kind}";`);
      expect(registry, g.rs).toContain(`condition: ${JSON.stringify(g.condition)}`);
      const start = registry.indexOf(`kind: PP_GUARD_${g.rs}`);
      expect(start, g.rs).toBeGreaterThan(-1);
      expect(registry.slice(start, start + 500), g.rs).toContain(`bind_count: ${g.binds},`);
    }
  });

  test('the Rust lock registry plans each caller-unit lock byte-for-byte with exact binds', () => {
    const registry = src('native_lock_sql.rs');
    for (const l of r67Locks) {
      const rs = l.kind.replace('pp_lock_', '').toUpperCase();
      expect(l.sql.match(/\?/g) ?? [], l.kind).toHaveLength(l.values.length);
      expect(registry, l.kind + ' constant').toContain(`pub const PP_LOCK_${rs}: &str = "${l.kind}";`);
      expect(registry, l.kind + ' literal').toContain(`sql: ${JSON.stringify(l.sql)},`);
      const start = registry.indexOf(`kind: PP_LOCK_${rs},`);
      expect(start, l.kind + ' statement').toBeGreaterThan(-1);
      expect(registry.slice(start, start + 700), l.kind + ' bind count').toContain(`bind_count: ${l.values.length},`);
    }
  });

  test('lock helpers plan each fixed lock and execute it on the caller unit', async () => {
    for (const l of r67Locks) {
      const bodies: { kind: string; values: unknown[] }[] = [];
      nativeRequest.mockImplementationOnce(async (_url: URL, init: RequestInit) => {
        const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
        bodies.push({ kind: body.kind, values: body.values });
        return new Response(JSON.stringify({ data: { sql: l.sql, values: body.values } }), {
          status: 200, headers: { 'content-type': 'application/json' },
        });
      });
      const { db, prepared, bound } = fakeDb();
      const result = await ppLockRows(l.kind, l.values, db as never, 'company');

      expect(bodies, l.kind).toEqual([{ kind: l.kind, values: l.values }]);
      expect(prepared, l.kind + ' planned literal').toEqual([l.sql]);
      expect(bound, l.kind + ' caller binds').toEqual([l.values]);
      expect(result.rows, l.kind).toEqual([{ ok: true }]);
      const [url, init] = nativeRequest.mock.calls.at(-1) as unknown as [URL, { headers: Record<string, string> }];
      expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/people-payroll/lock-plan');
      expect(init.headers.origin).toBe('https://acme.example.com');
    }
  });

  test('each wrapper sends its exact kind and binds and runs the planned statement on the caller unit', async () => {
    for (const c of r67Cases) {
      const bodies: { kind: string; values: unknown[] }[] = [];
      nativeRequest.mockImplementationOnce(async (_url: URL, init: RequestInit) => {
        const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
        bodies.push({ kind: body.kind, values: body.values });
        return new Response(JSON.stringify({
          data: { statements: [{ sql: c.sql, values: body.values }] },
        }), { status: 200, headers: { 'content-type': 'application/json' } });
      });
      const { db, prepared, bound } = fakeDb();
      await c.run(db as never);

      expect(bodies, c.name).toEqual([{ kind: c.kind, values: c.values }]);
      expect(bound, c.name + ' caller binds').toEqual([c.values]);
      expect(prepared, c.name + ' planned literal').toEqual([c.sql]);
      const [url, init] = nativeRequest.mock.calls.at(-1) as unknown as [URL, { headers: Record<string, string> }];
      expect(url.toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/people-payroll/command-plan');
      expect(init.headers.origin).toBe('https://acme.example.com');
      expect(init.headers['x-erpx-context-company']).toBe('company');
    }
  });

  test('the recovery callers keep no retired SQL and route their fixed guards natively', () => {
    const recovery = src('payroll-recoveries.ts');
    for (const literal of [R67_EMPLOYEE, R67_PAID, R67_CONSENT, R67_MAPPING]) expect(recovery, literal.slice(0, 40)).not.toContain(literal);
    expect(recovery).toContain("from './pp-read-tail-r67-native'");
    expect(recovery).toContain('recoveryRequestEmployee<');
    expect(recovery).toContain('recoveryRequestPaid<Row>');
    expect(recovery).toContain('recoveryConsentName(database');
    expect(recovery).toContain('recoveryRecognizeMapping<');
    expect(recovery).toContain('recoveryRow<Row>');
    expect(recovery).toContain('nativePpGuard(PP_GUARD_RECOVERY_SOURCE_BOUND');
    expect(recovery).toContain('nativePpGuard(PP_GUARD_RECOVERY_OWN_CONSENT');
    expect(recovery).toContain('nativePpGuard(PP_GUARD_RECOVERY_RECOGNITION_VERSION');
    expect(recovery).toContain('nativePpGuard(PP_GUARD_RECOVERY_REVIEW_VERSION');
    expect(recovery).toContain('nativePpGuard(PP_GUARD_RECOVERY_CURRENT_MAPPING');
    expect(recovery).not.toContain('ppRd37RecoveryGuard');
    expect(recovery).not.toContain('ppRd26IdCompanyVersionStatusGuard');
    expect(recovery).not.toContain('ppRd27IdCompanyVersionStatusLiteralGuard');
    expect(recovery).toContain('PP_LOCK_ADVISORY');
    expect(recovery).toContain('PP_LOCK_RECOVERY_ROW');
  });

  test('the readiness callers keep no retired SQL while schedule locks stay', () => {
    const readiness = src('payroll-readiness.ts');
    for (const literal of [R67_ENGAGEMENTS, R67_INCOMPLETE]) expect(readiness, literal.slice(0, 40)).not.toContain(literal);
    expect(readiness).toContain('drainScheduledEngagements<');
    expect(readiness).toContain('drainScheduledIncomplete(database');
    expect(readiness).toContain('nativePpGuard(PP_GUARD_READINESS_PAY_GROUP_VERSION');
    expect(readiness).toContain('nativePpGuard(PP_GUARD_READINESS_ENGAGEMENT_VERSION');
    expect(readiness).toContain('nativePpGuard(PP_GUARD_READINESS_TIME_ENTRY_ROW');
    expect(readiness).toContain('nativePpGuard(PP_GUARD_READINESS_ADVANCE_REPAYMENT');
    expect(readiness).toContain('nativePpGuard(PP_GUARD_READINESS_RUN_PREVIEW');
    expect(readiness).not.toContain('ppRd37StatusGuard5');
    expect(readiness).not.toContain('ppRd56EngagementGuard');
    expect(readiness).not.toContain('ppRd64TimeEntryIdGuard');
    expect(readiness).toContain('PP_LOCK_PAY_GROUP_IMAGE_SCHEDULE');
    expect(readiness).toContain('PP_LOCK_PAY_GROUP_IMAGE_RUN');
    expect(readiness).toContain('PP_LOCK_PAYROLL_PREVIEW_RUN');
    expect(readiness).not.toContain('ppRd44PurchaseClockProbe');
  });

  test('the lifecycle callers keep no retired SQL while package locks stay', () => {
    const lifecycle = src('people-lifecycle.ts');
    for (const literal of [R67_TASKS, R67_TASKS_DIRECTORY, R67_PACKAGE, R67_POSITION, R67_DEFINITION]) expect(lifecycle, literal.slice(0, 40)).not.toContain(literal);
    expect(lifecycle).toContain('lifecyclePreparationTasks<PreparationTask>');
    expect(lifecycle).toContain('lifecyclePublishedPackage<LifecyclePackageRevisionFact>');
    expect(lifecycle).toContain('lifecyclePositionEngagements<LifecyclePersonFact>');
    expect(lifecycle).toContain('lifecycleRevisionByKey<LifecyclePackageRevisionFact>');
    expect(lifecycle).toContain('lifecyclePersonUserSame<');
    expect(lifecycle).toContain('lifecyclePersonUserOk<');
    expect(lifecycle).toContain('lifecycleGrantUnassigned<');
    expect(lifecycle).not.toContain('PP_RD24_PEOPLE_PERSON_USER');
    expect(lifecycle).not.toContain('SELECT 1 FROM people_lifecycle_grants WHERE case_id=$1 AND assignment_id IS NULL');
    expect(lifecycle).not.toContain('ppRd38SinglePredTail');
    expect(lifecycle).not.toContain('ppRd39NumberedThreePred');
    expect(lifecycle).toContain('PP_LOCK_LIFECYCLE_PACKAGE_ROW');
    expect(lifecycle).toContain('PP_LOCK_LIFECYCLE_CASE_ROW');
    expect(lifecycle).toContain('PP_LOCK_LIFECYCLE_CASE_PENDING_REVIEW');
    expect(lifecycle).toContain('PP_LOCK_LIFECYCLE_GRANT_ROW');
  });

  test('the expense callers route their fixed guards natively', () => {
    const workflow = src('expense-workflow.ts');
    expect(workflow).toContain('nativePpGuard(PP_GUARD_EXPENSE_ACCOUNTING_VERSION');
    expect(workflow).toContain('nativePpGuard(PP_GUARD_EXPENSE_CANCEL_VERSION');
    expect(workflow).toContain('nativePpGuard(PP_GUARD_EXPENSE_GL_RETURN_VERSION');
    expect(workflow).toContain('nativePpGuard(PP_GUARD_EXPENSE_ACCOUNTING_APPROVAL_VERSION');
    expect(workflow).toContain('nativePpGuard(PP_GUARD_EXPENSE_DECISION_VERSION');
    expect(workflow).not.toContain('ppRd48FinanceExpenseVersionGuard');
    expect(workflow).not.toContain('ppRd56ExpenseClaimStatusGuard');

    const payments = src('expense-payments.ts');
    expect(payments.match(/nativePpGuard\(PP_GUARD_EXPENSE_PAYMENT_DRAFT_VERSION/g) ?? []).toHaveLength(2);
    expect(payments).toContain('nativePpGuard(PP_GUARD_EXPENSE_PAYMENT_DRAFT_COMPANY_VERSION');
    expect(payments).toContain('nativePpGuard(PP_GUARD_EXPENSE_PAYMENT_CLAIM_VERSION');
    expect(payments).not.toContain('ppRd21IdVersionStatusGuard');
    expect(payments).not.toContain('ppRd27IdCompanyVersionStatusLiteralGuard');
    expect(payments).not.toContain('ppRd48IdCompanyVersionPairGuard');

    const expenses = src('expenses.ts');
    expect(expenses).toContain('PP_GUARD_EXPENSE_REVIEW_VERSION');
    expect(expenses).toContain('PP_GUARD_EXPENSE_CANCEL_VERSION');
    expect(expenses).toContain('PP_GUARD_EXPENSE_DRAFT_REJECTED');
    expect(expenses).toContain('PP_GUARD_EXPENSE_APPROVED_VERSION');
    expect(expenses).toContain('PP_GUARD_EXPENSE_POSTED_VERSION');
    expect(expenses).not.toContain('ppRd56ExpenseClaimStatusGuard');
  });

  test('the hire-handoff caller keeps no retired SQL and routes reads, guards and its advisory lock natively', () => {
    const handoffs = src('people-handoffs.ts');
    for (const literal of [R67_HIRE_MATCHES, R67_HIRE_PAY_GROUP, R67_HIRE_PERSON]) expect(handoffs).not.toContain(literal);
    expect(handoffs).toContain('hireMatches<');
    expect(handoffs).toContain('hirePayGroup<');
    expect(handoffs).toContain('hirePerson<');
    expect(handoffs).toContain('nativePpGuard(PP_GUARD_HIRE_EMAIL_RECONCILE');
    expect(handoffs).toContain('nativePpGuard(PP_GUARD_HIRE_PERSON_VERSION');
    expect(handoffs).toContain('nativePpLock(PP_LOCK_ADVISORY');
  });

  test('the retirement-clearance caller routes its seven fixed reads natively', () => {
    const retirement = src('retirement-clearance.ts');
    for (const literal of [R67_RETIREMENT_TASKS, R67_RETIREMENT_CASE_ROW, R67_RETIREMENT_CASE_TASKS, R67_RETIREMENT_FINAL_PAYS, R67_RETIREMENT_FINAL_PAY_OPTIONS, R67_RETIREMENT_ACCESS_ENDED, R67_RETIREMENT_COUNTRY_PACKS]) expect(retirement).not.toContain(literal);
    expect(retirement).toContain('clearanceTasks<');
    expect(retirement).toContain('clearanceCaseRow<');
    expect(retirement).toContain('clearanceCaseTasks<');
    expect(retirement).toContain('clearanceFinalPays<');
    expect(retirement).toContain('clearanceFinalPayOptions<');
    expect(retirement).toContain('clearanceAccessEnded(');
    expect(retirement).toContain('clearanceCountryPacks<');
    expect(retirement).not.toContain('ppRd36TwoPredTail');
  });

  test('evaluation, template and lifecycle-job reads route through the native wrappers', () => {
    const evaluation = src('people-evaluation-read.ts');
    for (const literal of [R67_EVAL_HISTORY, R67_EVAL_CURRENT, R67_EVAL_ASSESSMENT]) expect(evaluation, literal.slice(0, 40)).not.toContain(literal);
    expect(evaluation).toContain('evaluationDefinitionRow<');
    expect(evaluation).toContain('evaluationAssessmentRow<AssessmentRow>');
    expect(evaluation).not.toContain("from './pp-read-tail-r36-sources'");
    expect(evaluation).not.toContain("from './pp-read-tail-r25-sources'");

    const templates = src('people-templates.ts');
    for (const literal of [R67_TEMPLATES, R67_TEMPLATE]) expect(templates, literal.slice(0, 40)).not.toContain(literal);
    expect(templates).toContain('holdingTemplatesAdopted<TemplateRow>');
    expect(templates).toContain('holdingTemplate<TemplateRow>');
    expect(templates).not.toContain('ppRd36NumberedTwoPred');

    const jobs = src('people-lifecycle-jobs.ts');
    expect(jobs).not.toContain('sourceImageSql=');
    expect(jobs).toContain('lifecycleCaseSourceImage(database, row.id)');
    expect(jobs).toContain('lifecycleCaseSourceImage(database, selected.id)');
    expect(jobs).toContain('PP_LOCK_LIFECYCLE_CASE_CLAIM');
  });
});
