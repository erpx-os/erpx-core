import {hasPermission} from "@erpx/platform-contracts/permissions";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type {Row} from '@erpx/commerce-server/public/commerce';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { hasModuleAccess } from "@erpx/platform-catalogue/module-access";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { createLearningExecutiveEvidence, createLearningWork, type LearningExecutiveEvidenceMetric } from "@erpx/learning-server/application/learning";
import type { LearningAssignment as Assignment } from "@erpx/learning-server/domain/learning";
import {requireLearningPurchasedRead} from "@erpx/learning-server/adapters/purchases";
import {nativeLearningEvidenceRow,type NativeLearningEvidenceRow} from "./native-lane-31/client";
export type { LearningExecutiveEvidenceMetric } from "@erpx/learning-server/application/learning";
function access(a: WorkContext, write = false) {
  requirePermission(a, write ? "records.write" : "records.read");
  if (!hasModuleAccess(a.modules, "learning"))
    throw new ApiError(
      403,
      "MODULE_FORBIDDEN",
      "Your current role cannot access Learning.",
    );
}
/* Native learning workspace/detail reads are owned by the mounted axum port
 * (@erpx/learning-server/public/native-learning). The TypeScript workspace and
 * detail readers were read-only and are retired; no TS fallback remains.
 * Assignment writes likewise execute only in the mounted axum Learning route
 * (learning_http ChangeAssignment via the native command client); the former
 * fail-closed TypeScript change stub and its witnesses are retired. */
/* Native learning assignment detail (history/handoff/certificate) is owned by
 * the mounted axum port; the TS detail reader and its export are retired. */
/* Native evidence-detail reads are owned by the mounted axum port
 * (native_lane_31). The two former inline SQL readers are retired; the retained
 * TypeScript consumer only transports bounded identities and validates the
 * projected row. There is no SQL fallback. */
const evidenceRow=(row:NativeLearningEvidenceRow|null)=>row?(Object.fromEntries(Object.entries(row).filter(([,value])=>value!==undefined)) as Row):null;
function nativeLearningExecutiveEvidence(_db:SqlDatabase){return createLearningExecutiveEvidence({authorize:access,error:violation=>new ApiError(violation.status,violation.code,violation.message),
 completions:(a,id,range)=>nativeLearningEvidenceRow(a,"learning-completions",id,range).then(evidenceRow),
 overdue:(a,id)=>nativeLearningEvidenceRow(a,"overdue-required-learning",id).then(evidenceRow),
 });}
export async function learningExecutiveEvidenceRow(db:SqlDatabase,a:WorkContext,metric:LearningExecutiveEvidenceMetric,recordId:string,range?:{from:number;toExclusive:number}){await requireLearningPurchasedRead(db,a,metric==="learning-completions"?"learn.results":"learn.assignments");return nativeLearningExecutiveEvidence(db)(a,metric,recordId,range);}
/* Native learning work read. The mounted axum workspace route owns the scoped
 * assignments + eligibility SQL and applies results-history redaction before
 * the rows leave the owner; the TS work projection consumes that payload. The
 * learnerEligible predicate is retired with that read and now lives inside the
 * native assignment-command witness statement. */
export async function nativeLearningWork(a:WorkContext):Promise<import("@erpx/work-projection-ui/lib/work-item").WorkItem[]>{
 if(!hasModuleAccess(a.modules,"learning"))return [];
 let page:Awaited<ReturnType<typeof import("@erpx/platform-workplace/lib/native-learning").nativeLearningWorkspacePage>>;
 try{
  page=await (await import("@erpx/platform-workplace/lib/native-learning")).nativeLearningWorkspacePage(a);
 }catch(error){if(error instanceof ApiError&&error.code==="PACKAGE_REQUIRED")return [];throw error;}
 const assignments=page.assignments as unknown as Assignment[];
 const workspace={courses:[],assignments,people:[],canWrite:page.canWrite,canReview:page.canReview,actorId:page.actorId,purchases:page.purchases};
 const items=await createLearningWork({workspace:async()=>workspace})(a),itemsById=new Map(assignments.map(row=>[row.id,row]));if(!page.purchases)return items;
 const p=page.purchases;
 return items.map(item=>{const assignment=itemsById.get(item.id),resultAction=assignment?.status==="in_progress",canAct=item.canAct&&hasPermission(a,"records.write")&&!!p["learn.assignments"]?.settleExisting&&(!resultAction||hasPermission(a,"records.review")||!!p["learn.results"]?.settleExisting&&(!assignment?.required_for||!!p["learn.certificates"]?.settleExisting));return {...item,canAct,queue:item.queue==="todo"&&!canAct?"waiting" as const:item.queue};});
}

