import {canCreateHireHandoffPayGroup} from '@erpx/people-payroll-server/adapters/hire-handoff-pay-group';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {executeNativeFirst} from "@erpx/platform-runtime-server/public/native-plan";
import {hirePurchasedRead,beginHireProductSourceRead,nativeTalentPlan} from '@erpx/people-payroll-server/adapters/people-handoffs';
import type {Source} from '@erpx/people-payroll-server/domain/people-handoffs';
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {talentPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {companyScope} from "@erpx/people-payroll-server/domain/people-handoffs";
/** One accepted source, same-currency groups and exact-email reconciliation
 * identities. It does not expose the Company People directory or Payroll. */
/** Presentation strictness selector: `strictProduct` requests the verified
 * purchased-source read below. Structurally identical to the Talent
 * product-entry options type this module previously imported. */
export type HireHandoffWorkspaceOptions={strictProduct?:true};
export async function hireHandoffWorkspace(actor:WorkContext,handoffId:string,options:HireHandoffWorkspaceOptions={}){
 requirePermission(actor,"people.manage");try{companyScope(actor);}catch{throw new ApiError(403,"COMPANY_HR_SCOPE_REQUIRED","Use a Company HR assignment for the handoff.");}
 const strict=options.strictProduct?await beginHireProductSourceRead(actor,handoffId):null;
 return hirePurchasedRead(actor,async provided=>{
  const database=provided??(await holdingResources(actor.holdingId)).write,source=await executeNativeFirst<Source>(database,await nativeTalentPlan('talent_rd_hire_source_row',[handoffId,actor.companyId]));
  if(!source||source.offer_status!=="accepted"||source.source_offer_version>source.offer_version)throw new ApiError(404,"HIRE_HANDOFF_NOT_FOUND","Accepted hire handoff not found.");
  const receipt=await nativePeoplePayrollReadAll<{id:string;person_id:string;engagement_id:string;compensation_id:string;source_offer_version:number;source_candidate_version:number;created_at:number}>('people_payroll_rd_hire_handoff_receipt',[handoffId,actor.companyId],database).then(result=>result.results.length?result.results[0]!:null),today=new Date().toISOString().slice(0,10),eligible=source.offer_version===source.source_offer_version&&source.candidate_status==="active"&&source.retention_until>=today&&!!source.consent_evidence.trim()&&!!source.accepted_evidence?.trim();
  const payGroups=receipt?[]:(await nativePeoplePayrollReadAll<{id:string;name:string;currency:string;frequency:string}>('people_payroll_rd_hire_handoff_pay_groups',[actor.companyId,source.currency],database)).results,people=receipt?[]:(await nativePeoplePayrollReadAll<{id:string;legal_name:string;version:number;status:string;merged_into_id:string|null}>('people_payroll_rd_hire_handoff_people',[actor.companyId,source.email],database)).results,mode=await talentPackageEnforcementMode(),access=strict?await strict():mode==="disabled"?undefined:(await readPurchasedAccesses(database,mode,actor.companyId,["recruit.offers"]))["recruit.offers"];
  const canCreatePayGroup=!receipt&&eligible&&!payGroups.length&&await canCreateHireHandoffPayGroup(actor,handoffId);
  return {companyId:actor.companyId,...(canCreatePayGroup?{canCreatePayGroup}:{}),handoff:{id:source.id,applicationId:(await nativePeoplePayrollReadAll<{application_id:string}>('people_payroll_rd_hire_handoff_offer',[source.offer_id,actor.companyId],database).then(result=>result.results[0]?.application_id??null))!,offerVersion:source.offer_version,candidateVersion:source.candidate_version,legalName:source.legal_name,email:source.email,jobTitle:source.job_title,currency:source.currency,baseAmountMinor:source.base_amount_minor,startDate:source.start_date},receipt,payGroups,people,canConsume:!receipt&&eligible,purchase:access?{newWork:access.newWork,settleExisting:access.settleExisting,history:access.history,revision:access.revision}:undefined};
 });
}
