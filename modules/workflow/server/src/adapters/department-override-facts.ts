import "server-only";
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import { nativePlannedRead, nativeWorkflowReadAll } from "./native-workflow-read";

export async function departmentOverrideReceiptOperation(db:SqlDatabase,key:string){return (await nativePlannedRead(db,'wf_native_read_command_receipt_operation',[key]).first<{operation:string}>())?.operation??null;}

/** Owner-native read: the department approval queue statement is planned by the
 * mounted Workflow wave3 command planner (WF_NATIVE_DEPARTMENT_APPROVAL_QUEUE)
 * and executed on the caller's open unit. This read carries no SQL. */
export async function departmentOverridePendingApprovals(db:SqlDatabase,companyId:string){
  return nativeWorkflowReadAll<{kind:'expense'|'leave'|'overtime';id:string;updated_at:number}>(
    'wf_native_department_approval_queue',
    [companyId],
    companyId,
    db,
  );
}
