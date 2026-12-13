import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";

import {hasModuleAccess} from "@erpx/platform-catalogue/module-access";
import {hasPermission} from "@erpx/platform-contracts/permissions";

import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {learningPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
/** Structured census for the native people-evaluation reads: the statement
 * text lives in the Rust-owned plan kinds, so this policy only reports the
 * open/enforced mode, the permitted flag and the exact bind order the
 * caller dispatches on. No SQL text is built here. */
export type EvaluationLearningReadScope={open:boolean;permitted:boolean;args:unknown[]};
export async function evaluationLearningReadScope(database:SqlDatabase,actor:WorkContext):Promise<EvaluationLearningReadScope>{
 const mode=await learningPackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'learn.results'});return {open:true,permitted:false,args:[]};}
 const permitted=hasModuleAccess(actor.modules,'learning')&&hasPermission(actor,'records.read');
 return {open:false,permitted,args:[actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role]};
}
