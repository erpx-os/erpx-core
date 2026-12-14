import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {hasModuleAccess} from "@erpx/platform-catalogue/module-access";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {learningPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {planLearningKind} from "./native-learning-plan";
import {executeNativeFirst} from "@erpx/platform-runtime-server/public/native-plan";
const capabilities={'learning-completions':'learn.results','overdue-required-learning':'learn.assignments'} as const;
export async function learningMetricHistoryAccess(database:SqlDatabase,actor:WorkContext){
 const mode=await learningPackageEnforcementMode(),access=await readPurchasedAccesses(database,mode,actor.companyId,['learn.assignments','learn.results']);if(mode!=='enforced')return {'learning-completions':true,'overdue-required-learning':true};
 const current=hasModuleAccess(actor.modules,'learning')&&hasPermission(actor,'records.read')&&!!await executeNativeFirst<{allowed:boolean}>(database,await planLearningKind('learning_rd_metric_current_assignment',[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId]));
 return {'learning-completions':current&&access['learn.assignments'].history&&access['learn.results'].history,'overdue-required-learning':current&&access['learn.assignments'].history};
}
/** Authority gate plus bind census for the native executive-metric reads.
 * The purchased-history statement text lives in the Rust-owned plan kinds;
 * this gate only selects the open (no binds) versus enforced
 * (assignment/user/role binds) census the caller dispatches on. */
export async function learningMetricSource(database:SqlDatabase,actor:WorkContext,id:string){
 const access=await learningMetricHistoryAccess(database,actor);if(!access[id as keyof typeof capabilities])throw new ApiError(403,'METRIC_SOURCE_UNAVAILABLE','This Learning metric requires its purchased history and current source authority.');if(await learningPackageEnforcementMode()!=='enforced')return {args:[] as unknown[]};
 return {args:[actor.assignmentId,actor.userId,actor.role]};
}
