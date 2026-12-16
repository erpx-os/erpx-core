import 'server-only';
import type { SqlDatabase, SqlResult } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativePeoplePayrollReadAll,
  } from './native-people-payroll-read';

/** Owner-native point-read family (G4 read-tail r26). Each wrapper plans the
 * exact statement in the Rust owner registry and runs it on the caller's open
 * unit; this module carries no SQL. */
export const PP_GUARD_THAI_ENGAGEMENT_VERSION = 'pp_guard_thai_engagement_version';
export const PP_GUARD_THAI_PROFILE_VERSION = 'pp_guard_thai_profile_version';
export const PP_GUARD_THAI_PROFILE_OVERLAP = 'pp_guard_thai_profile_overlap';
export const PP_GUARD_THAI_PACK_EFFECTIVE = 'pp_guard_thai_pack_effective';
export const PP_GUARD_THAI_PROFILE_APPROVED = 'pp_guard_thai_profile_approved';
export const PP_GUARD_THAI_RETAINED_YTD_COUNT = 'pp_guard_thai_retained_ytd_count';
export const PP_GUARD_THAI_RETAINED_YTD_ITEM = 'pp_guard_thai_retained_ytd_item';

export function thaiPayrollProfile<T>(db: SqlDatabase, id: string, companyId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_thai_payroll_profile', [id, companyId], db);
}

export function thaiPayrollPriorItems<T>(
  db: SqlDatabase, companyId: string, engagementId: string, openingThroughDate: string,
  payDate: string | undefined, id: string, value: string,
): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_thai_payroll_prior_items', [
    companyId, engagementId, openingThroughDate, payDate, id, value,
  ], db);
}

export function overtimeEligibility<T>(db: SqlDatabase, companyId: string, engagementId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_overtime_eligibility', [companyId, engagementId], db);
}

export function overtimePreviewTime<T>(
  db: SqlDatabase, startLocal: string, timezone: string, endLocal: string, timezone2: string,
  startLocal2: string, timezone3: string, timezone4: string, endLocal2: string, timezone5: string, timezone6: string,
): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_overtime_preview_time', [
    startLocal, timezone, endLocal, timezone2, startLocal2, timezone3, timezone4, endLocal2, timezone5, timezone6,
  ], db);
}

export function overtimeOverlap<T>(
  db: SqlDatabase, companyId: string, engagementId: string, excludeId: string | null,
  endsAt: number, startsAt: number,
): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_overtime_overlap', [
    companyId, engagementId, excludeId, endsAt, startsAt,
  ], db);
}

export function overtimeRosterShiftEffect<T>(
  db: SqlDatabase, rosterShiftId: string, companyId: string, engagementId: string,
): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_overtime_roster_shift_effect', [
    rosterShiftId, companyId, engagementId,
  ], db);
}

export function overtimeReviewer<T>(db: SqlDatabase, companyId: string, userId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_overtime_reviewer', [companyId, userId], db);
}

export function overtimeRecord<T>(db: SqlDatabase, id: string, companyId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_overtime_record', [id, companyId], db);
}

export function overtimeTimeConflict<T>(
  db: SqlDatabase, companyId: string, engagementId: string, from: string, to: string,
): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_overtime_time_conflict', [
    companyId, engagementId, from, to,
  ], db);
}

export function payrollPendingTimeCount<T>(
  db: SqlDatabase, companyId: string, payGroupId: string, periodStart: string, periodEnd: string,
): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_payroll_pending_time_count', [
    companyId, payGroupId, periodStart, periodEnd,
  ], db);
}

export function payrollContractorCount<T>(
  db: SqlDatabase, companyId: string, payGroupId: string, periodEnd: string, periodStart: string,
): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_payroll_contractor_count', [
    companyId, payGroupId, periodEnd, periodStart,
  ], db);
}
