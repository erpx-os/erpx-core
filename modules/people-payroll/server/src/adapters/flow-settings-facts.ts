import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativePeoplePayrollReadAll } from "./native-people-payroll-read";

export function activeLeavePolicySettings(db: SqlDatabase, companyId: string) {
  return nativePeoplePayrollReadAll<{ name: string; version: number; status: string }>('people_payroll_rd_active_leave_policy', [companyId], db).then(result => result.results);
}
