import 'server-only';
import type { SqlDatabase, SqlResult } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativePeoplePayrollReadAll,
} from './native-people-payroll-read';

/** Owner-native point-read family (G4 read-tail r66). Each wrapper plans the
 * exact statement in the Rust owner registry and runs it on the caller's open
 * unit; this module carries no SQL. */
export function expenseDecisions<T>(db: SqlDatabase, companyId: string, expenseId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_expense_decisions', [companyId, expenseId], db);
}

export function expensePeopleOptions<T>(
  db: SqlDatabase, companyId: string, userId: string,
  branchId: string | null, departmentId: string | null, manage: number,
): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_expense_people_options', [
    companyId, userId, branchId, branchId, departmentId, departmentId, manage,
  ], db);
}

export function expenseAiProposals<T>(db: SqlDatabase, expenseId: string, companyId: string, paymentDraftId: string | null): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_expense_ai_proposals', [expenseId, companyId, paymentDraftId], db);
}

export function expenseAiExisting<T>(
  db: SqlDatabase, companyId: string, expenseId: string, paymentDraftId: string | null,
  stage: string, sourceVersion: number, digest: string, providerJson: string, actorJson: string,
): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_expense_ai_existing', [
    companyId, expenseId, paymentDraftId, stage, sourceVersion, digest, providerJson, actorJson,
  ], db);
}

export function expenseAiProposalRow<T>(db: SqlDatabase, id: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_expense_ai_proposal_row', [id], db);
}

export function expenseAiLease<T>(db: SqlDatabase, id: string, lease: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_expense_ai_lease', [id, lease], db);
}

export function expenseAiQueued<T>(db: SqlDatabase, now: number, expenseId: string | null): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_expense_ai_queued', [now, expenseId, expenseId], db);
}

export function techApplications<T>(db: SqlDatabase, companyId: string, observedNow: number): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_tech_applications', [observedNow, companyId], db);
}

export function techActiveApplications<T>(db: SqlDatabase, companyId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_tech_active_applications', [companyId], db);
}

export function techEngagement<T>(db: SqlDatabase, engagementId: string, companyId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_tech_engagement', [engagementId, companyId], db);
}

export function techRestorationPlacement<T>(db: SqlDatabase, companyId: string, engagementId: string, personId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_tech_restoration_placement', [companyId, engagementId, companyId, personId], db);
}

export function techPositionPackage<T>(db: SqlDatabase, companyId: string, positionId: string | null): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_tech_position_package', [companyId, positionId], db);
}

export function techPackageRevision<T>(db: SqlDatabase, companyId: string, packageId: string, revision: number | null): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_tech_package_revision', [companyId, packageId, revision], db);
}

export function techPersonInProgress<T>(db: SqlDatabase, companyId: string, personId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_tech_person_in_progress', [companyId, personId], db);
}

export function techReviewerIsPerson<T>(db: SqlDatabase, companyId: string, personId: string, userId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_tech_reviewer_is_person', [companyId, personId, userId], db);
}

export function techGrantUserIsPerson<T>(db: SqlDatabase, companyId: string, personId: string, userId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_tech_grant_user_is_person', [companyId, personId, userId], db);
}

export function techDueOperations<T>(db: SqlDatabase): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_tech_due_operations', [], db);
}

export function techRestoredPlacement<T>(db: SqlDatabase, companyId: string, engagementId: string, cutoff: number): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_tech_restored_placement', [companyId, engagementId, cutoff], db);
}

export function lifecycleJobSaved<T>(db: SqlDatabase, id: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_lifecycle_job_saved', [id], db);
}

export function lifecycleCompensationExists<T>(db: SqlDatabase, engagementId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_lifecycle_compensation_exists', [engagementId], db);
}

export function lifecyclePriorPolicy<T>(db: SqlDatabase, companyId: string, engagementId: string, date: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_lifecycle_prior_policy', [companyId, engagementId, date], db);
}

export function lifecycleCaseActive<T>(db: SqlDatabase, id: string, now: number): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_lifecycle_case_active', [id, now], db);
}
