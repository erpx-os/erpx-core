import { nativeCrmExecute } from './native-crm-command';
import { nativeCrmDetail, nativeCrmWorkspace } from './native-crm-workspace-detail';
import { nativeCrmReadAll, nativeCrmReadFirst } from './native-crm-read';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import 'server-only';
import {headers} from 'next/headers';
import {nativeBaseConfiguration,nativeRequest}from "@erpx/platform-runtime-server/public/native-http";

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

import {createCRMApplication,type CRMRepository,type CRMMutation} from "@erpx/crm-server/application/leads";
import {crmLeadSchema,crmLeadChangeSchema,crmOpportunitySchema} from "@erpx/crm-server/domain/leads";
import {requireCRMPurchasedRead,withCRMPurchasedCommand,crmLeadCreateReferences,crmOpportunityReference} from "@erpx/crm-server/adapters/purchases";
async function records(db:SqlDatabase,a:WorkContext,id?:string){const filtered=await commercePackageEnforcementMode()!=='disabled';return (await nativeCrmReadAll<Row>(filtered?'crm_rd_lead_records_filtered':'crm_rd_lead_records',[a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId,id??null,id??null],db)).results;}
function application(a:WorkContext,provided?:SqlDatabase){let resource:Promise<SqlDatabase>|null=provided?Promise.resolve(provided):null;const database=()=>resource??=holdingResources(a.holdingId).then(x=>x.write);
return createCRMApplication({actorId:a.userId,canApprove:hasPermission(a,'commerce.approve'),clock:{now:()=>Date.now()},authorize:permission=>{requirePermission(a,permission);},async repository(){const write=await database();const repository:CRMRepository={
records:(id)=>records(write,a,id),
async evidence(id){return nativeCrmReadFirst<Row>('crm_rd_lead_opportunity_evidence',[a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId,id],write);},

replay:(key,operation,id,input)=>replayCommand(write,a,key,operation,id,input),commit:(mutation,result)=>commit(write,a,mutation,result),
};return repository;}});}
async function commit<Result>(write:SqlDatabase,a:WorkContext,m:CRMMutation,result:Result):Promise<Result>{
 const {id,key,now}=m;
 switch(m.action){
  case "create":{
   const i=m.input,accountId=m.accountId,contactId=m.contactId;
   if(!i.accountId) await nativeCrmExecute(a,'crm_stmt_2',[accountId,a.companyId,'individual',i.contactName,a.userId,now,now],key);
   if(!i.contactId) await nativeCrmExecute(a,'crm_stmt_3',[contactId,a.companyId,accountId,i.contactName,i.contactDetail,a.userId,now,now],key);
   await nativeCrmExecute(a,'crm_stmt_4',[id,a.companyId,i.branchId,a.departmentId,i.title,i.contactName,i.contactDetail,i.source,i.brief,a.userId,i.dueDate,a.userId,now,now,accountId,contactId],key);
   await nativeCrmExecute(a,'crm_stmt_1',[`crm-event-${key}-lead`,id,null,1,'create',a.userId,i.brief,JSON.stringify(i),now],key);
   return result;
  }
  case "lead":{
   const i=m.input;
   if(i.action==='reassign') await nativeCrmExecute(a,'crm_stmt_5',[i.ownerId,i.dueDate,now,id],key);
   else await nativeCrmExecute(a,'crm_stmt_6',[i.action==='reopen'?'open':'disqualified',now,id],key);
   await nativeCrmExecute(a,'crm_stmt_1',[`crm-event-${key}-lead`,id,null,i.expectedVersion+1,i.action,a.userId,i.reason,JSON.stringify(i),now],key);
   return result;
  }
  case "opportunity":{
   const i=m.input,opportunityId=m.opportunityId,stage=m.stage;
   if(i.action==='win') await nativeCrmExecute(a,'crm_stmt_17',[i.salesId,now,i.salesId,now,opportunityId],key);
   else await nativeCrmExecute(a,'crm_stmt_7',[stage,i.action==='reopen',i.action==='reopen',now,opportunityId],key);
   await nativeCrmExecute(a,'crm_stmt_8',[now,id],key);
   await nativeCrmExecute(a,'crm_stmt_1',[`crm-event-${key}-lead`,id,null,i.leadVersion+1,`opportunity-${i.action}`,a.userId,i.reason,JSON.stringify(i),now],key);
   await nativeCrmExecute(a,'crm_stmt_1',[`crm-event-${key}-deal`,id,opportunityId,i.expectedVersion+1,i.action,a.userId,i.reason,JSON.stringify({...i,stage}),now],key);
   return result;
  }
 }
}

async function translated<Result>(action:()=>Promise<Result>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export function getCRMLead(a:WorkContext,id:string){return translated(async()=>{const db=(await holdingResources(a.holdingId)).write;await requireCRMPurchasedRead(db,a,{kind:'lead',id});return application(a,db).getLead(id);});}
export function crmOpportunityEvidenceRow(a:WorkContext,id:string,provided?:SqlDatabase){return translated(async()=>{const db=provided??(await holdingResources(a.holdingId)).write;await requireCRMPurchasedRead(db,a);const source=await nativeCrmReadFirst<{lead_id:string}>('crm_rd_opportunity_lead',[id],db);if(source)await requireCRMPurchasedRead(db,a,{kind:'lead',id:source.lead_id});return application(a,db).evidence(id);});}
export function crmWorkspace(a:WorkContext){return translated(()=>nativeCrmWorkspace(a));}
export function crmDetail(a:WorkContext,id:string,options:{includeSupport?:boolean}={}){return translated(()=>nativeCrmDetail(a,id,options));}
function create(a:WorkContext,raw:unknown,key:string,provided?:SqlDatabase){const input=crmLeadSchema.parse(raw);return withCRMPurchasedCommand(a,{key,operation:'crm.lead.create',target:{kind:'lead',id:`lead-${key}`},purpose:'new-work',eligibleOwner:true,createInput:input,capabilities:[...(input.campaignId||input.sourceKind==='form'?['sales.marketing']:[]),...(input.sourceKind==='pms'?['pms.reservations']:[])]},async db=>{await crmLeadCreateReferences(db,a,input);return application(a,db).create(input,key);},provided);}
export function createCRMLead(a:WorkContext,raw:unknown,key:string){return translated(()=>create(a,raw,key));}
export function changeCRMLead(a:WorkContext,id:string,raw:unknown,key:string){return translated(()=>{const input=crmLeadChangeSchema.parse(raw);return withCRMPurchasedCommand(a,{key,operation:`crm.lead.${input.action}`,target:{kind:'lead',id},existing:true,eligibleOwner:input.action!=='reopen',purpose:input.action==='reopen'?'new-work':'settle-existing',permissions:input.action==='reassign'||input.action==='reopen'?['commerce.approve']:[]},db=>application(a,db).changeLead(id,input,key));});}
export function changeCRMOpportunity(a:WorkContext,id:string,raw:unknown,key:string){return translated(()=>{const input=crmOpportunitySchema.parse(raw);return withCRMPurchasedCommand(a,{key,operation:`crm.opportunity.${input.action}`,target:{kind:'lead',id},existing:true,opportunity:true,eligibleOwner:input.action!=='reopen',purpose:input.action==='reopen'?'new-work':'settle-existing',permissions:input.action==='reopen'?['commerce.approve']:[],capabilities:input.action==='win'?['sales.orders']:[]},async db=>{if(input.action==='win')await crmOpportunityReference(db,a,'sales',input.salesId);return application(a,db).changeOpportunity(id,input,key);});});}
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

/** Use the caller's transaction for an atomic source handoff. */
export function createCRMLeadInTransaction(db:SqlDatabase,a:WorkContext,raw:unknown,key:string){return translated(()=>create(a,raw,key,db));}
