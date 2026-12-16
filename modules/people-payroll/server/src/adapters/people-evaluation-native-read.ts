import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativePeoplePayrollReadAll,
} from './native-people-payroll-read';

/** Owner-native evaluation reads. The People Payroll native read port plans the
 * exact statements; this module carries no SQL for these reads. Both the
 * timezone read (today-group and role-period-zone) and the pay-basis row read
 * (workspace basis row and compensation-draft basis) dedupe two TS literals
 * onto one owner read kind each. */
export function evaluationEngagementTimezone(db: SqlDatabase, engagementId: string) {
  return nativePeoplePayrollReadAll<{ timezone: string }>(
    'people_payroll_rd_evaluation_engagement_timezone', [engagementId], db,
  ).then(result => result.results[0] ?? null);
}

export function evaluationPayBasisRow(db: SqlDatabase, id: string, companyId: string, effectiveFrom: string) {
  return nativePeoplePayrollReadAll<{ version: number; payload_json: string }>(
    'people_payroll_rd_evaluation_pay_basis_row', [id, companyId, effectiveFrom], db,
  ).then(result => result.results[0] ?? null);
}
