import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {TalentHireProductEntryScope,TalentProductSourceTarget,TalentSourcePurchaseControls} from "@erpx/talent-server/domain/product-entry";
import {readPurchasedAccesses,checkPurchasedCapability} from "@erpx/commercial-server/public/purchase-boundary-client";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {executeNativeFirst} from "@erpx/platform-runtime-server/public/native-plan";
import {nativeRequest} from "@erpx/platform-runtime-server/public/native-http";
import {randomUUID} from "node:crypto";
import {nativeTalentPlan} from './native-talent-read';
/** Holding identity is optional for legacy scope-only callers: when present
 * the W1 witnesses execute on the mounted owner-read route; when absent the
 * caller-unit planned read on the caller's holding-scoped database is kept. */
export type TalentProductEntryScope=TalentHireProductEntryScope&{holdingSlug?:string;holdingId?:string};
type HoldingTarget=Readonly<{origin:string;holdingSlug:string;holdingId:string}>;
const reservedPorts=new Set([3000,3001,3100,3101,3103,5432,5433,5435,8080]);
const ownerUnavailable=():never=>{throw new ApiError(503,"NATIVE_TALENT_READ_UNAVAILABLE","The native Talent read service is unavailable.");};
const isRecord=(value:unknown):value is Record<string,unknown>=>value!==null&&typeof value==="object"&&!Array.isArray(value);
/** Strict private-base configuration for the mounted Talent owner-read
 * route, matched to the caller's Holding exactly as in purchases.ts:
 * loopback HTTP base on an unreserved port, bounded timeout, distinct
 * https Holding origins, and the presented slug/id present together. */
function ownerCfg(identity:{holdingSlug?:string;holdingId?:string}){
 const raw=process.env.ERPX_NATIVE_TALENT_READ_CONFIG;
 if(raw===undefined)return ownerUnavailable();
 let value:unknown;
 try{value=JSON.parse(raw);}catch{return ownerUnavailable();}
 if(!isRecord(value)||typeof value.privateBaseUrl!=="string"||typeof value.timeoutMs!=="number"||!Number.isSafeInteger(value.timeoutMs)||value.timeoutMs<250||value.timeoutMs>30_000||!Array.isArray(value.holdings)||value.holdings.length<1||value.holdings.length>64)return ownerUnavailable();
 let base:URL;
 try{base=new URL(value.privateBaseUrl);}catch{return ownerUnavailable();}
 const port=Number(base.port);
 if(base.protocol!=="http:"||!["127.0.0.1","[::1]"].includes(base.hostname)||!base.port||reservedPorts.has(port)||(port>=3200&&port<=3299)||base.username||base.password||value.privateBaseUrl!==base.origin)return ownerUnavailable();
 const holdings:HoldingTarget[]=[],hosts=new Set<string>();
 for(const item of value.holdings){
  if(!isRecord(item)||typeof item.origin!=="string"||typeof item.holdingSlug!=="string"||typeof item.holdingId!=="string")return ownerUnavailable();
  let origin:URL;
  try{origin=new URL(item.origin);}catch{return ownerUnavailable();}
  if(origin.protocol!=="https:"||item.origin!==origin.origin||origin.username||origin.password||!/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug)||hosts.has(origin.host))return ownerUnavailable();
  hosts.add(origin.host);
  holdings.push({origin:item.origin,holdingSlug:item.holdingSlug,holdingId:item.holdingId});
 }
 const holding=holdings.find(item=>(!identity.holdingSlug||item.holdingSlug===identity.holdingSlug)&&(!identity.holdingId||item.holdingId===identity.holdingId));
 if(!holding)return ownerUnavailable();
 const host=new URL(holding.origin).host;
 if(!host)return ownerUnavailable();
 return {base:base.origin,timeout:value.timeoutMs,holding,host};
}
/** One allow-listed W1 read executed by the mounted owner-read route on one
 * owner unit; returns the first row or null. Every failure keeps the retired
 * plan transport's exact fail-closed mapping (503
 * NATIVE_TALENT_READ_UNAVAILABLE), with no fallback for the adopted branch. */
async function ownerFirst<T>(identity:{holdingSlug?:string;holdingId?:string},kind:string,values:readonly unknown[]):Promise<T|null>{
 const {base,timeout,holding,host}=ownerCfg(identity);
 let response:Response;
 try{response=await nativeRequest(new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/talent/owner-read`,base),{method:"POST",headers:{host,origin:holding.origin,"content-type":"application/json",accept:"application/json","cache-control":"no-cache","idempotency-key":randomUUID(),"x-erpx-context-company":holding.holdingId},body:JSON.stringify({kind,values})},timeout);}catch{return ownerUnavailable();}
 if(response.status!==200){void response.body?.cancel().catch(()=>undefined);return ownerUnavailable();}
 const payload=await response.json().catch(():unknown=>null);
 const rows=isRecord(payload)?(payload as {data?:{rows?:unknown}}).data?.rows:undefined;
 if(!Array.isArray(rows)||!rows.every(isRecord))return ownerUnavailable();
 return (rows[0] as T|undefined)??null;
}
/** Original hire consumption uses Company people.manage; it never requires a
 * Talent module assignment. This named discovery does not choose an HR role. */
export async function talentHireProductSourceEntry(database:SqlDatabase,scope:TalentProductEntryScope,id:string){
 if(scope.branchId||scope.departmentId||!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 const source=(scope.holdingSlug||scope.holdingId)?await ownerFirst(scope,"talent_rd_product_hire_entry",[scope.companyId,id,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.assignmentVersion]):await executeNativeFirst(database,await nativeTalentPlan("talent_rd_product_hire_entry",[scope.companyId,id,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.assignmentVersion]));
 return source?{capability:"recruit.offers" as const,purchasePurpose:"history" as const}:null;
}
/** Candidate preservation is an original Company HR/Legal permission. No
 * contact-bearing Talent workspace or general Legal access is granted here. */
export async function talentCandidatePrivacyProductSourceEntry(database:SqlDatabase,scope:TalentProductEntryScope,id:string){
 if(scope.branchId||scope.departmentId||!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 const permissions=["legal.hold","legal.hold.release","legal.destroy","people.manage"],row=(scope.holdingSlug||scope.holdingId)?await ownerFirst(scope,"talent_rd_product_candidate_privacy",[scope.companyId,id,...permissions.flatMap(()=>[scope.assignmentId,scope.userId,scope.role]),scope.assignmentId,scope.assignmentVersion]):await executeNativeFirst(database,await nativeTalentPlan("talent_rd_product_candidate_privacy",[scope.companyId,id,...permissions.flatMap(()=>[scope.assignmentId,scope.userId,scope.role]),scope.assignmentId,scope.assignmentVersion]));
 return row?{capability:"recruit.candidates" as const,purchasePurpose:"history" as const}:null;
}

/** Server-only read gate for the two existing source pages. The closure retains
 * the captured assignment version; only its minimal purchase result is returned
 * by owner workspaces. It grants no mutation, discovery or general People read. */
export async function beginTalentProductSourceRead(actor:WorkContext,target:TalentProductSourceTarget){
 const database=(await holdingResources(actor.holdingId)).write,version=actor.authority?.assignmentVersion??actor.iam?.queuedAssignmentVersion??(await ownerFirst<{version:number}>(actor,"talent_rd_assignment_version",[actor.assignmentId,actor.userId,actor.companyId,actor.role]))?.version;
 const scope:TalentProductEntryScope={companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,userId:actor.userId,assignmentId:actor.assignmentId,assignmentVersion:version??0,role:actor.role,holdingSlug:actor.holdingSlug,holdingId:actor.holdingId},capability=target.kind==="hire"?"recruit.offers":"recruit.candidates",permission=target.kind==="hire"?"people.manage":["legal.hold","legal.hold.release","legal.destroy","people.manage"].find(value=>hasPermission(actor,value));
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
