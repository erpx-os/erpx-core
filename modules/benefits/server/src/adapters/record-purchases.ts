import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkItem} from "@erpx/work-projection-ui/lib/work-item";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {hasModuleAccess} from "@erpx/platform-catalogue/module-access";
import {currentAssignmentReadScope} from "@erpx/identity-access-server/public/record-source-authority";
import {peoplePackageEnforcementMode,checkPurchasedCapability,readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {benefitPurchaseControls} from "@erpx/benefits-server/adapters/purchases";
import {nativeBenefitReadFirst,nativeBenefitEngReadFirst,nativeBenefitReadPlan,nativeBenefitEngReadPlan,validateEngScheduled} from "@erpx/benefits-server/adapters/native-benefit-read";

/** Actor-fact census shared by the scope-fragment and workspace-record
 * dispatches: the read permission, the review permission and the current
 * assignment shape (base 16 binds, +6 with an active work authority, +4 with
 * an HR appointment) select exactly one registered native kind per surface.
 * Bind order is the retired visible() order: branch/department, current
 * scope args, role/company, assignment, user, then the review pair. */
const scopeFacts=(actor:WorkContext)=>{
 const current=currentAssignmentReadScope(actor,"workforce_actor_scope");
 const perm=hasModuleAccess(actor.modules,"benefits")&&hasPermission(actor,"records.read"),rev=hasPermission(actor,"benefits.review");
 const shape=({16:'noauth_nohr',20:'noauth_hr',22:'auth_nohr',26:'auth_hr'} as Record<number,string>)[current.args.length]??'';
 const args:unknown[]=[actor.branchId,actor.departmentId,...current.args,actor.role,actor.companyId,actor.assignmentId,actor.userId,...(rev?[actor.role,actor.companyId]:[])];
 return {perm,rev,shape,args};
};
const scopeSuffix=(facts:ReturnType<typeof scopeFacts>)=>`${facts.perm?'perm':'noperm'}_${facts.rev?'rev':'norev'}_${facts.shape}`;
/** Plan the enforced scope fragment for one surface through the native
 * owner registry. The scheduled segment is the fixed non-production `TRUE`
 * (read kinds) or a strictly validated engineering string spliced by the
 * Rust planner (eng templates); any other shape fails closed. */
const planScopeFragment=async(surface:"records"|"staff"|"inbox",facts:ReturnType<typeof scopeFacts>)=>{
 if(!facts.shape)throw new ApiError(503,"BENEFIT_OWNER_READ_INVALID","Use one bounded Benefits owner read.");
 const scheduled=scheduledFeaturePredicate('benefit_source.company_id','benefits');
 const planned=scheduled==='TRUE'
  ?await nativeBenefitReadPlan(`benefits_rd_scope_fragment_${surface}_${scopeSuffix(facts)}`,facts.args)
  :await nativeBenefitEngReadPlan(`benefits_rd_scope_fragment_eng_${surface}_${scopeSuffix(facts)}`,facts.args,scheduled);
 return {where:planned.sql,args:planned.values as (string|number|null)[]};
};
/** Product-owned generic Benefits records require the addon. Actual private
 * elections/dependents additionally retain the owner's employee/reviewer policy. */
export async function benefitSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"records"|"staff"|"inbox"){
 const mode=await peoplePackageEnforcementMode();if(mode!=="enforced"){if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"people.benefits"});return {where:"TRUE",args:[] as (string|number|null)[]};}
 return planScopeFragment(surface,scopeFacts(actor));
}
export async function requireBenefitWorkspaceRecordRead(database:SqlDatabase,actor:WorkContext,moduleId:string,id:string){
 const mode=await peoplePackageEnforcementMode();if(mode==="disabled")return;
 const actual=await nativeBenefitReadFirst('benefits_rd_native_source_probe',[id],database);if(moduleId!=="benefits"&&!actual)return;
 if(mode==="shadow"){await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"people.benefits"});return;}
 await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:"people.benefits",purpose:"history"});
 if(actual){const facts=scopeFacts(actor);if(!facts.shape)throw new ApiError(404,"BENEFIT_SOURCE_NOT_FOUND","The actual Benefits source is unavailable in this current role.");const scheduled=scheduledFeaturePredicate('benefit_source.company_id','benefits');if(scheduled==='TRUE'){const row=await nativeBenefitReadFirst<{allowed:boolean}>(`benefits_rd_workspace_record_read_${scopeSuffix(facts)}`,[...facts.args,id,actor.companyId],database);if(!row?.allowed)throw new ApiError(404,"BENEFIT_SOURCE_NOT_FOUND","The actual Benefits source is unavailable in this current role.");}else{if(!validateEngScheduled(scheduled))throw new ApiError(404,"BENEFIT_SOURCE_NOT_FOUND","The actual Benefits source is unavailable in this current role.");const row=await nativeBenefitEngReadFirst<{allowed:boolean}>(`benefits_rd_workspace_record_eng_${scopeSuffix(facts)}`,[...facts.args,id,actor.companyId],scheduled,database);if(!row?.allowed)throw new ApiError(404,"BENEFIT_SOURCE_NOT_FOUND","The actual Benefits source is unavailable in this current role.");}}
}
/** Repeat after generic Flow enrichment so stale private sources or action
 * flags cannot be reintroduced into a later shared Work presentation. */
export async function filterBenefitWork(_database:SqlDatabase,actor:WorkContext,items:WorkItem[]){
 if(await peoplePackageEnforcementMode()==="disabled"||!items.some(item=>item.type==="benefit_enrollment"))return items;
 // Native work snapshot owns benefit_enrollment presentation; the retained
 // TS flow path must not reintroduce stale private sources, so it strips them.
 return items.filter(item=>item.type!=="benefit_enrollment");
}
export async function benefitMetricHistoryAccess(database:SqlDatabase,actor:WorkContext){
 const mode=await peoplePackageEnforcementMode();if(mode!=="enforced"){if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"people.benefits"});return {"active-benefit-elections":true,"published-benefit-plans":true};}
 let allowed=false;try{allowed=Boolean((await benefitPurchaseControls(actor,database))?.history);}catch(error){if(!(error instanceof ApiError&&[403,404].includes(error.status)))throw error;}
 return {"active-benefit-elections":allowed,"published-benefit-plans":allowed};
}

/** The executive-metric scopes are structured actor facts owned by the
 * metric projection itself; no fragment is rendered here for them. */
