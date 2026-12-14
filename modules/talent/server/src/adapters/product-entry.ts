import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {TalentHireProductEntryScope,TalentProductSourceTarget,TalentSourcePurchaseControls} from "@erpx/talent-server/domain/product-entry";
import {readPurchasedAccesses,checkPurchasedCapability} from "@erpx/commercial-server/public/purchase-command-boundary";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {executeNativeFirst} from "@erpx/platform-runtime-server/public/native-plan";
import {nativeTalentPlan} from './native-talent-read';
/** Original hire consumption uses Company people.manage; it never requires a
 * Talent module assignment. This named discovery does not choose an HR role. */
export async function talentHireProductSourceEntry(database:SqlDatabase,scope:TalentHireProductEntryScope,id:string){
 if(scope.branchId||scope.departmentId||!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 const source=await executeNativeFirst(database,await nativeTalentPlan("talent_rd_product_hire_entry",[scope.companyId,id,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.assignmentVersion]));
 return source?{capability:"recruit.offers" as const,purchasePurpose:"history" as const}:null;
}
/** Candidate preservation is an original Company HR/Legal permission. No
 * contact-bearing Talent workspace or general Legal access is granted here. */
export async function talentCandidatePrivacyProductSourceEntry(database:SqlDatabase,scope:TalentHireProductEntryScope,id:string){
 if(scope.branchId||scope.departmentId||!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 const permissions=["legal.hold","legal.hold.release","legal.destroy","people.manage"],row=await executeNativeFirst(database,await nativeTalentPlan("talent_rd_product_candidate_privacy",[scope.companyId,id,...permissions.flatMap(()=>[scope.assignmentId,scope.userId,scope.role]),scope.assignmentId,scope.assignmentVersion]));
 return row?{capability:"recruit.candidates" as const,purchasePurpose:"history" as const}:null;
}

/** Server-only read gate for the two existing source pages. The closure retains
 * the captured assignment version; only its minimal purchase result is returned
 * by owner workspaces. It grants no mutation, discovery or general People read. */
export async function beginTalentProductSourceRead(actor:WorkContext,target:TalentProductSourceTarget){
 const database=(await holdingResources(actor.holdingId)).write,version=actor.authority?.assignmentVersion??actor.iam?.queuedAssignmentVersion??(await executeNativeFirst<{version:number}>(database,await nativeTalentPlan("talent_rd_assignment_version",[actor.assignmentId,actor.userId,actor.companyId,actor.role])))?.version;
 const scope:TalentHireProductEntryScope={companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,userId:actor.userId,assignmentId:actor.assignmentId,assignmentVersion:version??0,role:actor.role},capability=target.kind==="hire"?"recruit.offers":"recruit.candidates",permission=target.kind==="hire"?"people.manage":["legal.hold","legal.hold.release","legal.destroy","people.manage"].find(value=>hasPermission(actor,value));
 const verify=async():Promise<TalentSourcePurchaseControls>=>{
  if(!permission)throw new ApiError(403,"CANDIDATE_PRIVACY_FORBIDDEN","A Company HR or Legal privacy permission is required.");
  // Lazy loading retains the existing Talent / People composition module order.
  const {requireTalentCurrentAuthority}=await import("@erpx/talent-server/adapters/purchases");await requireTalentCurrentAuthority(database,actor,[permission],`talent-product-source:${crypto.randomUUID()}`);
  await checkPurchasedCapability(database,"enforced",{companyId:actor.companyId,capability,purpose:"history"});
  const source=target.kind==="hire"?await talentHireProductSourceEntry(database,scope,target.id):await talentCandidatePrivacyProductSourceEntry(database,scope,target.id);
  if(!source)throw new ApiError(404,target.kind==="hire"?"HIRE_HANDOFF_NOT_FOUND":"CANDIDATE_NOT_FOUND","The current purchased source is unavailable in this Company.");
  const access=(await readPurchasedAccesses(database,"enforced",actor.companyId,[capability]))[capability];if(!access.history)await checkPurchasedCapability(database,"enforced",{companyId:actor.companyId,capability,purpose:"history"});return {newWork:access.newWork,settleExisting:access.settleExisting,history:access.history,revision:access.revision};
 };await verify();return verify;
}
