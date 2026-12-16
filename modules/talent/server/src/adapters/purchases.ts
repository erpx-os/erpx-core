import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import {randomUUID} from "node:crypto";
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {executeNativeFirst,nativeStatement} from "@erpx/platform-runtime-server/public/native-plan";
import {nativeRequest} from "@erpx/platform-runtime-server/public/native-http";
import {nativeTalentGuard,nativeTalentPlan} from "./native-talent-read";
import {talentHirePeopleSourceReadLocks} from "@erpx/people-payroll-server/public/hire-purchase-sources";
import {companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-boundary-client";
type TalentTarget={kind:"requisition"|"candidate"|"application"|"proposal"|"offer"|"handoff";id:string};
const authorityKinds:Readonly<Record<string,string>>={"records.read":"talent_rd_scope_records_read","records.review":"talent_rd_scope_records_review","records.write":"talent_rd_scope_records_write","talent.documents.read":"talent_rd_scope_talent_documents_read","talent.documents.manage":"talent_rd_scope_talent_documents_manage","people.manage":"talent_rd_scope_people_manage","legal.hold":"talent_rd_scope_legal_hold","legal.hold.release":"talent_rd_scope_legal_hold_release","legal.destroy":"talent_rd_scope_legal_destroy"};
// All owner-source images (candidate, requisition, application, proposal,
// offer, handoff) are now planned by the native owner read port
// (RD_*_SOURCE_IMAGE[_FILE] kinds in native_talent_read_sql.rs); the bind
// tuple below is the exact non-candidate registry bind order.
const ownerImageKind=(target:TalentTarget,file:boolean)=>`talent_rd_${target.kind}_source_image${file?"_file":""}`;
type HoldingTarget=Readonly<{origin:string;holdingSlug:string;holdingId:string}>;
const reservedPorts=new Set([3000,3001,3100,3101,3103,5432,5433,5435,8080]);
const ownerUnavailable=():never=>{throw new ApiError(503,"NATIVE_TALENT_READ_UNAVAILABLE","The native Talent read service is unavailable.");};
const isRecord=(value:unknown):value is Record<string,unknown>=>value!==null&&typeof value==="object"&&!Array.isArray(value);
/** Strict private-base configuration for the mounted Talent owner-read
 * route, matched to the actor holding exactly as the metric gate does:
 * loopback HTTP base on an unreserved port, bounded timeout, distinct
 * https Holding origins, and the actor slug+id present. */
function ownerCfg(actor:WorkContext){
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
 const holding=holdings.find(item=>item.holdingSlug===actor.holdingSlug&&item.holdingId===actor.holdingId);
 if(!holding)return ownerUnavailable();
 const host=new URL(holding.origin).host;
 if(!host)return ownerUnavailable();
 return {base:base.origin,timeout:value.timeoutMs,holding,host};
}
/** One allow-listed W1 read executed by the mounted owner-read route on
 * one owner unit; returns the first row or null. Every failure keeps the
 * retired plan transport's exact fail-closed mapping (503
 * NATIVE_TALENT_READ_UNAVAILABLE): no fallback and no forwarded owner
 * code, so adopted reads surface identical errors as planned reads did. */
async function ownerFirst<T>(actor:WorkContext,kind:string,values:readonly unknown[]):Promise<T|null>{
 const {base,timeout,holding,host}=ownerCfg(actor);
 let response:Response;
 try{response=await nativeRequest(new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/talent/owner-read`,base),{method:"POST",headers:{host,origin:holding.origin,"content-type":"application/json",accept:"application/json","cache-control":"no-cache","idempotency-key":randomUUID(),"x-erpx-context-company":holding.holdingId},body:JSON.stringify({kind,values})},timeout);}catch{return ownerUnavailable();}
 if(response.status!==200){void response.body?.cancel().catch(()=>undefined);return ownerUnavailable();}
 const payload=await response.json().catch(():unknown=>null);
 const rows=isRecord(payload)?(payload as {data?:{rows?:unknown}}).data?.rows:undefined;
 if(!Array.isArray(rows)||!rows.every(isRecord))return ownerUnavailable();
 return (rows[0] as T|undefined)??null;
}
export async function talentOwnerSourceImage(database:SqlDatabase,actor:WorkContext,target:TalentTarget,file=false){
 const kind=ownerImageKind(target,file);
 const values=target.kind==="candidate"?[target.id,actor.companyId]:[target.id,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId];
 // The two W1 allow-listed file witnesses (candidate, offer) execute on
 // the mounted owner-read route; every other image stays a caller-unit
 // planned read observing the caller's snapshot, exactly as retired.
 if(file&&(target.kind==="candidate"||target.kind==="offer")){
  const row=await ownerFirst<{image:string}>(actor,kind,values);
  return row?.image??null;
 }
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
 for(const permission of permissions){const kind=authorityKinds[permission];if(!kind)throw new ApiError(422,"TALENT_AUTHORITY_PERMISSION_REQUIRED","Review the Recruitment authority permission.");const allowed=await ownerFirst<{allowed:boolean}>(actor,kind,[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId]);if(!allowed?.allowed)throw new ApiError(403,"TALENT_ACCESS_CHANGED","Choose a current authorized Recruitment work role.");}
 await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),await nativeClearCommandAssertions(database, actor.companyId, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
}
// talentPurchaseControls retired: page preflights read fresh controls
// from the native workspace payload (composition Workspace command);
// no TypeScript controls resolution remains.
// Dead purchased-command wrappers retired (R8W165): withTalentPurchasedRead,
// withTalentPurchasedCommand/withTalentHirePurchasedCommand and the sync
// hire pay-group lease had zero prod consumers. The retained helpers
// above serve the attachment-purchase and product-entry consumers;
// they retire when those callers cut over to the native owner port.
