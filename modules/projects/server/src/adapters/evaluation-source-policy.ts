import "server-only";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";

import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {projectsPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {nativeOperationsReadSql} from '@erpx/operations-server/public/native-operations-read';
import contract from './evaluation-read-sources.json' with {type:'json'};

/** Native-owned source identity UNION. The exact bytes live in the Rust-owned
 * `evaluation-read-sources.json` contract; callers still use the rendered text
 * as a read-only source projection with no binds. */
export const nativeSources=contract.nativeSources;
async function visibleSource(actor:WorkContext,kind:'project'|'task'){
 const records=hasPermission(actor,'records.read'),finance=hasPermission(actor,'finance.read');
 const kinds=kind==='task'?{RECORDS_FINANCE:'operations_rd_evaluation_visible_source_task_records_finance',RECORDS:'operations_rd_evaluation_visible_source_task_records',FINANCE:'operations_rd_evaluation_visible_source_task_finance',NONE:'operations_rd_evaluation_visible_source_task_none'}:{RECORDS_FINANCE:'operations_rd_evaluation_visible_source_project_records_finance',RECORDS:'operations_rd_evaluation_visible_source_project_records',FINANCE:'operations_rd_evaluation_visible_source_project_finance',NONE:'operations_rd_evaluation_visible_source_project_none'};
 const suffix=records&&finance?'RECORDS_FINANCE':records?'RECORDS':finance?'FINANCE':'NONE';
 return {sql:(await nativeOperationsReadSql(kinds[suffix])).sql,args:[actor.userId,actor.assignmentId,actor.role,actor.branchId,actor.departmentId]};
}
export async function evaluationProjectReadScope(database:SqlDatabase,actor:WorkContext,kind:'project'|'task'){
 const mode=await projectsPackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:kind==='project'?'projects.wbs':'projects.tasks'});return {where:'TRUE',args:[] as unknown[]};}
 const scope=await visibleSource(actor,kind);return {where:scope.sql,args:scope.args};
}
