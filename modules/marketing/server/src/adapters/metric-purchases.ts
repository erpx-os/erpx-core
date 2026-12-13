import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {nativeMarketingReadFirst} from "./native-marketing-read";
export async function marketingMetricHistoryAccess(database:SqlDatabase,actor:WorkContext){
 const mode=await commercePackageEnforcementMode(),access=await readPurchasedAccesses(database,mode,actor.companyId,["sales.marketing"]);if(mode!=="enforced")return {"marketing-lead-candidates":true,"marketing-engagement-events":true};
 const current=actor.modules.includes("marketing")&&hasPermission(actor,"records.read")&&!!(await nativeMarketingReadFirst<{allowed:boolean}>('marketing-metric-scope',{assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId},database))?.allowed,allowed=current&&access["sales.marketing"].history;
 return {"marketing-lead-candidates":allowed,"marketing-engagement-events":allowed};
}
export async function marketingMetricSource(database:SqlDatabase,actor:WorkContext,id:string){
 if(id!=="marketing-lead-candidates"&&id!=="marketing-engagement-events")throw new ApiError(422,"METRIC_UNSUPPORTED","This Marketing metric has no original owner source.");
 if(!(await marketingMetricHistoryAccess(database,actor))[id])throw new ApiError(403,"METRIC_SOURCE_UNAVAILABLE","Original Marketing history and current source authority are required.");
 return {enforced:await commercePackageEnforcementMode()==="enforced"};
}
