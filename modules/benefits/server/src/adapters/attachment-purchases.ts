import "server-only";
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {currentAssignmentReadScope} from "@erpx/identity-access-server/public/record-source-authority";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {AttachmentOperation,AttachmentPolicy} from "@erpx/files-server/public/attachments/types";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import {checkPurchasedCapability, companyPurchaseReadLocks, primePurchaseBoundary, observePurchaseResults} from "@erpx/commercial-server/public/purchase-boundary-client";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {requirePeopleCurrentAuthority} from "@erpx/people-payroll-server/public/people-purchases";
import {benefitSourceReadLocks} from "@erpx/benefits-server/adapters/purchases";
import {nativeBenefitReadFirst,nativeBenefitGuard} from "@erpx/benefits-server/adapters/native-benefit-read";
const tables={benefit_plan:"benefit_plans",benefit_dependent:"benefit_dependents",benefit_election:"benefit_elections"} as const;
type Target=keyof typeof tables;
const scopeReads={benefit_plan:'benefits_rd_attachment_plan_source',benefit_dependent:'benefits_rd_attachment_dependent_source',benefit_election:'benefits_rd_attachment_election_source'} as const;
const policyKinds={plan_read:{self:'benefits_rd_attachment_policy_plan_read_self',manager:'benefits_rd_attachment_policy_plan_read_manager'},plan_manage:{self:'benefits_rd_attachment_policy_plan_manage_self',manager:'benefits_rd_attachment_policy_plan_manage_manager'},dependent_read:{self:'benefits_rd_attachment_policy_dependent_read_self',manager:'benefits_rd_attachment_policy_dependent_read_manager'},dependent_manage:{self:'benefits_rd_attachment_policy_dependent_manage_self',manager:'benefits_rd_attachment_policy_dependent_manage_manager'},election_read_document:{self:'benefits_rd_attachment_policy_election_read_document_self',manager:'benefits_rd_attachment_policy_election_read_document_manager'},election_read_other:{self:'benefits_rd_attachment_policy_election_read_other_self',manager:'benefits_rd_attachment_policy_election_read_other_manager'},election_manage_document:{self:'benefits_rd_attachment_policy_election_manage_document_self',manager:'benefits_rd_attachment_policy_election_manage_document_manager'},election_manage_other:{self:'benefits_rd_attachment_policy_election_manage_other_self',manager:'benefits_rd_attachment_policy_election_manage_other_manager'}} as const;
type BenefitAttachmentPolicyVariant=keyof typeof policyKinds;
const guardFileSourcePlanManageKinds={manager_noauth_nohr:'benefits_guard_file_source_plan_manage_manager_noauth_nohr',manager_noauth_hr:'benefits_guard_file_source_plan_manage_manager_noauth_hr',manager_auth_nohr:'benefits_guard_file_source_plan_manage_manager_auth_nohr',manager_auth_hr:'benefits_guard_file_source_plan_manage_manager_auth_hr',self_noauth_nohr:'benefits_guard_file_source_plan_manage_self_noauth_nohr',self_noauth_hr:'benefits_guard_file_source_plan_manage_self_noauth_hr',self_auth_nohr:'benefits_guard_file_source_plan_manage_self_auth_nohr',self_auth_hr:'benefits_guard_file_source_plan_manage_self_auth_hr'} as const;
const guardFileSourceDependentManageKinds={manager_noauth_nohr:'benefits_guard_file_source_dependent_manage_manager_noauth_nohr',manager_noauth_hr:'benefits_guard_file_source_dependent_manage_manager_noauth_hr',manager_auth_nohr:'benefits_guard_file_source_dependent_manage_manager_auth_nohr',manager_auth_hr:'benefits_guard_file_source_dependent_manage_manager_auth_hr',self_noauth_nohr:'benefits_guard_file_source_dependent_manage_self_noauth_nohr',self_noauth_hr:'benefits_guard_file_source_dependent_manage_self_noauth_hr',self_auth_nohr:'benefits_guard_file_source_dependent_manage_self_auth_nohr',self_auth_hr:'benefits_guard_file_source_dependent_manage_self_auth_hr'} as const;
const guardFileSourceElectionManageDocumentKinds={manager_noauth_nohr:'benefits_guard_file_source_election_manage_document_manager_noauth_nohr',manager_noauth_hr:'benefits_guard_file_source_election_manage_document_manager_noauth_hr',manager_auth_nohr:'benefits_guard_file_source_election_manage_document_manager_auth_nohr',manager_auth_hr:'benefits_guard_file_source_election_manage_document_manager_auth_hr',self_noauth_nohr:'benefits_guard_file_source_election_manage_document_self_noauth_nohr',self_noauth_hr:'benefits_guard_file_source_election_manage_document_self_noauth_hr',self_auth_nohr:'benefits_guard_file_source_election_manage_document_self_auth_nohr',self_auth_hr:'benefits_guard_file_source_election_manage_document_self_auth_hr'} as const;
const guardFileSourceElectionManageOtherKinds={manager_noauth_nohr:'benefits_guard_file_source_election_manage_other_manager_noauth_nohr',manager_noauth_hr:'benefits_guard_file_source_election_manage_other_manager_noauth_hr',manager_auth_nohr:'benefits_guard_file_source_election_manage_other_manager_auth_nohr',manager_auth_hr:'benefits_guard_file_source_election_manage_other_manager_auth_hr',self_noauth_nohr:'benefits_guard_file_source_election_manage_other_self_noauth_nohr',self_noauth_hr:'benefits_guard_file_source_election_manage_other_self_noauth_hr',self_auth_nohr:'benefits_guard_file_source_election_manage_other_self_auth_nohr',self_auth_hr:'benefits_guard_file_source_election_manage_other_self_auth_hr'} as const;
export type BenefitAttachmentPurchase={companyId:string;capability:"people.benefits";purpose:"new-work"|"settle-existing";actor:WorkContext;targetType:Target;targetId:string;purposeKey:string;witness:string};
const target=(type:string):type is Target=>Object.hasOwn(tables,type);
function accessVariant(type:Target,purposeKey:string,read:boolean):BenefitAttachmentPolicyVariant{
 if(type==="benefit_plan")return read?"plan_read":"plan_manage";
 if(type==="benefit_dependent")return read?"dependent_read":"dependent_manage";
 return read?(purposeKey==="election_document"?"election_read_document":"election_read_other"):(purposeKey==="election_document"?"election_manage_document":"election_manage_other");
}
/** Native dispatch facts only: the policy statement bytes live in the Rust
 * registry (pinned by r29); callers consume the kind and binds, never a
 * rendered fragment. */
function access(actor:WorkContext,type:Target,purposeKey:string,read=false){
 const variant=accessVariant(type,purposeKey,read),manager=hasPermission(actor,read?"benefits.documents.read":"benefits.documents.manage"),args:(string|number|null)[]=manager?[actor.role,actor.companyId]:[];
 if(variant!=="plan_manage")args.push(actor.userId);
 return {args,kind:policyKinds[variant][manager?"manager":"self"],manager};
}
export async function benefitAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,policy:Pick<AttachmentPolicy,"targetType"|"purposeKey">,targetId:string):Promise<BenefitAttachmentPurchase|null>{
 if(!target(policy.targetType)||await peoplePackageEnforcementMode()==="disabled")return null;
 const row=await nativeBenefitReadFirst<{image:string}>(scopeReads[policy.targetType],[targetId,actor.companyId],database);
 if(!row)throw new ApiError(404,"BENEFIT_ATTACHMENT_CHANGED","The actual Benefits evidence source is unavailable in this Company.");
 return {companyId:actor.companyId,capability:"people.benefits",purpose:policy.targetType==="benefit_plan"?"new-work":"settle-existing",actor,targetType:policy.targetType,targetId,purposeKey:policy.purposeKey,witness:row.image};
}
export async function authorizeBenefitAttachmentPurchase(database:SqlDatabase,actor:WorkContext,policy:AttachmentPolicy,targetId:string,operation:AttachmentOperation){
 const scope=await benefitAttachmentPurchaseScope(database,actor,policy,targetId);if(!scope)return;
 await requirePeopleCurrentAuthority(database,actor,`benefit-file-read:${randomUUID()}`);
 const allowed=access(actor,scope.targetType,scope.purposeKey,operation==="read"),placementArgs=scope.targetType==="benefit_plan"?[]:[actor.branchId,actor.branchId,actor.departmentId,actor.departmentId];
 if(!await nativeBenefitReadFirst(allowed.kind,[scope.targetId,scope.companyId,...allowed.args,...placementArgs],database))throw new ApiError(404,"BENEFIT_ATTACHMENT_CHANGED","The current Benefits evidence policy no longer permits this source.");
 await checkPurchasedCapability(database,await peoplePackageEnforcementMode(),{companyId:scope.companyId,capability:scope.capability,purpose:operation==="read"?"history":scope.purpose});
}
/** Standalone binding advances the actual owner version. Writer leases are
 * acquired at Files atomic entry before the first Company/IAM snapshot. */
export async function benefitAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly BenefitAttachmentPurchase[]){
 if(!scopes.length||await peoplePackageEnforcementMode()==="disabled")return [];
 const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(company=>companyPurchaseReadLocks(database,company));
 return [...locks.map(items=>items[0]),...benefitSourceReadLocks(database),...locks.flatMap(items=>items.slice(1))];
}
/** Exact dispatch for the native plan-manage file-source guard kinds: only
 * the plan target (no placement binds, no self bind) with the manager-args length
 * and a census current-assignment length (16/20/22/26) selects a kind. */
function planFileSourceGuardKind(targetType:Target,manager:boolean,allowedArgsLength:number,currentArgsLength:number){
 if(targetType!=="benefit_plan"||allowedArgsLength!==(manager?2:0))return "";
 const current=currentArgsLength===16?"noauth_nohr":currentArgsLength===20?"noauth_hr":currentArgsLength===22?"auth_nohr":currentArgsLength===26?"auth_hr":"";
 return current?(guardFileSourcePlanManageKinds as Record<string,string>)[`${manager?"manager":"self"}_${current}`]:"";
}
/** Exact dispatch for the native dependent-manage,
 * election-manage-document and election-manage-other file-source guard
 * kinds: only those target variants (placement binds present, self bind
 * present) with the manager/self allowed-args length and a census
 * current-assignment length (16/20/22/26) selects a kind. The
 * election-manage-other native policy kind carries the
 * `(iam_same_person(?,…) AND FALSE)` self branch, byte-identical to the RD
 * policy kinds, so placeholders == binds. Together with the plan-manage
 * dispatch this covers every command-boundary variant, so no retained
 * assertion fallback remains. */
function manageFileSourceGuardKind(targetType:Target,purposeKey:string,manager:boolean,allowedArgsLength:number,currentArgsLength:number){
 const kinds=targetType==="benefit_dependent"?guardFileSourceDependentManageKinds:targetType==="benefit_election"?(purposeKey==="election_document"?guardFileSourceElectionManageDocumentKinds:guardFileSourceElectionManageOtherKinds):null;
 if(!kinds||allowedArgsLength!==(manager?3:1))return "";
 const current=currentArgsLength===16?"noauth_nohr":currentArgsLength===20?"noauth_hr":currentArgsLength===22?"auth_nohr":currentArgsLength===26?"auth_hr":"";
 return current?(kinds as Record<string,string>)[`${manager?"manager":"self"}_${current}`]:"";
}
export async function benefitAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly BenefitAttachmentPurchase[]){
 const mode=await peoplePackageEnforcementMode();if(!scopes.length||mode==="disabled")return;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.targetType}:${scope.targetId}:${scope.purposeKey}`,scope])).values()],boundaries=await Promise.all(unique.map(async scope=>{const key=`benefit-file-purchase:${randomUUID()}`;return {key,companyId:scope.companyId,boundary:(await primePurchaseBoundary(database,mode,key,scope))!};}));
 const guards=async (phase:string)=>(await Promise.all(unique.map(async scope=>{const actor=scope.actor,key=`benefit-file-${phase}:${randomUUID()}`,allowed=access(actor,scope.targetType,scope.purposeKey),current=await currentAssignmentReadScope(actor,"workforce_actor_scope"),placementArgs=scope.targetType==="benefit_plan"?[]:[actor.branchId,actor.branchId,actor.departmentId,actor.departmentId],guardKind=planFileSourceGuardKind(scope.targetType,allowed.manager,allowed.args.length,current.args.length)||manageFileSourceGuardKind(scope.targetType,scope.purposeKey,allowed.manager,allowed.args.length,current.args.length),guardBinds=[scope.targetId,scope.companyId,scope.witness,...allowed.args,...placementArgs,actor.companyId,actor.branchId,actor.departmentId,...current.args];
 return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),nativeBenefitGuard(database,guardKind,key,"benefit-file-source",guardBinds),await nativeClearCommandAssertions(database, actor.companyId, key)];}))).flat();
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...await guards("before")],after:[...financeDeferredEffectStatements(database),...await guards("after"),...boundaries.flatMap(item=>item.boundary.after),...await Promise.all(boundaries.map(item=>nativeClearCommandAssertions(database, item.companyId, item.key)))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
export function benefitAttachmentFailure(error:unknown){let current=error;for(let depth=0;depth<5&&current&&typeof current==="object";depth++){const failure=current as {code?:string;detail?:string;cause?:unknown};if(failure.code==="23514"&&failure.detail?.includes("benefit-file-")){const mapped=new ApiError(409,"BENEFIT_ATTACHMENT_CHANGED","The actual Benefits evidence source or selected role changed. Refresh before retrying.");mapped.cause=current;return mapped;}current=failure.cause;}return null;}
