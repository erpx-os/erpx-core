import {expenseCompanyHistoryScope} from '@erpx/people-payroll-server/public/expense-company-history-scope';
import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkReportCandidate} from "@erpx/work-projection-server/public/work-reports";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export async function workReportPeoplePayrollCandidates(db:SqlDatabase,companyId:string){const scope=await expenseCompanyHistoryScope(db,companyId);const [expense,leave]=await Promise.all([nativePeoplePayrollReadAll<WorkReportCandidate>(scope==='TRUE'?'people_payroll_rd_work_report_expense_open':'people_payroll_rd_work_report_expense_enforced',[companyId],db),nativePeoplePayrollReadAll<WorkReportCandidate>('people_payroll_rd_work_report_leave',[companyId],db)]);return [...expense.results,...leave.results];}
