import{createNativeFlowReader}from '@erpx/workflow-server/public/flow-reader';
import{requireExpensePurchasedHistory,expenseDocumentFlow}from '@erpx/people-payroll-server/public/expense-purchases';
const expenseFlow=createNativeFlowReader('expense',{requireHistory:(db,actor)=>requireExpensePurchasedHistory(db,actor),decorate:(view,db,actor)=>expenseDocumentFlow(db,actor,view)});

import { createExpensePayers, createExpenseWorkflowFields } from "@erpx/people-payroll-server/application/expense-projections";
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';

import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";

import type { WorkContext } from "@erpx/identity-access-server/public/authorization";

import { approvalView } from '@erpx/workflow-server/public/approval-planning';

import { expenseRoleUsers } from "@erpx/people-payroll-server/adapters/expense-routing";

import {type ExpenseRow} from '@erpx/people-payroll-server/adapters/expense-read';

function nativeExpensePayers(db: SqlDatabase) {
  return createExpensePayers({
    async approvedPeople(row) { const history = await nativePeoplePayrollReadAll<{ approver_user_id: string }>('people_payroll_rd_expense_workflow_approved_people', [row.id, row.company_id, row.id], db); return history.results.map(row => row.approver_user_id); },
    roleUsers: (scope, role) => expenseRoleUsers(db, scope, role),
  });
}
export async function expensePayers(db: SqlDatabase, row: ExpenseRow) { return nativeExpensePayers(db)(row); }
function nativeExpenseWorkflowFields(db: SqlDatabase, readApproval?: (actor:WorkContext,id:string)=>ReturnType<typeof approvalView>) {
  return createExpenseWorkflowFields({
    approval: readApproval ?? ((actor, id) => approvalView(db, "expense", id, actor)),
    payers: row => expensePayers(db, row),
    flow: (actor, id) => expenseFlow(db, actor, id),
  });
}
export async function expenseWorkflowFields(db: SqlDatabase, actor: WorkContext, row: ExpenseRow, readApproval?: (actor:WorkContext,id:string)=>ReturnType<typeof approvalView>): Promise<ExpenseRow> {
  return nativeExpenseWorkflowFields(db, readApproval)(actor, row);
}
