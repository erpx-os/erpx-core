import {nativePeoplePayrollReadAll} from './native-people-payroll-read';

import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import { withExpensePurchasedRead } from "@erpx/people-payroll-server/adapters/expense-purchases";


import { createCurrentExpenseReader, createExpenseApprovalFields } from "@erpx/people-payroll-server/application/expense-projections";

import { createExpenseReads } from "@erpx/people-payroll-server/application/expense-reads";
import {expenseBatchFacts, type ExpenseBatchFacts} from "@erpx/people-payroll-server/adapters/expense-batch-facts";

import { hasPermission } from "@erpx/platform-contracts/permissions";
import { mayEditExpense, mayReviewExpense } from "@erpx/people-payroll-server/domain/expense-policy";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";

import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";

import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {departmentRoute} from '@erpx/organization-server/public/department-authority-reads';
import type {StaffActor} from "@erpx/operations-server/public/staff-policy";

import { approvalView } from '@erpx/workflow-server/public/approval-planning';
import {expenseRequirements} from '@erpx/people-payroll-server/adapters/expense-requirements';
import { expenseWorkflowFields } from '@erpx/people-payroll-server/adapters/expense-workflow-read';

export type ExpenseRow = Record<string, string | number | null>;
export function canAccountExpenses(actor: StaffActor) {
  return hasPermission(actor,"expense.read");
}
export function canPostExpenses(actor: WorkContext) {
  return hasPermission(actor,"expense.approve");
}
// Visibility SQL is owned by the Rust native read registry
// (`people_payroll_rd_expense_visible_*`); only its bind values remain here,
// in the Rust statements' placeholder order.
function visibility(actor: StaffActor) {
  return {
    args: [
      actor.companyId,
      actor.userId,
      actor.userId,
      actor.userId,
      actor.userId,
      actor.assignmentId,
      actor.branchId,
      actor.branchId,
      actor.departmentId,
      actor.departmentId,
      canAccountExpenses(actor) ? 1 : 0,
      actor.assignmentId,
      Date.now(),
      Date.now(),
      actor.assignmentId,
      actor.userId,
    ],
  };
}
async function currentExpenseReader(db: SqlDatabase, actor: StaffActor, row: ExpenseRow, facts?:ExpenseBatchFacts, inspection = false) {
  return createCurrentExpenseReader({
    async auditReader(actor, row) { if(facts)return facts.auditReader(actor,row); return Boolean((await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_expense_audit_assignment',[actor.companyId,actor.assignmentId,Date.now(),Date.now(),row.branch_id,row.department_id],db)).results[0]); },
    async participant(actor, row) { if(facts)return facts.participant(actor,row); return Boolean((await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_expense_participant',[row.id,actor.companyId,actor.userId],db)).results[0]); },
    async canDecide(actor, id) { return (await (facts ? facts.approval(actor,id) : approvalView(db, "expense", id, inspection ? {...actor,inspection:true} : actor))).canDecide; },
  })(actor, row);
}
async function approvalFields(write: SqlDatabase, actor: WorkContext, row: ExpenseRow, facts?:ExpenseBatchFacts): Promise<ExpenseRow> {
  return createExpenseApprovalFields({
    requirements: row => facts ? facts.requirements(row) : expenseRequirements(write, row),
    current: (actor, row) => expenseWorkflowFields(write, actor, row, facts?.approval),
    approval: (actor, id) => facts ? facts.approval(actor,id) : approvalView(write, "expense", id, actor),
    department: (actor, row) => departmentRoute(write, actor.companyId, String(row.claimant_user_id ?? row.created_by), [String(row.prepared_by ?? row.created_by)]),
  })(actor, row);
}
function originalNativeExpenseReads(write: SqlDatabase, actor: WorkContext, options: {batch?:boolean} = {}) {
  const scope = visibility(actor);
  const reads = createExpenseReads<ExpenseRow>({
    async legacyIds(context) {
      return (await nativePeoplePayrollReadAll<{ id: string }>('people_payroll_rd_expense_legacy_ids',[context.companyId],write)).results.map(row => row.id);
    },
    async isLegacy(context, id) {
      return Boolean((await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_expense_legacy_version_row',[id,context.companyId],write)).results[0]);
    },
    async initializeApproval(context, id) { await approvalView(write, "expense", id, context); },
    async visibleRows() {
      return (await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_visible_list',scope.args,write)).results;
    },
    visibleRow: (_context, id) => nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_visible_row',[id, ...scope.args],write).then(result=>result.results[0]??null),
    canRead: (context, row) => currentExpenseReader(write, context, row),
    decorate: (context, row) => approvalFields(write, context, row),
    prepareBatch: options.batch === false ? undefined : async(context,rows) => {
      const facts=await expenseBatchFacts(write,context,rows);
      return {canRead:(actor,row)=>currentExpenseReader(write,actor,row,facts),decorate:(actor,row)=>approvalFields(write,actor,row,facts)};
    },
    error: violation => new ApiError(violation.status, violation.code, violation.message),
  });
  return { list: () => reads.list(actor), get: (id: string) => reads.get(actor, id) };
}
export async function listExpenses(actor: WorkContext): Promise<ExpenseRow[]> {
  const { write } = await holdingResources(actor.holdingId);
  return withExpensePurchasedRead(write, actor, tx => nativeExpenseReads(tx, actor).list());
}
export async function getExpense(actor: WorkContext, id: string, provided?: SqlDatabase): Promise<ExpenseRow> {
  const write = provided ?? (await holdingResources(actor.holdingId)).write;
  return expenseFromDatabase(write, actor, id);
}
export async function expenseFromDatabase(write: SqlDatabase, actor: WorkContext, id: string): Promise<ExpenseRow> {
  return withExpensePurchasedRead(write, actor, tx => nativeExpenseReads(tx, actor).get(id));
}
export function canEditExpense(actor: WorkContext, row: ExpenseRow) {
  return row.expense_purchase_new_work !== 0 && mayEditExpense(actor, row);
}
export function canReviewExpense(actor: WorkContext, row: ExpenseRow) {
  return row.expense_purchase_settle_existing !== 0 && mayReviewExpense(actor, row);
}
export function nativeExpenseReads(database:SqlDatabase,actor:WorkContext,options:{batch?:boolean}={}){return {
 list:()=>withExpensePurchasedRead(database,actor,async transaction=>expensePresentationRows(transaction,actor,await originalNativeExpenseReads(transaction,actor,options).list())),
 get:(id:string)=>withExpensePurchasedRead(database,actor,async transaction=>(await expensePresentationRows(transaction,actor,[await originalNativeExpenseReads(transaction,actor,options).get(id)]))[0])
};}
async function expensePresentationRows(database:SqlDatabase,actor:WorkContext,rows:ExpenseRow[]):Promise<ExpenseRow[]>{
 const mode=await peoplePackageEnforcementMode();if(mode==='disabled')return rows;
 const access=await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'people.expenses'});
 return rows.map(row=>({...row,expense_purchase_new_work:access.newWork?1:0,expense_purchase_settle_existing:access.settleExisting?1:0,...(!access.settleExisting?{can_decide:0,can_post:0,can_pay:0}:{})}));
}
export async function expenseVisibleRecordIds(database:SqlDatabase,actor:StaffActor,ids:readonly string[],inspection=false){
 const scope=visibility(actor),permitted=new Set<string>();
 for(let start=0;start<ids.length;start+=250){
  const rows=(await nativePeoplePayrollReadAll<ExpenseRow>('people_payroll_rd_expense_visible_ids',[JSON.stringify(ids.slice(start,start+250)),...scope.args],database)).results;
  for(const row of rows)if(await currentExpenseReader(database,actor,row,undefined,inspection))permitted.add(String(row.id));
 }
 return permitted;
}
