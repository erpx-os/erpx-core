import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativePeoplePayrollReadAll,
} from './native-people-payroll-read';

/** Owner-native fixed reads (G4 read-tail r69). Each wrapper plans the exact
 * statement in the Rust registry and runs it on the caller's open unit. */

export const PP_GUARD_EXPENSE_AI_EXISTS = 'pp_guard_expense_ai_exists';
export const PP_GUARD_EXPENSE_AI_EVIDENCE_V1 = 'pp_guard_expense_ai_evidence_v1';
export const PP_GUARD_EXPENSE_AI_EVIDENCE_V2_BOUND = 'pp_guard_expense_ai_evidence_v2_bound';
export const PP_GUARD_EXPENSE_AI_EVIDENCE_V2_DRAFT = 'pp_guard_expense_ai_evidence_v2_draft';
export const PP_GUARD_EXPENSE_PAYMENT_CANCEL_PARENT = 'pp_guard_expense_payment_cancel_parent';
export const PP_GUARD_EXPENSE_PAYMENT_CANCEL_NATIVE_SOURCE = 'pp_guard_expense_payment_cancel_native_source';
export const PP_GUARD_EXPENSE_PAYMENT_CANCEL_TREASURY = 'pp_guard_expense_payment_cancel_treasury';
export const PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_RUN = 'pp_guard_attachment_source_payroll_run';
export const PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_ADVANCE = 'pp_guard_attachment_source_payroll_advance';
export const PP_GUARD_ATTACHMENT_SOURCE_PAYROLL_FINAL_PAY = 'pp_guard_attachment_source_payroll_final_pay';
export const PP_GUARD_ATTACHMENT_SOURCE_EXPENSE_CLAIM = 'pp_guard_attachment_source_expense_claim';
export const PP_GUARD_ATTACHMENT_SOURCE_EXPENSE_PAYMENT = 'pp_guard_attachment_source_expense_payment';
export const PP_GUARD_COMMERCE_EXPENSE_CLAIMANT = 'pp_guard_commerce_expense_claimant';
export const PP_GUARD_COMMERCE_EXPENSE_VERSION = 'pp_guard_commerce_expense_version';
export const PP_GUARD_COMMERCE_EXPENSE_UNCLAIMED = 'pp_guard_commerce_expense_unclaimed';
export const PP_GUARD_PAYROLL_DEDUCTION_SOURCE = 'pp_guard_payroll_deduction_source';
export const PP_GUARD_EVAL_ENGAGEMENT_COMPANY_VERSION = 'pp_guard_eval_engagement_company_version';
export const PP_GUARD_BASE_ATTACHMENT_ASSESSMENT_SCOPED = 'pp_guard_base_attachment_assessment_scoped';
export const PP_GUARD_BASE_ATTACHMENT_ASSESSMENT_UNSCOPED = 'pp_guard_base_attachment_assessment_unscoped';
export const PP_GUARD_BASE_ATTACHMENT_PERSON_SCOPED = 'pp_guard_base_attachment_person_scoped';
export const PP_GUARD_BASE_ATTACHMENT_PERSON_UNSCOPED = 'pp_guard_base_attachment_person_unscoped';
export const PP_GUARD_BASE_ATTACHMENT_LIFECYCLE_SCOPED = 'pp_guard_base_attachment_lifecycle_scoped';
export const PP_GUARD_BASE_ATTACHMENT_LIFECYCLE_UNSCOPED = 'pp_guard_base_attachment_lifecycle_unscoped';
export const PP_GUARD_BASE_ATTACHMENT_CLEARANCE_SCOPED = 'pp_guard_base_attachment_clearance_scoped';
export const PP_GUARD_BASE_ATTACHMENT_CLEARANCE_UNSCOPED = 'pp_guard_base_attachment_clearance_unscoped';
export const PP_GUARD_EXPENSE_PAYMENT_CANCEL_DRAFT = 'pp_guard_expense_payment_cancel_draft';

export const PP_LOCK_ROSTER_ASSIGNMENT_AUTHORITY = 'pp_lock_roster_assignment_authority';
export const PP_TX_CONSTRAINTS_IMMEDIATE = 'pp_tx_constraints_immediate';

const all = <T>(kind: string, values: unknown[], db: SqlDatabase) =>
  nativePeoplePayrollReadAll<T>(kind, values, db);

export function hrHolidays<T>(db: SqlDatabase, companyId: string) {
  return all<T>('people_payroll_rd_hr_holidays', [companyId], db).then(r => ({ results: r.results }));
}
export function hrAssignments<T>(db: SqlDatabase, companyId: string, engagementId: string) {
  return all<T>('people_payroll_rd_hr_assignments', [companyId, engagementId], db).then(r => ({ results: r.results }));
}
export function hrFutureLeaves<T>(db: SqlDatabase, companyId: string, today: string, companyId2: string, encoded: string) {
  return all<T>('people_payroll_rd_hr_future_leaves', [companyId, today, companyId2, encoded], db).then(r => ({ results: r.results }));
}
export function hrActivePolicies<T>(db: SqlDatabase, companyId: string) {
  return all<T>('people_payroll_rd_hr_active_policies', [companyId], db).then(r => ({ results: r.results }));
}
export function hrActiveCalendars<T>(db: SqlDatabase, companyId: string) {
  return all<T>('people_payroll_rd_hr_active_calendars', [companyId], db).then(r => ({ results: r.results }));
}
export function projectPeople<T>(db: SqlDatabase, companyId: string, userId: string | null, email: string, personId: string) {
  return all<T>('people_payroll_rd_project_people', [companyId, userId, email, personId], db).then(r => ({ results: r.results }));
}
export function projectEngagements<T>(db: SqlDatabase, companyId: string, personId: string) {
  return all<T>('people_payroll_rd_project_engagements', [companyId, personId], db).then(r => ({ results: r.results }));
}
export function projectActiveSources<T>(db: SqlDatabase, companyId: string) {
  return all<T>('people_payroll_rd_project_active_sources', [companyId], db).then(r => ({ results: r.results }));
}
export function iamCaseImage<T>(db: SqlDatabase, companyId: string, id: string) {
  return all<T>('people_payroll_rd_iam_case_image', [companyId, id], db).then(r => r.results[0] ?? null);
}
export function iamCaseGrants<T>(db: SqlDatabase, companyId: string, id: string) {
  return all<T>('people_payroll_rd_iam_case_grants', [companyId, id], db).then(r => ({ results: r.results }));
}
export function iamPackageRevisions<T>(db: SqlDatabase, companyId: string, id: string) {
  return all<T>('people_payroll_rd_iam_package_revisions', [companyId, id], db).then(r => ({ results: r.results }));
}
export function execReportAccess(db: SqlDatabase, companyId: string, userId: string) {
  return all<Record<string, unknown>>('people_payroll_rd_exec_report_access', [companyId, userId], db).then(r => r.results.length > 0);
}
export function execPreviewAssignment(db: SqlDatabase, companyId: string, userId: string, now: number) {
  return all<Record<string, unknown>>('people_payroll_rd_exec_preview_assignment', [companyId, userId, now], db).then(r => r.results.length > 0);
}
export function iamAccessPackage<T>(db: SqlDatabase, companyId: string, id: string) {
  return all<T>('people_payroll_rd_iam_access_package', [companyId, id], db).then(r => r.results[0] ?? null);
}
export function iamOrgPosition<T>(db: SqlDatabase, companyId: string, id: string) {
  return all<T>('people_payroll_rd_iam_org_position', [companyId, id], db).then(r => r.results[0] ?? null);
}
export function iamPositionPackage<T>(db: SqlDatabase, companyId: string, id: string) {
  return all<T>('people_payroll_rd_iam_position_package', [companyId, id], db).then(r => r.results[0] ?? null);
}
export function iamCaseKindCompany<T>(db: SqlDatabase, companyId: string, id: string) {
  return all<T>('people_payroll_rd_iam_case_kind_company', [companyId, id], db).then(r => r.results[0] ?? null);
}
export function iamCaseKindId<T>(db: SqlDatabase, id: string, companyId: string) {
  return all<T>('people_payroll_rd_iam_case_kind_id', [id, companyId], db).then(r => r.results[0] ?? null);
}
export function iamAssignmentActive(db: SqlDatabase, id: string, companyId: string, userId: string) {
  return all<Record<string, unknown>>('people_payroll_rd_iam_assignment_active', [id, companyId, userId], db)
    .then(r => r.results.length > 0);
}
export function benefitActivePerson<T>(db: SqlDatabase, companyId: string, userId: string) {
  return all<T>('people_payroll_rd_benefit_active_person', [companyId, userId], db).then(r => r.results[0] ?? null);
}
export function benefitSourceWitness(db: SqlDatabase, companyId: string, personId: string) {
  return all<{ image: string }>('people_payroll_rd_benefit_source_witness', [companyId, personId], db).then(r => r.results[0]?.image ?? null);
}
export function benefitReadImage(db: SqlDatabase, companyId: string, personId: string | null, userId: string) {
  return all<{ image: string }>('people_payroll_rd_benefit_read_image', [companyId, personId, userId], db).then(r => r.results[0]?.image ?? null);
}
export function attachPersonBranch<T>(db: SqlDatabase, userId: string, targetId: string, companyId: string) {
  return all<T>('people_payroll_rd_attach_person_branch', [userId, targetId, companyId], db).then(r => r.results[0] ?? null);
}
export function attachCaseScope<T>(db: SqlDatabase, targetId: string, companyId: string) {
  return all<T>('people_payroll_rd_attach_case_scope', [targetId, companyId], db).then(r => r.results[0] ?? null);
}
export function attachTaskScope<T>(db: SqlDatabase, targetId: string, companyId: string) {
  return all<T>('people_payroll_rd_attach_task_scope', [targetId, companyId], db).then(r => r.results[0] ?? null);
}
export function attachAdvanceScope<T>(db: SqlDatabase, userId: string, targetId: string, companyId: string) {
  return all<T>('people_payroll_rd_attach_advance_scope', [userId, targetId, companyId], db).then(r => r.results[0] ?? null);
}
export function attachFinalPayScope<T>(db: SqlDatabase, targetId: string, companyId: string) {
  return all<T>('people_payroll_rd_attach_final_pay_scope', [targetId, companyId], db).then(r => r.results[0] ?? null);
}
export function personLegalName<T>(db: SqlDatabase, id: string, companyId: string) {
  return all<T>('people_payroll_rd_person_legal_name', [id, companyId], db).then(r => r.results[0] ?? null);
}
