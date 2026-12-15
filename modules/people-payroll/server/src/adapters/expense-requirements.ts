

import { createExpenseRequirements, type ExpenseRequirementsPorts } from "@erpx/people-payroll-server/application/expense-evidence";

import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";

import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { activeStaff } from "@erpx/operations-server/public/staff-policy";

import {type ExpenseRow} from '@erpx/people-payroll-server/adapters/expense-read';
import { attachmentsV2Readable } from "@erpx/files-server/public/attachments/feature";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';

export function nativeExpenseEmployment(db: SqlDatabase): ExpenseRequirementsPorts["employment"] {
  return async row => {
    try {
      const staff = await activeStaff(db, String(row.company_id), String(row.claimant_user_id));
      const level = staff.level_id && (await nativePeoplePayrollReadAll('people_payroll_rd_expense_active_level',[staff.level_id,row.company_id],db)).results[0];
      return { startDate: staff.start_date, endDate: staff.end_date, activeLevel: Boolean(level) };
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
      return { unavailable: error.message };
    }
  };
}
export function nativeExpenseRequirements(db: SqlDatabase, readReceipt?: (row:ExpenseRow)=>Promise<boolean>, readEmployment: ExpenseRequirementsPorts["employment"] = nativeExpenseEmployment(db)) {
  return createExpenseRequirements({
    employment: readEmployment,
    async hasReceipt(row) {
      if (readReceipt) return readReceipt(row);
      return Boolean((await nativePeoplePayrollReadAll(attachmentsV2Readable()?'people_payroll_rd_expense_attachment_v2':'people_payroll_rd_expense_attachment_v1',[row.id],db)).results[0]);
    },
  });
}
export async function expenseRequirements(db: SqlDatabase, row: ExpenseRow) {
  return nativeExpenseRequirements(db)(row);
}
