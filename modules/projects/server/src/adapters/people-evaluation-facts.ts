import "server-only";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {Row} from '@erpx/people-payroll-server/public/people-evaluation-contract';
import {nativeProjectLock, nativeProjectReadAll, nativeProjectReadFirst} from './native-projects-read';
const evaluationProjectReadScope=async(database:SqlDatabase,actor:WorkContext,kind:'project'|'task')=>(await import('@erpx/projects-server/public/evaluation-source-policy')).evaluationProjectReadScope(database,actor,kind);
export const peopleEvaluationProjectTaskReadScope=(database:SqlDatabase,actor:WorkContext)=>evaluationProjectReadScope(database,actor,'task');
export async function peopleEvaluationProjectSourceLocks(database:SqlDatabase){return [await nativeProjectLock('projects_lock_project_members_share_exclusive',[],database)];}
/** Census-picked native kind: an unenforced scope is the literal `TRUE`
 * sentinel with no scope binds; an enforced scope carries the five viewer
 * binds and its two permission literals select among the four enforced
 * variants in kind order [open, records+finance, records, finance, none].
 * The scope call above is unchanged, so its shadow-mode read and bind order
 * are preserved exactly; only the retired template fill moves to Rust. */
const pickKind=(actor:WorkContext,scope:{where:string},kinds:readonly string[])=>scope.where==='TRUE'?kinds[0]!:hasPermission(actor,'records.read')?(hasPermission(actor,'finance.read')?kinds[1]!:kinds[2]!):(hasPermission(actor,'finance.read')?kinds[3]!:kinds[4]!);
const imageKinds=['projects_rd_people_evaluation_project_image_open','projects_rd_people_evaluation_project_image_records_finance','projects_rd_people_evaluation_project_image_records','projects_rd_people_evaluation_project_image_finance','projects_rd_people_evaluation_project_image_none'] as const;
const rowKinds=['projects_rd_people_evaluation_project_rows_open','projects_rd_people_evaluation_project_rows_records_finance','projects_rd_people_evaluation_project_rows_records','projects_rd_people_evaluation_project_rows_finance','projects_rd_people_evaluation_project_rows_none'] as const;
export async function peopleEvaluationProjectSourceImage(database:SqlDatabase,actor:WorkContext){
 const scope=await evaluationProjectReadScope(database,actor,'project');return (await nativeProjectReadFirst<{image:string}>(pickKind(actor,scope,imageKinds),[...scope.args,actor.companyId,actor.companyId],database))?.image??null;
}
export function peopleEvaluationProjectsFacts(database:SqlDatabase){return {
 async readEvaluationEvidenceSourcesTasksprojectslearning2(companyId:string,userId:string|null,sourceId:string|null,sourceId2:string|null,branchId:string|null,branchId2:string|null,departmentId:string|null,departmentId2:string|null,actor:WorkContext){const scope=await evaluationProjectReadScope(database,actor,'project');return nativeProjectReadAll<Row>(pickKind(actor,scope,rowKinds),[companyId,userId,sourceId,sourceId2,branchId,branchId2,departmentId,departmentId2,...scope.args],database);}
};}
