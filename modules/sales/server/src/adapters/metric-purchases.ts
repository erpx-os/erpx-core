import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {nativeSalesReadRows} from './native-sales-read';
export async function salesFollowupMetricHistoryAccess(database:SqlDatabase,actor:WorkContext){
 const mode=await commercePackageEnforcementMode(),access=await readPurchasedAccesses(database,mode,actor.companyId,["sales.quotes","sales.orders"]);if(mode!=="enforced")return {"overdue-followups":true};
 const current=actor.modules.includes("crm")&&hasPermission(actor,"commerce.read")&&!!(await nativeSalesReadRows<{allowed:boolean}>('sales_rd_metric_authority',[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.companyId,actor.branchId,actor.departmentId]))[0]?.allowed;
 return {"overdue-followups":current&&(access["sales.quotes"].history||access["sales.orders"].history)};
}
/** The original quotation/Sales source decides each follow-up capability,
 * before aggregate pagination and evidence limits. */
/** Both consumers dispatch native kinds on args length only (0 legacy,
 * 4 enforced); composed sql was dead, as on the CRM overdue path. The gate
 * runs first; only the bind tuple crosses to the read-execute executive
 * search. No statement is planned or executed for the retired metric
 * fragment kinds, which were unbounded and are removed from the registry. */
export async function salesFollowupMetricSource(database:SqlDatabase,actor:WorkContext){
 if(!(await salesFollowupMetricHistoryAccess(database,actor))["overdue-followups"])throw new ApiError(403,"METRIC_SOURCE_UNAVAILABLE","Original Sales history and current source authority are required.");
 const enforced=await commercePackageEnforcementMode()==="enforced";
 return {sql:"",args:enforced?[actor.assignmentId,actor.userId,actor.role,actor.assignmentId]:[] as unknown[]};
}
