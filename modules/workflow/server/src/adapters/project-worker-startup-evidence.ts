import "server-only";
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeWorkflowReadFirst} from './native-workflow-read';
/** The command evidence image below is planned by the mounted
 * Workflow wave3 command planner and carries no SQL. */
export async function projectWorkerCommandEvidenceImage(database:SqlDatabase,companyId:string,recordId:string){
  const row=await nativeWorkflowReadFirst<{image:string}>(
    'wf_native_project_worker_command_evidence',
    [recordId,companyId,recordId,companyId,recordId,companyId],
    companyId,
    database,
  );
  return row?.image??null;
}
