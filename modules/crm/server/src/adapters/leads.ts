import { nativeCrmDetail, nativeCrmWorkspace } from './native-crm-workspace-detail';
import { nativeCrmReadAll, nativeCrmReadFirst } from './native-crm-read';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import 'server-only';
import {headers} from 'next/headers';
import {nativeBaseConfiguration,nativeConfiguration,nativeRequest}from "@erpx/platform-runtime-server/public/native-http";

import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {WorkItem} from "@erpx/work-projection-ui/lib/work-item";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";

import type {Row} from '@erpx/commerce-server/public/commerce';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {hasPermission} from "@erpx/platform-contracts/permissions";

import {replayCommand} from "@erpx/workflow-server/public/commands";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";

import {createCRMApplication,type CRMRepository} from "@erpx/crm-server/application/leads";
import {crmLeadSchema,crmLeadChangeSchema,crmOpportunitySchema} from "@erpx/crm-server/domain/leads";
import {requireCRMPurchasedRead} from "@erpx/crm-server/adapters/purchases";
async function records(db:SqlDatabase,a:WorkContext,id?:string){const filtered=await commercePackageEnforcementMode()!=='disabled';return (await nativeCrmReadAll<Row>(filtered?'crm_rd_lead_records_filtered':'crm_rd_lead_records',[a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId,id??null,id??null],db)).results;}
function application(a:WorkContext,provided?:SqlDatabase){let resource:Promise<SqlDatabase>|null=provided?Promise.resolve(provided):null;const database=()=>resource??=holdingResources(a.holdingId).then(x=>x.write);
return createCRMApplication({actorId:a.userId,canApprove:hasPermission(a,'commerce.approve'),clock:{now:()=>Date.now()},authorize:permission=>{requirePermission(a,permission);},async repository(){const write=await database();const repository:CRMRepository={
records:(id)=>records(write,a,id),
async evidence(id){return nativeCrmReadFirst<Row>('crm_rd_lead_opportunity_evidence',[a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId,id],write);},

replay:(key,operation,id,input)=>replayCommand(write,a,key,operation,id,input),commit:async()=>{throw new BusinessRuleError(503,"CRM_COMMAND_NOT_NATIVE","The CRM command is not native yet.");},
};return repository;}});}
// Mounted-route command transport for lead create/change/opportunity: the
// native composition owns session/scope resolution, purchase admission,
// ledger replay and the owner effects in one unit. This client carries the
// current cookie and WorkContext headers (selected workspace slugs, so the
// backend resolves the same branch/department the retained binds used),
// fails closed on missing configuration/authority/cookie and validates the
// receipt before returning it. Mirrors the sibling collaboration-lead client.
const crmCommandUnavailable=():never=>{throw new ApiError(503,'CRM_NATIVE_COMMAND_UNAVAILABLE','The native crm service is unavailable.');};
const crmCommandRecord=(v:unknown):v is Record<string,unknown>=>v!==null&&typeof v==="object"&&!Array.isArray(v);
const crmCommandId=(v:unknown):v is string=>typeof v==="string"&&v.length>0&&new TextEncoder().encode(v).length<=200;
const crmCommandVersion=(v:unknown):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=1;
async function nativeCrmCommandPost<Result>(a:WorkContext,path:string,key:string,body:unknown,validate:(data:Record<string,unknown>)=>Result):Promise<Result>{
 const config=nativeConfiguration(process.env.ERPX_NATIVE_CRM_CONFIG,crmCommandUnavailable);
 const holding=config.holdings.find(h=>h.holdingSlug===a.holdingSlug&&h.holdingId===a.holdingId&&h.companyId===a.companyId);
 if(!holding||!a.authority)return crmCommandUnavailable();
 let cookie:string|null=null;try{cookie=(await headers()).get('cookie');}catch{cookie=null;}
 if(!cookie)throw new ApiError(401,'UNAUTHENTICATED','Sign in to use CRM commands.');
 const sent:Record<string,string>={host:new URL(holding.origin).host,origin:holding.origin,cookie,'content-type':'application/json',accept:'application/json','cache-control':'no-cache','idempotency-key':key,'x-erpx-context-company':a.companyId,'x-erpx-context-holding':a.holdingId,'x-erpx-context-assignment':a.assignmentId,'x-erpx-context-revision':String(a.authority.revision),'x-erpx-context-assignment-version':String(a.authority.assignmentVersion)};
 if(a.scope.kind!=="holding"&&a.scope.branchSlug)sent['x-erpx-workspace-branch']=a.scope.branchSlug;
 if(a.scope.kind==="department")sent['x-erpx-workspace-department']=a.scope.departmentSlug;
 const url=new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}${path}`,config.privateBaseUrl);
 let reply:Response;
 try{reply=await nativeRequest(url,{method:'POST',headers:sent,body:JSON.stringify(body)},config.timeoutMs);}catch{return crmCommandUnavailable();}
 if(reply.status>=400&&reply.status<500){const payload=await reply.json().catch(():unknown=>null);const err=crmCommandRecord(payload)&&crmCommandRecord(payload.error)?payload.error:undefined;throw new ApiError(reply.status,typeof err?.code==="string"&&err.code?err.code:'CRM_NATIVE_COMMAND_FAILED',typeof err?.message==="string"&&err.message?err.message:'The native crm command was rejected.');}
 if(reply.status!==200||reply.headers.get('content-type')?.split(';')[0]?.trim()!=='application/json'){void reply.body?.cancel().catch(()=>undefined);return crmCommandUnavailable();}
 const payload:unknown=await reply.json().catch(():unknown=>null);
 if(!crmCommandRecord(payload)||!crmCommandRecord(payload.data))return crmCommandUnavailable();
 return validate(payload.data);
}

async function translated<Result>(action:()=>Promise<Result>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export function getCRMLead(a:WorkContext,id:string){return translated(async()=>{const db=(await holdingResources(a.holdingId)).write;await requireCRMPurchasedRead(db,a,{kind:'lead',id});return application(a,db).getLead(id);});}
export function crmOpportunityEvidenceRow(a:WorkContext,id:string,provided?:SqlDatabase){return translated(async()=>{const db=provided??(await holdingResources(a.holdingId)).write;await requireCRMPurchasedRead(db,a);const source=await nativeCrmReadFirst<{lead_id:string}>('crm_rd_opportunity_lead',[id],db);if(source)await requireCRMPurchasedRead(db,a,{kind:'lead',id:source.lead_id});return application(a,db).evidence(id);});}
export function crmWorkspace(a:WorkContext){return translated(()=>nativeCrmWorkspace(a));}
export function crmDetail(a:WorkContext,id:string,options:{includeSupport?:boolean}={}){return translated(()=>nativeCrmDetail(a,id,options));}
function createLead(a:WorkContext,raw:unknown,key:string){
 return translated(async()=>{
  const input=crmLeadSchema.parse(raw);
  return nativeCrmCommandPost(a,'/crm/leads',key,input,data=>{
   if(!crmCommandId(data.id)||data.id!==`lead-${key}`||!crmCommandVersion(data.version))return crmCommandUnavailable();
   return {id:data.id,version:data.version};
  });
 });
}
export function createCRMLead(a:WorkContext,raw:unknown,key:string){return createLead(a,raw,key);}
export function changeCRMLead(a:WorkContext,id:string,raw:unknown,key:string){
 return translated(async()=>{
  const input=crmLeadChangeSchema.parse(raw);
  // Qualification stays fail-closed here (separate D1); the mounted change
  // route is not used for it.
  if(input.action==='qualify')throw new BusinessRuleError(503,'CRM_COMMAND_NOT_NATIVE','The CRM command is not native yet.');
  return nativeCrmCommandPost(a,`/crm/leads/${encodeURIComponent(id)}/changes`,key,input,data=>{
   if(!crmCommandId(data.id)||data.id!==id||!crmCommandVersion(data.version)||!(data.opportunityId===null||crmCommandId(data.opportunityId)))return crmCommandUnavailable();
   return {id:data.id,version:data.version,opportunityId:data.opportunityId};
  });
 });
}
export function changeCRMOpportunity(a:WorkContext,id:string,raw:unknown,key:string){
 return translated(async()=>{
  const input=crmOpportunitySchema.parse(raw);
  if(input.action==='win-pms')throw new BusinessRuleError(503,'CRM_COMMAND_NOT_NATIVE','The CRM command is not native yet.');
  return nativeCrmCommandPost(a,`/crm/leads/${encodeURIComponent(id)}/opportunity/changes`,key,input,data=>{
   if(!crmCommandId(data.id)||data.id!==id||!crmCommandVersion(data.version)||!crmCommandVersion(data.leadVersion)||!crmCommandId(data.stage))return crmCommandUnavailable();
   return {id:data.id,version:data.version,leadVersion:data.leadVersion,stage:data.stage};
  });
 });
}
// Native GET crm/work is the sole authority for the combined CRM work queue
// (leads + activities with purchase stages applied owner-side in Rust); the
// former TypeScript merge of lead rows with activity work is retired. Strict
// bare-array validation mirrors the Work Projection native crm/work client;
// the shared nativeRequest transport (explicit registered Host header, no
// proxy environment) mirrors the sibling native bridges, since fetch would
// replace the Host header with the private base authority. Configuration is
// parsed by the shared nativeBaseConfiguration parser.
const crmWorkRecord=(value:unknown):value is Record<string,unknown>=>value!==null&&typeof value==="object"&&!Array.isArray(value);
const crmWorkText=(value:unknown,max=4096):value is string=>typeof value==="string"&&new TextEncoder().encode(value).length<=max;
const crmWorkIdentifier=(value:unknown):value is string=>crmWorkText(value,200)&&value.length>0;
const crmWorkInteger=(value:unknown,min=0):value is number=>typeof value==="number"&&Number.isSafeInteger(value)&&value>=min;
const CRM_WORK_KEYS=["id","type","title","detail","href","status","updatedAt","queue","responsibleQueue","nextAction","dueAt","blocker","relationships"] as const;
function crmWorkItem(value:unknown):value is WorkItem{
 if(!crmWorkRecord(value))return false;
 if(Object.keys(value).some(key=>!(CRM_WORK_KEYS as readonly string[]).includes(key)&&key!=="canAct"&&key!=="actionKind"))return false;
 return CRM_WORK_KEYS.every(key=>Object.hasOwn(value,key))&&
  crmWorkIdentifier(value.id)&&
  (value.type==="crm_lead"||value.type==="crm_activity")&&
  crmWorkText(value.title)&&value.title.length>0&&
  crmWorkText(value.detail,8192)&&
  crmWorkText(value.href)&&value.href.length>0&&
  crmWorkText(value.status,120)&&value.status.length>0&&
  crmWorkInteger(value.updatedAt)&&
  ["todo","waiting","completed"].includes(String(value.queue))&&
  crmWorkText(value.responsibleQueue)&&value.responsibleQueue.length>0&&
  crmWorkText(value.nextAction)&&value.nextAction.length>0&&
  crmWorkInteger(value.dueAt,Number.MIN_SAFE_INTEGER)&&
  (value.blocker===null||crmWorkText(value.blocker))&&
  Array.isArray(value.relationships)&&value.relationships.length<=8&&
  value.relationships.every(relationship=>["requested","assigned","approval","team"].includes(String(relationship)))&&
  (value.canAct===undefined||typeof value.canAct==="boolean")&&
  (value.actionKind===undefined||["work","approval","override"].includes(String(value.actionKind)));
}
function crmWorkItems(value:unknown):WorkItem[]{
 if(!Array.isArray(value)||value.length>5000||!value.every(crmWorkItem))throw new ApiError(503,"NATIVE_CRM_WORK_RESPONSE_INVALID","The native CRM work reply is invalid.");
 return value;
}
async function crmWorkIncomingHeaders(){try{return await headers();}catch{return null;}}
async function nativeCrmWork(a:WorkContext):Promise<WorkItem[]>{
 const rawConfig=process.env.ERPX_NATIVE_CRM_WORK_CONFIG;
 if(rawConfig===undefined)throw new ApiError(503,"NATIVE_CRM_WORK_UNAVAILABLE","The native CRM work service is unavailable.");
 const config=nativeBaseConfiguration(rawConfig,()=>{throw new ApiError(503,"NATIVE_CRM_WORK_CONFIGURATION_INVALID","CRM work transport is misconfigured.");});
 if(!a.holdingSlug)throw new ApiError(503,"NATIVE_CRM_WORK_UNAVAILABLE","The native CRM work service is unavailable.");
 const incoming=(await crmWorkIncomingHeaders())??new Headers();
 const host=incoming.get("host");
 if(!host)throw new ApiError(503,"NATIVE_CRM_WORK_UNAVAILABLE","The native CRM work service is unavailable.");
 const sent=new Headers({host,accept:"application/json","cache-control":"no-cache"});
 const cookie=incoming.get("cookie");
 if(cookie)sent.set("cookie",cookie);
 sent.set("x-erpx-context-company",a.companyId);
 sent.set("x-erpx-context-assignment",a.assignmentId);
 if(a.authority){sent.set("x-erpx-context-revision",String(a.authority.revision));sent.set("x-erpx-context-assignment-version",String(a.authority.assignmentVersion));}
 if(a.scope.kind!=="holding"&&a.scope.branchSlug)sent.set("x-erpx-workspace-branch",a.scope.branchSlug);
 if(a.scope.kind==="department")sent.set("x-erpx-workspace-department",a.scope.departmentSlug);
 let status=502;let text="";
 try{
  const reply=await nativeRequest(new URL(`/api/v1/holdings/${encodeURIComponent(a.holdingSlug)}/crm/work`,config.privateBaseUrl),{headers:Object.fromEntries(sent)},config.timeoutMs);
  status=reply.status;
  if(reply.body){
   const reader=reply.body.getReader();const chunks:Buffer[]=[];let bytes=0;
   for(;;){const next=await reader.read();if(next.done)break;bytes+=next.value.byteLength;if(bytes>2*1024*1024){await reader.cancel();throw new Error("CRM work reply too large.");}chunks.push(Buffer.from(next.value));}
   reader.releaseLock();text=Buffer.concat(chunks).toString('utf8');
  }
 }catch{throw new ApiError(503,"NATIVE_CRM_WORK_UNAVAILABLE","The native CRM work service is unavailable.");}
 let payload:unknown=null;
 try{payload=JSON.parse(text) as unknown;}catch{if(status===200)throw new ApiError(503,"NATIVE_CRM_WORK_RESPONSE_INVALID","The native CRM work reply is invalid.");}
 if(status!==200){const error=crmWorkRecord(payload)&&crmWorkRecord(payload.error)?payload.error:undefined;throw new ApiError(status,typeof error?.code==="string"&&error.code?error.code:"NATIVE_CRM_WORK_FAILED",typeof error?.message==="string"&&error.message?error.message:"The CRM work request failed.");}
 return crmWorkItems(payload);
}
export function crmWork(a:WorkContext){return translated(async()=>{if(!hasPermission(a,'commerce.read'))return [];return nativeCrmWork(a);});}

/** Lead create for a caller-owned handoff. The mounted route commits the
 * lead unit in its own transaction; it cannot join the caller's HTTP-bound
 * transaction (the prior per-statement native calls likewise executed
 * outside it). Signature unchanged for the Marketing handoff port. */
export function createCRMLeadInTransaction(_db:SqlDatabase,a:WorkContext,raw:unknown,key:string){return createLead(a,raw,key);}
