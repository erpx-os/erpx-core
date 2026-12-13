import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {commercePackageEnforcementMode,readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {nativeSalesPlan,nativeSalesReadRows} from './native-sales-read';
export async function salesFollowupMetricHistoryAccess(database:SqlDatabase,actor:WorkContext){
 const mode=await commercePackageEnforcementMode(),access=await readPurchasedAccesses(database,mode,actor.companyId,["sales.quotes","sales.orders"]);if(mode!=="enforced")return {"overdue-followups":true};
 const current=actor.modules.includes("crm")&&hasPermission(actor,"commerce.read")&&!!(await nativeSalesReadRows<{allowed:boolean}>('sales_rd_metric_authority',[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.companyId,actor.branchId,actor.departmentId]))[0]?.allowed;
 return {"overdue-followups":current&&(access["sales.quotes"].history||access["sales.orders"].history)};
}
/** The original quotation/Sales source decides each follow-up capability,
 * before aggregate pagination and evidence limits. */
/** Both source statements are owned by the native command-plan registry; this
 * adapter transports only bounded caller identities and returns the owner-planned
 * statement for the caller's open unit. No TypeScript SQL mirror remains. */
export async function salesFollowupMetricSource(database:SqlDatabase,actor:WorkContext){
 if(!(await salesFollowupMetricHistoryAccess(database,actor))["overdue-followups"])throw new ApiError(403,"METRIC_SOURCE_UNAVAILABLE","Original Sales history and current source authority are required.");
 const enforced=await commercePackageEnforcementMode()==="enforced";
 const kind=enforced?'sales_rd_followup_metric_source':'sales_rd_followup_metric_projection';
 const values=enforced?[actor.assignmentId,actor.userId,actor.role,actor.assignmentId]:[];
 const planned=await nativeSalesPlan(kind,values);
 return {sql:planned.sql,args:planned.values};
}
