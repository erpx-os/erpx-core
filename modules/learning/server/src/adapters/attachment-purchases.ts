import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults, companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-boundary-client";
import {learningPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {AttachmentOperation} from "@erpx/files-server/public/attachments/types";
import {planLearningKind} from "./native-learning-plan";
import {assertionPlan} from "@erpx/workflow-server/public/command-assertions";
import {executeNativeFirst,nativeStatement} from "@erpx/platform-runtime-server/public/native-plan";

type Target="learning_course"|"learning_assignment";
export type LearningAttachmentPurchase={companyId:string;capability:"learn.courses"|"learn.certificates";purpose:CapabilityPurpose;actor:WorkContext;targetType:Target;targetId:string;witness:string};
function sourceKind(type:Target){
 if(type==="learning_course")return 'learning_rd_attachment_purchase_course_source';
 return 'learning_rd_attachment_purchase_assignment_source';
}
export async function learningAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,type:string,id:string):Promise<LearningAttachmentPurchase|null>{
 if(!["learning_course","learning_assignment"].includes(type)||await learningPackageEnforcementMode()==="disabled")return null;
 const targetType=type as Target;
 const row=await executeNativeFirst<{image:string}>(database,await planLearningKind(sourceKind(targetType),[id,actor.companyId]));
 if(!row)throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original Learning file source is unavailable.");
 return {companyId:actor.companyId,capability:targetType==="learning_course"?"learn.courses":"learn.certificates",purpose:targetType==="learning_course"?"new-work":"settle-existing",actor,targetType,targetId:id,witness:row.image};
}
/** Original sensitive Files policy decides read/manage/self first. Purchasing
 * never replaces that policy or imposes a full People management dependency. */
export async function authorizeLearningAttachmentPurchase(database:SqlDatabase,actor:WorkContext,type:string,id:string,operation:AttachmentOperation){
 const scope=await learningAttachmentPurchaseScope(database,actor,type,id);if(!scope)return;
 const key=`learning-file-read:${randomUUID()}`;
 await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),await nativeClearCommandAssertions(database, actor.companyId, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
 await checkPurchasedCapability(database,await learningPackageEnforcementMode(),{companyId:scope.companyId,capability:scope.capability,purpose:operation==="read"?"history":scope.purpose});
}
export async function learningAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly LearningAttachmentPurchase[]){
 if(!scopes.length||await learningPackageEnforcementMode()==="disabled")return [];
 const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(companyId=>companyPurchaseReadLocks(database,companyId));
 // File binding advances the original course/assignment version. Acquire
 // the writer lease before any snapshot instead of upgrading two concurrent
 // Company SHARE leases after both have reached their owner effects.
 return [...locks.map(items=>items[0]),nativeStatement(database,await planLearningKind('learning_lock_attachment_purchase_sources',[])),...locks.flatMap(items=>items.slice(1))];
}
export async function learningAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly LearningAttachmentPurchase[]){
 const mode=await learningPackageEnforcementMode();if(!scopes.length||mode==="disabled")return;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.targetType}:${scope.targetId}:${scope.purpose}`,scope])).values()];
 const boundaries=await Promise.all(unique.map(async scope=>{const key=`learning-file-purchase:${randomUUID()}`;return {key,companyId:scope.companyId,boundary:(await primePurchaseBoundary(database,mode,key,scope))!};}));
 const guards=async (phase:string)=>(await Promise.all(unique.map(async scope=>{
  const actor=scope.actor,key=`learning-file-${phase}:${randomUUID()}`;
  // These are the original sensitive Files writers. Completion may change
  // its own phase fields only inside the private complete-command marker;
  // the outer owner unit compares the full final assignment and certificate.
  const writerArgs=scope.targetType==="learning_course"?[actor.role,actor.companyId]:[actor.role,actor.companyId,actor.userId];
  const scopeArgs=scope.targetType==="learning_course"?[]:[actor.branchId,actor.branchId,actor.departmentId,actor.departmentId];
  const guardKind=scope.targetType==="learning_course"?'learning_guard_attachment_purchase_course_source':'learning_guard_attachment_purchase_assignment_source';
  return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),assertionPlan(database,key,"learning-file-source",await planLearningKind(guardKind,[scope.targetId,scope.companyId,scope.witness,...scopeArgs,...writerArgs])),await nativeClearCommandAssertions(database, actor.companyId, key)];
 }))).flat();
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...await guards("before")],after:[...financeDeferredEffectStatements(database),...await guards("after"),...boundaries.flatMap(item=>item.boundary.after),...await Promise.all(boundaries.map(item=>nativeClearCommandAssertions(database, item.companyId, item.key)))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
export function learningAttachmentFailure(error:unknown){let current=error;for(let depth=0;depth<5&&current&&typeof current==="object";depth++){const item=current as {code?:string;detail?:string;cause?:unknown};if(item.code==="23514"&&item.detail?.includes("learning-file-"))return new ApiError(409,"LEARNING_ATTACHMENT_CHANGED","The Learning file source or current authority changed.");current=item.cause;}return null;}
