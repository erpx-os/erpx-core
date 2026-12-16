import 'server-only';
import type { SqlDatabase, SqlResult } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativePeoplePayrollReadAll,
} from './native-people-payroll-read';

/** Owner-native payroll-settings read family (G4 read-tail r65). Each wrapper
 * plans the exact statement in the Rust owner registry and runs it on the
 * caller's open unit; this module carries no SQL. */
export function countryPacks<T>(db: SqlDatabase): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_country_packs', [], db);
}

export function thaiStatutoryEmployees<T>(db: SqlDatabase, companyId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_thai_statutory_employees', [companyId], db);
}

export function payrollPostingAccountMappings<T>(db: SqlDatabase, companyId: string): Promise<SqlResult<T>> {
  return nativePeoplePayrollReadAll<T>('people_payroll_rd_payroll_posting_account_mappings', [companyId], db);
}
