import {ppRd36NumberedTwoPred} from './pp-read-tail-r36-sources';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {iamAccessPackage, iamAssignmentActive, iamCaseGrants, iamCaseImage, iamCaseKindCompany, iamCaseKindId, iamOrgPosition, iamPackageRevisions, iamPositionPackage} from './pp-read-tail-r69-native';
import "server-only";
import {randomUUID} from "node:crypto";
import type {PoolClient} from "pg";
import type {IamActor} from "@erpx/identity-access-server/public/iam-context";
import {assertIamOwnerTransaction,deferIamOwnerCheck} from "@erpx/identity-access-server/public/iam-transactions";
import {transactionDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {flushFinanceDeferredEffects} from "@erpx/finance-server/public/finance-transactions";
import {companyPurchaseReadLocks, checkPurchasedCapability, primePurchaseBoundary, runPurchaseBoundary, purchaseCommandFailure} from "@erpx/commercial-server/public/purchase-boundary-client";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";

// Local mirror of the identity iam-store JSON-field parse (iam-service-reads):
// on a raw client the review `payload` arrives as a JSON string.
const iamJsonField=(row:Record<string,unknown>,key:string):Record<string,unknown>=>typeof row[key]==="string"?{...row,[key]:JSON.parse(row[key] as string)}:row;

/** IAM recipes and position bindings remain shared identity foundation. Only an
 * actual employment lifecycle case consumes People lifecycle authority. */
async function prepare(client:PoolClient,actor:IamActor,key:string,capability:string,purpose:CapabilityPurpose,source:()=>Promise<unknown>,identity?:()=>Promise<unknown>,finalAuthority?:()=>Promise<void>){
 const mode=await peoplePackageEnforcementMode();if(mode==="disabled")return;
 assertIamOwnerTransaction(client);
 if(actor.platform||actor.scopeKind!=="holding")throw new ApiError(403,"COMPANY_SCOPE_REQUIRED","Choose current Company authority for this work.");
 const database=transactionDatabase(client),checkKey=`people-iam:${randomUUID()}`;
 await database.batch(companyPurchaseReadLocks(database,actor.companyId));
 const replay=(await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_iam_purchase_receipt',[key,actor.companyId,actor.userId],database)).results.length>0,scope={companyId:actor.companyId,capability,purpose:replay?"history" as const:purpose},boundary=(await primePurchaseBoundary(database,mode,checkKey,scope))!;
 // The selected assignment, identity, role publication and work context remain
 // exactly those that authorized the command; no alternate account role helps.
 const authority=async()=>{
  const row=(await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_iam_purchase_authority',[actor.sessionId,actor.companyId,actor.userId,actor.sessionId,actor.assignmentId,actor.companyId,actor.userId,actor.role],database)).results[0];
  if(!row?.active||row.assignment_id!==actor.assignmentId||Number(row.assignment_version)!==Number(row.selected_version)||Number(row.expires_at)<=Date.now()||actor.authority&&Number(row.revision)!==actor.authority.revision||actor.iam&&(Number(row.published_revision)!==actor.iam.roleRevision||Number(row.identity_version??0)!==actor.iam.identityVersion))throw new ApiError(403,"PEOPLE_IAM_AUTHORITY_CHANGED","Choose your current authorized work role again.");
  return JSON.stringify(row);
 };
 const originalAuthority=await authority(),originalIdentity=identity?JSON.stringify(await identity()):undefined;
 await checkPurchasedCapability(database,mode,scope);await runPurchaseBoundary(database, boundary.before);
 let expected=JSON.stringify(await source());
 deferIamOwnerCheck(client,async()=>{
  try{await flushFinanceDeferredEffects(database);
   if(!replay)await finalAuthority?.();
   if(await authority()!==originalAuthority)throw new ApiError(403,"PEOPLE_IAM_AUTHORITY_CHANGED","Your selected authority changed before completion.");
   if(identity&&JSON.stringify(await identity())!==originalIdentity||JSON.stringify(await source())!==expected)throw new ApiError(409,"PEOPLE_IAM_SOURCE_CHANGED","The original People or identity source changed before completion.");
   const observed=await runPurchaseBoundary(database, [...boundary.after,clearWorkflowCommandAssertions(database, checkKey)]);boundary.observe?.(observed);
  }catch(error){throw purchaseCommandFailure(error)??error;}
 });
 return async()=>{if(identity&&JSON.stringify(await identity())!==originalIdentity)throw new ApiError(409,"PEOPLE_IAM_SOURCE_CHANGED","The original People source changed.");expected=JSON.stringify(await source());};
}
function lifecycleSource(client:PoolClient,companyId:string,caseId:string){
 const database=transactionDatabase(client);
 const identity=async()=>(await iamCaseImage<{source:string}>(database,companyId,caseId))?.source??null;
 const source=async()=>({case:await identity(),grants:(await iamCaseGrants<{source:string}>(database,companyId,caseId)).results.map(r=>r.source)});
 return {identity,source};
}
export async function preparePeopleIamCommand(client:PoolClient,actor:IamActor,key:string,operation:string,input:unknown){
 if(await peoplePackageEnforcementMode()==="disabled")return;
 const database=transactionDatabase(client);await database.batch(companyPurchaseReadLocks(database,actor.companyId));
 const value=input as Record<string,unknown>;
 if(operation.startsWith("people.package.")){
  const packageInput=value.input as Record<string,unknown>,id=String(packageInput.id??`package-${key}`);
  return prepare(client,actor,key,"foundation.identity","new-work",async()=>({package:await iamAccessPackage<Record<string,unknown>>(database,actor.companyId,id),revisions:(await iamPackageRevisions<Record<string,unknown>>(database,actor.companyId,id)).results}));
 }
 if(operation.startsWith("people.position.")){
  const id=String(value.positionId);
  return prepare(client,actor,key,"foundation.identity",operation.endsWith("preview")?"history":"new-work",async()=>({position:await iamOrgPosition<Record<string,unknown>>(database,actor.companyId,id),binding:await iamPositionPackage<Record<string,unknown>>(database,actor.companyId,id),package:(await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_iam_package_revision',[actor.companyId,value.packageId,value.revision],database)).results[0]??null}));
 }
 if(operation==="people.lifecycle.request-access"){
  const id=String(value.id),row=await iamCaseKindCompany<{kind:string}>(database,actor.companyId,id);
  if(!row)throw new ApiError(404,"PEOPLE_SOURCE_NOT_FOUND","The lifecycle source was not found in this Company.");
  const source=lifecycleSource(client,actor.companyId,id);
  return prepare(client,actor,key,"people.lifecycle",["offboarding","suspend"].includes(row.kind)?"settle-existing":"new-work",source.source,source.identity);
 }
}
/** Called by the original IAM review owner before reading its review/receipt.
 * Classification uses persisted review and case rows, never caller labels. */
export async function preparePeopleLifecycleIamReview(client:PoolClient,actor:IamActor,reviewId:string,decision:"approve"|"reject",key:string){
 if(await peoplePackageEnforcementMode()==="disabled"||actor.platform)return;
 const database=transactionDatabase(client);await database.batch(companyPurchaseReadLocks(database,actor.companyId));
 const rowRaw=(await nativePeoplePayrollReadAll<{kind:string;payload:Record<string,unknown>;created_by:string}>('people_payroll_rd_iam_review_by_id',[reviewId,actor.companyId],database)).results[0]??null;
 const row=rowRaw?iamJsonField(rowRaw as unknown as Record<string,unknown>,'payload') as typeof rowRaw:null;
 if(!row||!String(row.kind).startsWith("people.lifecycle."))return;
 const caseId=String(row.payload.caseId),actual=await iamCaseKindId<{kind:string}>(database,caseId,actor.companyId);
 if(!actual)throw new ApiError(404,"PEOPLE_SOURCE_NOT_FOUND","The lifecycle source was not found in this Company.");
 const original=lifecycleSource(client,actor.companyId,caseId),review=async()=>{const r=(await nativePeoplePayrollReadAll<{kind:string;payload:Record<string,unknown>;created_by:string}>('people_payroll_rd_iam_review_by_id',[reviewId,actor.companyId],database)).results[0]??null;return r?iamJsonField(r as unknown as Record<string,unknown>,'payload') as typeof r:null;};
 return prepare(client,actor,key,"people.lifecycle",decision==="reject"||["offboarding","suspend"].includes(actual.kind)?"settle-existing":"new-work",async()=>({review:await review(),...await original.source()}),async()=>({case:await original.identity(),review:await review()}),decision!=="approve"?undefined:async()=>{
  const current=await iamAssignmentActive(database,String(row.payload.authorizingAssignmentId),actor.companyId,String(row.created_by));
  if(!current)throw new ApiError(403,"PEOPLE_IAM_PROPOSER_CHANGED","The original requester's authority changed before completion.");
 });
}
