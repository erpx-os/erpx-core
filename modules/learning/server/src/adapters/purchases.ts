import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {learningPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";

import type {LearningCapability,LearningPurchaseControls} from "@erpx/learning-server/domain/purchase-controls";
export type {LearningCapability,LearningPurchaseControls} from "@erpx/learning-server/domain/purchase-controls";
import {planLearningKind} from "./native-learning-plan";
import {executeNativeFirst} from "@erpx/platform-runtime-server/public/native-plan";
/* Learning writes are owned by the mounted axum routes (POST learning/courses,
 * learning/courses/{id}, learning/assignments, learning/assignments/{id},
 * learning/certificates/{id}/revoke) via the native-learning client. The former
 * zero-consumer TS purchase-command wrapper and its attachment marker are
 * retired; no TS fallback remains. */
const capabilities:LearningCapability[]=["learn.courses","learn.assignments","learn.results","learn.certificates","people.learner-reference"];
async function current(database:SqlDatabase,actor:WorkContext,key:string,permission:string){
 const binds=[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId];
 // Closed permissions keep their fixed kinds byte-untouched; any other
 // permission rides the bind-parameterized kind with the permission bound
 // at index 3 (the iam_role_allows slot), which is byte-identical to the
 // former literal render for every quote-free string and compares hostile
 // strings as values instead of interpolating them.
 const kind=permission==='records.read'?'learning_rd_current_assignment_records_read':permission==='records.write'?'learning_rd_current_assignment_records_write':permission==='records.review'?'learning_rd_current_assignment_records_review':null;
 const row=kind?await executeNativeFirst<{allowed:boolean}>(database,await planLearningKind(kind,binds)):await executeNativeFirst<{allowed:boolean}>(database,await planLearningKind('learning_rd_current_assignment_records_any_permission',[binds[0],binds[1],binds[2],permission,...binds.slice(3)]));
 if(!row?.allowed)throw new ApiError(403,"LEARNING_ACCESS_CHANGED","Choose a current Learning assignment.");
 await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),await nativeClearCommandAssertions(database, actor.companyId, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
}
export async function learningPurchaseControls(database:SqlDatabase,actor:WorkContext):Promise<LearningPurchaseControls|undefined>{
 const mode=await learningPackageEnforcementMode();if(mode==="disabled")return undefined;
 await current(database,actor,`learning-read:${randomUUID()}`,"records.read");
 const access=await readPurchasedAccesses(database,mode,actor.companyId,capabilities);
 return Object.fromEntries(capabilities.map(code=>[code,{newWork:access[code].newWork,settleExisting:access[code].settleExisting,history:access[code].history,revision:access[code].revision}]));
}
export async function requireLearningPurchasedRead(database:SqlDatabase,actor:WorkContext,capability:LearningCapability="learn.assignments"){
 const access=await learningPurchaseControls(database,actor);
 if(access&&!access[capability]?.history)throw new ApiError(403,"PACKAGE_REQUIRED","This Learning work requires its purchased capability or retained history.");
 return access;
}
