import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
import {type Row} from '@erpx/commerce-server/public/commerce';
import {
  nativePeoplePayrollReadAll,
} from './native-people-payroll-read';
export function RecordDetailsPeoplePayrollOwnedFacts(database: SqlDatabase) { return {
  /** Owner-native read: SQL is planned by the People Payroll native read port
   * (`RD_RECORD_SUPPLEMENT_ROWS`) and executed on the caller's open unit; this
   * module carries no SQL for this read. */
  readRecordSupplementDataRows4(companyId: string, id: string, currency: string, offset: number) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_record_supplement_rows', [companyId, id, currency, offset], database); }
}; }
