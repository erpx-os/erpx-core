import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {salesFollowupMetricHistoryAccess} from "@erpx/sales-server/public/metric-purchases";
import {nativeCrmReadFirst} from './native-crm-read';
export async function crmMetricHistoryAccess(database:SqlDatabase,actor:WorkContext){
 const mode=await commercePackageEnforcementMode(),access=await readPurchasedAccesses(database,mode,actor.companyId,["sales.crm"]),followups=await salesFollowupMetricHistoryAccess(database,actor);if(mode!=="enforced")return {"opportunity-pipeline":true,...followups};
 const current=actor.modules.includes("crm")&&hasPermission(actor,"commerce.read")&&!!(await nativeCrmReadFirst<{allowed:boolean}>('crm_rd_metric_scope_allowed',[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.companyId,actor.branchId,actor.departmentId],database))?.allowed;
 return {"opportunity-pipeline":current&&access["sales.crm"].history,...followups};
}
export async function crmOverdueFollowupMetricSource(database:SqlDatabase,actor:WorkContext){
 if(!(await salesFollowupMetricHistoryAccess(database,actor))["overdue-followups"])throw new ApiError(403,"METRIC_SOURCE_UNAVAILABLE","Original Sales history and current source authority are required.");
 const enforced=await commercePackageEnforcementMode()==="enforced";
 return {enforced,args:enforced?[actor.assignmentId,actor.userId,actor.role,actor.assignmentId]:[] as unknown[]};
}
/** Both consumers dispatch native kinds on args length only (0 legacy,
 * 4 enforced); composed sql was dead, as on the overdue path above. */
export async function crmMetricSource(database:SqlDatabase,actor:WorkContext,id:string){
 if(id==="overdue-followups")return {sql:"",args:(await crmOverdueFollowupMetricSource(database,actor)).args};
 if(id!=="opportunity-pipeline")throw new ApiError(422,"METRIC_UNSUPPORTED","This CRM metric has no original owner source.");
 if(!(await crmMetricHistoryAccess(database,actor))[id])throw new ApiError(403,"METRIC_SOURCE_UNAVAILABLE","Original CRM history and current source authority are required.");
 if(await commercePackageEnforcementMode()!=="enforced")return {sql:"",args:[] as unknown[]};
 return {sql:"",args:[actor.assignmentId,actor.userId,actor.role,actor.assignmentId]};
}
