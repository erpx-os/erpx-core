import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {executeNativeFirst,nativeStatement} from "@erpx/platform-runtime-server/public/native-plan";
import {nativeTalentGuard,nativeTalentPlan} from "./native-talent-read";
import {talentHirePeopleSourceReadLocks} from "@erpx/people-payroll-server/public/hire-purchase-sources";
import {readPurchasedAccesses, companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-command-boundary";
import {talentPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
type TalentCapability="recruit.positions"|"recruit.candidates"|"recruit.applications"|"recruit.offers";
type TalentTarget={kind:"requisition"|"candidate"|"application"|"proposal"|"offer"|"handoff";id:string};
const capabilities:readonly TalentCapability[]=["recruit.positions","recruit.candidates","recruit.applications","recruit.offers"];
const authorityKinds:Readonly<Record<string,string>>={"records.read":"talent_rd_scope_records_read","records.review":"talent_rd_scope_records_review","records.write":"talent_rd_scope_records_write","talent.documents.read":"talent_rd_scope_talent_documents_read","talent.documents.manage":"talent_rd_scope_talent_documents_manage","people.manage":"talent_rd_scope_people_manage","legal.hold":"talent_rd_scope_legal_hold","legal.hold.release":"talent_rd_scope_legal_hold_release","legal.destroy":"talent_rd_scope_legal_destroy"};
// All owner-source images (candidate, requisition, application, proposal,
// offer, handoff) are now planned by the native owner read port
// (RD_*_SOURCE_IMAGE[_FILE] kinds in native_talent_read_sql.rs); the bind
// tuple below is the exact non-candidate registry bind order.
const ownerImageKind=(target:TalentTarget,file:boolean)=>`talent_rd_${target.kind}_source_image${file?"_file":""}`;
export async function talentOwnerSourceImage(database:SqlDatabase,actor:WorkContext,target:TalentTarget,file=false){
 const kind=ownerImageKind(target,file);
 const values=target.kind==="candidate"?[target.id,actor.companyId]:[target.id,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId];
 const row=await executeNativeFirst<{image:string}>(database,await nativeTalentPlan(kind,values));
 return row?.image??null;
}
/** Deferred owner-source witness guard. The native owner port plans the
 * witness condition (the exact image read plus the fixed witness bind) for
 * the target family; the guard descriptor still executes on the caller's
 * unit at commit time and no SQL is composed here. */
const witnessGuardKind=(target:TalentTarget,file:boolean)=>`talent_gd_${target.kind}_source_image${file?"_file":""}`;
export function talentOwnerSourceWitnessAssertion(database:SqlDatabase,key:string,step:string,actor:WorkContext,target:TalentTarget,witness:string,file=false){
 const values=target.kind==="candidate"?[target.id,actor.companyId]:[target.id,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId];
 return nativeTalentGuard(database,key,step,witnessGuardKind(target,file),[...values,witness]);
}
export async function talentOwnerSourceReadLocks(database:SqlDatabase,companyId:string,handoff=false){const locks=companyPurchaseReadLocks(database,companyId);return [locks[0],nativeStatement(database,await nativeTalentPlan("talent_rd_owner_source_locks",[])),...(handoff?talentHirePeopleSourceReadLocks(database):[]),...locks.slice(1)];}
export async function requireTalentCurrentAuthority(database:SqlDatabase,actor:WorkContext,permissions:readonly string[],key:string){
 for(const permission of permissions){const kind=authorityKinds[permission];if(!kind)throw new ApiError(422,"TALENT_AUTHORITY_PERMISSION_REQUIRED","Review the Recruitment authority permission.");const allowed=await executeNativeFirst<{allowed:boolean}>(database,await nativeTalentPlan(kind,[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId]));if(!allowed?.allowed)throw new ApiError(403,"TALENT_ACCESS_CHANGED","Choose a current authorized Recruitment work role.");}
 await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),await nativeClearCommandAssertions(database, actor.companyId, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
}
export async function talentPurchaseControls(actor:WorkContext,provided?:SqlDatabase){const mode=await talentPackageEnforcementMode();if(mode==="disabled")return undefined;const database=provided??(await holdingResources(actor.holdingId)).write;await requireTalentCurrentAuthority(database,actor,["records.read","records.review"],`talent-controls:${randomUUID()}`);const purchases=await readPurchasedAccesses(database,mode,actor.companyId,capabilities);return Object.fromEntries(Object.entries(purchases).map(([capability,access])=>[capability,{newWork:access.newWork,settleExisting:access.settleExisting,history:access.history,revision:access.revision}]));}
// Dead purchased-command wrappers retired (R8W165): withTalentPurchasedRead,
// withTalentPurchasedCommand/withTalentHirePurchasedCommand and the sync
// hire pay-group lease had zero prod consumers; talentPurchaseControls
// remains TS pending a native controls surface (composition-owned).
