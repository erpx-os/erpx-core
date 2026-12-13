import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {commercePackageEnforcementMode,readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {packageClockSql,purchasedCapabilityPredicate} from "@erpx/commercial-server/public/purchased-capability-sql";
import {salesFollowupMetricHistoryAccess} from "@erpx/sales-server/public/metric-purchases";
import {crmPurchaseOpportunityRows,crmAssignmentModuleExists} from "@erpx/crm-server/adapters/purchases";
import {crmLeadRowSourceSql} from './read-tail-r40-sql';
import {crmSelectBodySql} from './read-tail-r46-sql';
import {nativeCrmReadFirst} from './native-crm-read';
const rows=crmLeadRowSourceSql(`FROM crm_leads lead JOIN (${crmPurchaseOpportunityRows}) actual ON actual.id=lead.id AND actual.company_id=lead.company_id`);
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
export async function crmMetricSource(database:SqlDatabase,actor:WorkContext,id:string){
 if(id==="overdue-followups")return {sql:"",args:(await crmOverdueFollowupMetricSource(database,actor)).args};
 if(id!=="opportunity-pipeline")throw new ApiError(422,"METRIC_UNSUPPORTED","This CRM metric has no original owner source.");
 if(!(await crmMetricHistoryAccess(database,actor))[id])throw new ApiError(403,"METRIC_SOURCE_UNAVAILABLE","Original CRM history and current source authority are required.");
 if(await commercePackageEnforcementMode()!=="enforced")return {sql:crmSelectBodySql('* FROM crm_leads'),args:[] as unknown[]};
 return {sql:`WITH crm_metric_clock AS MATERIALIZED (${crmSelectBodySql(`${packageClockSql} now_ms`)}) ${crmSelectBodySql(`crm_metric_owned.* FROM (${rows}) crm_metric_owned CROSS JOIN crm_metric_clock WHERE ${assignmentReadSql("crm_metric_owned","commerce.read")} AND ${purchasedCapabilityPredicate("crm_metric_owned.company_id","sales.crm","history","crm_metric_clock.now_ms")} AND ${crmAssignmentModuleExists}'crm'::text)))`)}`,args:[actor.assignmentId,actor.userId,actor.role,actor.assignmentId]};
}
