import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {StaffActor} from "@erpx/operations-server/public/staff-policy";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {expenseApprovalReadBatch} from '@erpx/workflow-server/public/approval-planning';
import {type ApprovalView} from '@erpx/workflow-server/public/approvals';
import {attachmentsV2Readable} from "@erpx/files-server/public/attachments/feature";
import {nativeExpenseEmployment,nativeExpenseRequirements} from '@erpx/people-payroll-server/adapters/expense-requirements';
import type {ExpenseRow} from '@erpx/people-payroll-server/adapters/expense-read';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';

export interface ExpenseBatchFacts {
  auditReader(actor:StaffActor,row:ExpenseRow):Promise<boolean>;
  participant(actor:StaffActor,row:ExpenseRow):Promise<boolean>;
  approval(actor:StaffActor,id:string):Promise<ApprovalView>;
  requirements(row:ExpenseRow):Promise<string[]>;
}
/** Facts are bounded to this candidate list and actor; commands never use this snapshot. */
export async function expenseBatchFacts(db:SqlDatabase, actor:WorkContext, rows:readonly ExpenseRow[]):Promise<ExpenseBatchFacts> {
  if (rows.length>250 || rows.some(row=>row.company_id!==actor.companyId)) throw new Error("EXPENSE_BATCH_SCOPE_MISMATCH");
  const ids=rows.map(row=>String(row.id)), requested=new Set(ids), now=Date.now();
  const readerIds=rows.filter(row=>row.workflow_version===2 && ![row.claimant_user_id,row.created_by,row.approved_by].includes(actor.userId)).map(row=>String(row.id));
  const readerEncoded=JSON.stringify(readerIds);
  const receiptRows=rows.filter(row=>row.workflow_version===2 && ["draft","rejected"].includes(String(row.status)) && !row.cancelled_at);
  const receiptEncoded=JSON.stringify(receiptRows.map(row=>String(row.id)));
  const workflowIds=rows.filter(row=>!receiptRows.includes(row) && !row.cancelled_at || readerIds.includes(String(row.id))).map(row=>String(row.id));
  const [audit, participants, receipts, approval] = await Promise.all([
    readerIds.length ? nativePeoplePayrollReadAll<{id:string}>('people_payroll_rd_expense_batch_audit',[actor.companyId,readerEncoded,actor.companyId,actor.assignmentId,now,now],db) : Promise.resolve({results:[]}),
    readerIds.length ? nativePeoplePayrollReadAll<{id:string}>('people_payroll_rd_expense_batch_participants',[readerEncoded,actor.companyId,actor.userId],db) : Promise.resolve({results:[]}),
    receiptRows.length ? nativePeoplePayrollReadAll<{id:string}>(attachmentsV2Readable()?'people_payroll_rd_expense_batch_receipt_current':'people_payroll_rd_expense_batch_receipt_legacy',[receiptEncoded],db) : Promise.resolve({results:[]}),
    expenseApprovalReadBatch(db,actor,workflowIds),
  ]);
  const auditors=new Set(audit.results.map(row=>row.id)), participantsById=new Set(participants.results.map(row=>row.id)), receiptIds=new Set(receipts.results.map(row=>row.id));
  const readEmployment=nativeExpenseEmployment(db);
  // Coalesce facts only for this list; receipt/date rules still run for each row.
  const employment=new Map<string, ReturnType<typeof readEmployment>>();
  const requirements=nativeExpenseRequirements(db,row=>Promise.resolve(receiptIds.has(String(row.id))),row=>{
    const key=JSON.stringify([row.company_id,row.claimant_user_id]);
    let result=employment.get(key);
    if(!result){result=readEmployment(row);employment.set(key,result);}
    return result;
  });
  function guard(context:StaffActor,id:string) {
    if(context.companyId!==actor.companyId || context.userId!==actor.userId || context.assignmentId!==actor.assignmentId || context.role!==actor.role || !requested.has(id)) throw new Error("EXPENSE_BATCH_SCOPE_MISMATCH");
  }
  return {
    async auditReader(context,row){guard(context,String(row.id));return auditors.has(String(row.id));},
    async participant(context,row){guard(context,String(row.id));return participantsById.has(String(row.id));},
    approval(context,id){guard(context,id);return approval(id);},
    requirements(row){guard(actor,String(row.id));return requirements(row);},
  };
}
