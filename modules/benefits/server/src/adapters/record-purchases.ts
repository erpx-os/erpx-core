import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkItem} from "@erpx/work-projection-ui/lib/work-item";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {hasModuleAccess} from "@erpx/platform-catalogue/module-access";
import {currentAssignmentReadScope} from "@erpx/identity-access-server/public/record-source-authority";
import {peoplePackageEnforcementMode,checkPurchasedCapability,readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {packageClockSql,purchasedCapabilityPredicate} from "@erpx/commercial-server/public/purchased-capability-sql";
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {benefitAttachmentPeopleSources as people} from "@erpx/people-payroll-server/public/benefits-owner-facts";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {benefitPurchaseControls,benefitAssignmentSelectSql} from "@erpx/benefits-server/adapters/purchases";
import {benefitSourceProbe} from "@erpx/benefits-server/adapters/benefits-read-sql";
import {nativeBenefitReadFirst,nativeBenefitEngReadFirst,validateEngScheduled} from "@erpx/benefits-server/adapters/native-benefit-read";
/** Byte-identical owner-local source clock projection shared by the generic
 * records read scope and the private employee/reviewer read scope; generated
 * SQL is unchanged. */
const benefitSourceClock=`(SELECT ${packageClockSql} now_ms)`;
const activeEngagementScope=`EXISTS(${benefitSourceProbe(people.engagements,'e')} WHERE e.person_id=p.id AND e.company_id=p.company_id AND e.status='active')`;
/** Byte-identical owner-local native-source UNION arm generator. The first arm
 * carries the column aliases; person-backed arms add the active-engagement
 * predicate and people snapshot, and the election arm adds its plan join. */
const nativeSourceArm=(kind:string,table:string,first=false,person=false,join='')=>{
 const user=person?'p.user_id':'NULL::text';
 const current=person?`p.status='active' AND p.merged_into_id IS NULL AND ${activeEngagementScope}`:'TRUE';
 return `SELECT r.id,r.company_id,'${kind}'${first?' kind':''},${user}${first?' person_user_id':''},${current}${first?' current_person':''} FROM ${table} r${join}${person?` JOIN (${people.people}) p ON p.id=r.person_id AND p.company_id=r.company_id`:''}`;
};
const nativeSources=`${nativeSourceArm('plan','benefit_plans',true)}
 UNION ALL ${nativeSourceArm('window','benefit_enrollment_windows')}
 UNION ALL ${nativeSourceArm('dependent','benefit_dependents',false,true)}
 UNION ALL ${nativeSourceArm('election','benefit_elections',false,true,' JOIN benefit_plans plan ON plan.id=r.plan_id AND plan.company_id=r.company_id')}`;
/** Byte-identical owner-local existence probe over the native-source family. */
const nativeSourcesProbe=(alias:string)=>benefitSourceProbe(nativeSources,alias);
const benefitActualProbe=`${nativeSourcesProbe('benefit_actual')} WHERE`;
function visible(actor:WorkContext,id:string,company:string,purchased=true,electionOnly=false){
 const current=currentAssignmentReadScope(actor,"workforce_actor_scope"),read=hasModuleAccess(actor.modules,"benefits")&&hasPermission(actor,"records.read"),review=hasPermission(actor,"benefits.review")?"iam_role_allows(?,?,'benefits.review')":"FALSE",reviewArgs=hasPermission(actor,"benefits.review")?[actor.role,actor.companyId]:[];
 return {sql:`EXISTS(WITH benefit_source_clock AS MATERIALIZED${benefitSourceClock} ${nativeSourcesProbe('benefit_source')} CROSS JOIN benefit_source_clock CROSS JOIN LATERAL(SELECT benefit_source.company_id,?::text branch_id,?::text department_id)workforce_actor_scope
 WHERE benefit_source.id=${id} AND benefit_source.company_id=${company} AND ${electionOnly?"benefit_source.kind='election'":"TRUE"} AND ${read?'TRUE':'FALSE'} AND ${current.where} AND iam_role_allows(?,?,'records.read') AND EXISTS(${benefitAssignmentSelectSql})
 AND (benefit_source.kind IN ('plan','window') OR (benefit_source.person_user_id=? AND benefit_source.current_person) OR (benefit_source.kind='election' AND ${review}))
 AND ${purchased?purchasedCapabilityPredicate('benefit_source.company_id','people.benefits','history','benefit_source_clock.now_ms'):'TRUE'} AND ${scheduledFeaturePredicate('benefit_source.company_id','benefits')})`,args:[actor.branchId,actor.departmentId,...current.args,actor.role,actor.companyId,actor.assignmentId,actor.userId,...reviewArgs]};
}
/** Product-owned generic Benefits records require the addon. Actual private
 * elections/dependents additionally retain the owner's employee/reviewer policy. */
export async function benefitSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"records"|"staff"|"inbox"){
 const mode=await peoplePackageEnforcementMode();if(mode!=="enforced"){if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"people.benefits"});return {where:"TRUE",args:[] as (string|number|null)[]};}
 const id=surface==="records"?"workspace_records.id":surface==="staff"?"staff_notifications.record_id":"e.source_id",company=surface==="records"?"workspace_records.company_id":surface==="staff"?"staff_notifications.company_id":"e.company_id",type=surface==="staff"?"staff_notifications.record_type":"e.source_type",source=visible(actor,id,company,true,surface!=="records");
 if(surface!=="records")return {where:`(${type}<>'benefit_election' OR ${source.sql})`,args:source.args};
 // Unknown legacy generic rows retain their original record policy, but are
 // not a bypass around purchasing their actual Benefits module.
 return {where:`(NOT EXISTS(${benefitActualProbe} benefit_actual.id=${id}) OR ${source.sql}) AND (module_id<>'benefits' OR EXISTS(SELECT 1 FROM${benefitSourceClock}benefit_generic_clock WHERE ${purchasedCapabilityPredicate(company,'people.benefits','history','benefit_generic_clock.now_ms')}))`,args:source.args};
}
/** Exact dispatch for the native workspace-record kinds: a kind is selected
 * only when the rendered visible() scope ends with the fixed non-production
 * scheduled segment (`AND TRUE)`) and its read segment, review segment and
 * visible-args length (22/26/28/32 without review binds, +2 with) match one
 * census shape. FALSE and engineering-wrapper scheduled forms dispatch to
 * the parameterized ENG template kinds (scheduled string revalidated and
 * spliced by the Rust planner); together these cover every form the
 * retained builder could render for this arm, so no TS fallback remains. */
const workspaceRecordKind=(where:string,argsLength:number,eng=false)=>{
 if(!eng&&!where.endsWith('AND TRUE)'))return '';
 const perm=where.includes('AND TRUE AND EXISTS(')?'perm':where.includes('AND FALSE AND EXISTS(')?'noperm':'';
 const review=where.includes("benefit_source.kind='election' AND iam_role_allows(?,?,'benefits.review')")?'rev':where.includes("benefit_source.kind='election' AND FALSE")?'norev':'';
 if(!perm||!review)return '';
 const current=(review==='rev'?{24:'noauth_nohr',28:'noauth_hr',30:'auth_nohr',34:'auth_hr'}:{22:'noauth_nohr',26:'noauth_hr',28:'auth_nohr',32:'auth_hr'} as Record<number,string>)[argsLength]??'';
 if(!current)return '';
 return `benefits_rd_workspace_record_${eng?'eng':'read'}_${perm}_${review}_${current}`;
};
export async function requireBenefitWorkspaceRecordRead(database:SqlDatabase,actor:WorkContext,moduleId:string,id:string){
 const mode=await peoplePackageEnforcementMode();if(mode==="disabled")return;
 const actual=await nativeBenefitReadFirst('benefits_rd_native_source_probe',[id],database);if(moduleId!=="benefits"&&!actual)return;
 if(mode==="shadow"){await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"people.benefits"});return;}
 await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:"people.benefits",purpose:"history"});
 if(actual){const source=visible(actor,"benefit_input.id","benefit_input.company_id",false);const kind=workspaceRecordKind(source.sql,source.args.length);if(kind){const row=await nativeBenefitReadFirst<{allowed:boolean}>(kind,[...source.args,id,actor.companyId],database);if(!row?.allowed)throw new ApiError(404,"BENEFIT_SOURCE_NOT_FOUND","The actual Benefits source is unavailable in this current role.");}else{const scheduled=scheduledFeaturePredicate('benefit_source.company_id','benefits'),engKind=workspaceRecordKind(source.sql,source.args.length,true);if(!engKind||!validateEngScheduled(scheduled))throw new ApiError(404,"BENEFIT_SOURCE_NOT_FOUND","The actual Benefits source is unavailable in this current role.");const row=await nativeBenefitEngReadFirst<{allowed:boolean}>(engKind,[...source.args,id,actor.companyId],scheduled,database);if(!row?.allowed)throw new ApiError(404,"BENEFIT_SOURCE_NOT_FOUND","The actual Benefits source is unavailable in this current role.");}}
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

