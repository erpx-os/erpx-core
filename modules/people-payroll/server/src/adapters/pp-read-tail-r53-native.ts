import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativePeoplePayrollReadAll,
} from './native-people-payroll-read';

/** Owner-native point reads for the r53 read tail, including the retired r15
 * final-pay validity read. Each kind is planned by the Rust registry and run
 * on the caller's open unit; no SQL or lock lives here. */

export function rosterAssignmentById<T>(db: SqlDatabase, id: string) {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_roster_assignment_by_id', [id], db)
    .then(result => result.results[0] ?? null);
}

export function rosterAssignmentsByShift<T>(db: SqlDatabase, shiftId: string) {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_roster_assignment_by_shift', [shiftId], db)
    .then(result => result.results);
}

export function commandReceiptPrior(db: SqlDatabase, commandId: string, operation: string, actorId: string, companyId: string) {
  return nativePeoplePayrollReadAll<Record<string, unknown>>(
    'people_payroll_rd_command_receipt_prior', [commandId, operation, actorId, companyId], db,
  ).then(result => result.results[0] ?? null);
}

export function activePayee<T>(db: SqlDatabase, id: unknown, companyId: string) {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_active_payee', [id, companyId], db)
    .then(result => result.results[0] ?? null);
}

export function finalPayCancellationValid(db: SqlDatabase, id: string) {
  return nativePeoplePayrollReadAll<{ valid: boolean }>('people_payroll_rd_final_pay_valid', [id], db)
    .then(result => result.results[0]?.valid);
}
