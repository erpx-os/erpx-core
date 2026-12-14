import { nativeCrmReadAll } from './native-crm-read';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import 'server-only';
import { headers } from 'next/headers';
import { nativeConfiguration, nativeRequest } from '@erpx/platform-runtime-server/public/native-http';

import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {Row} from '@erpx/commerce-server/public/commerce';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {hasPermission} from "@erpx/identity-access-ui/lib/permissions";

import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {createCRMIdentityApplication,type CRMIdentityPorts} from "@erpx/crm-server/application/identities";
import {crmIdentityCommand} from "@erpx/crm-server/domain/identities";
import {requireCRMPurchasedRead,crmReferenceHistory,crmReferencePurchaseControls} from "@erpx/crm-server/adapters/purchases";
/** The package-enforcement mode selects the fixed filtered or unfiltered
 * identity read; the SQL itself is planned by the native CRM owner. */
function application(a:WorkContext,provided?:SqlDatabase){let resource:Promise<SqlDatabase>|null=provided?Promise.resolve(provided):null;const database=()=>resource??=holdingResources(a.holdingId).then(x=>x.write);
const ports:CRMIdentityPorts={canGuestReview:hasPermission(a,'commerce.approve')&&hasPermission(a,'pms.read'),canReview:hasPermission(a,'commerce.approve'),canCreate:hasPermission(a,'commerce.sales'),clock:{now:()=>Date.now()},authorize:permission=>{requirePermission(a,permission);},
replay:async(key,operation,id,input)=>replayCommand(await database(),a,key,operation,id,input),
async identities(){const write=await database(),filtered=await commercePackageEnforcementMode()!=='disabled'; const [accounts,contacts,customers]=await Promise.all([
  nativeCrmReadAll<Row>(filtered?'crm_rd_identity_accounts_filtered':'crm_rd_identity_accounts',[a.companyId,a.branchId,a.userId,a.branchId,a.departmentId,a.departmentId],write),
  nativeCrmReadAll<Row>(filtered?'crm_rd_identity_contacts_filtered':'crm_rd_identity_contacts',[a.companyId,a.branchId,a.userId,a.branchId,a.departmentId,a.departmentId],write),
  nativeCrmReadAll<Row>('crm_rd_active_customer_parties',[a.companyId],write)
 ]);
 const guestLinks=hasPermission(a,'pms.read')&&await crmReferenceHistory(write,a,'pms.reservations')?(await nativeCrmReadAll<Row>(filtered?'crm_rd_identity_guest_links_filtered':'crm_rd_identity_guest_links',[a.companyId,a.branchId,a.branchId,a.branchId,a.userId,a.branchId,a.departmentId,a.departmentId],write)).results:[];
 return {accounts:accounts.results,contacts:contacts.results,customers:customers.results,guestLinks};},
commit:async()=>{throw new BusinessRuleError(503,"CRM_COMMAND_NOT_NATIVE","The CRM command is not native yet.");},
};return createCRMIdentityApplication(ports);}
// Mounted-route command transport for identity changes: the native
// composition owns session/scope resolution, purchase admission, ledger
// replay and the owner effects in one unit. Mirrors the leads route client:
// current cookie and WorkContext headers, fail-closed guards, strict
// receipt validation.
const crmCommandUnavailable=():never=>{throw new ApiError(503,'CRM_NATIVE_COMMAND_UNAVAILABLE','The native crm service is unavailable.');};
const crmCommandRecord=(v:unknown):v is Record<string,unknown>=>v!==null&&typeof v==="object"&&!Array.isArray(v);
const crmCommandId=(v:unknown):v is string=>typeof v==="string"&&v.length>0&&new TextEncoder().encode(v).length<=200;
const crmCommandVersion=(v:unknown):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=1;
async function nativeCrmIdentityPost(a:WorkContext,key:string,body:unknown,expectedId:string):Promise<{id:string;version:number}>{
 const config=nativeConfiguration(process.env.ERPX_NATIVE_CRM_CONFIG,crmCommandUnavailable);
 const holding=config.holdings.find(h=>h.holdingSlug===a.holdingSlug&&h.holdingId===a.holdingId&&h.companyId===a.companyId);
 if(!holding||!a.authority)return crmCommandUnavailable();
 let cookie:string|null=null;try{cookie=(await headers()).get('cookie');}catch{cookie=null;}
 if(!cookie)throw new ApiError(401,'UNAUTHENTICATED','Sign in to use CRM commands.');
 const sent:Record<string,string>={host:new URL(holding.origin).host,origin:holding.origin,cookie,'content-type':'application/json',accept:'application/json','cache-control':'no-cache','idempotency-key':key,'x-erpx-context-company':a.companyId,'x-erpx-context-holding':a.holdingId,'x-erpx-context-assignment':a.assignmentId,'x-erpx-context-revision':String(a.authority.revision),'x-erpx-context-assignment-version':String(a.authority.assignmentVersion)};
 if(a.scope.kind!=="holding"&&a.scope.branchSlug)sent['x-erpx-workspace-branch']=a.scope.branchSlug;
 if(a.scope.kind==="department")sent['x-erpx-workspace-department']=a.scope.departmentSlug;
 const url=new URL(`/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/crm/identity/changes`,config.privateBaseUrl);
 let reply:Response;
 try{reply=await nativeRequest(url,{method:'POST',headers:sent,body:JSON.stringify(body)},config.timeoutMs);}catch{return crmCommandUnavailable();}
 if(reply.status>=400&&reply.status<500){const payload=await reply.json().catch(():unknown=>null);const err=crmCommandRecord(payload)&&crmCommandRecord(payload.error)?payload.error:undefined;throw new ApiError(reply.status,typeof err?.code==="string"&&err.code?err.code:'CRM_NATIVE_COMMAND_FAILED',typeof err?.message==="string"&&err.message?err.message:'The native crm command was rejected.');}
 if(reply.status!==200||reply.headers.get('content-type')?.split(';')[0]?.trim()!=='application/json'){void reply.body?.cancel().catch(()=>undefined);return crmCommandUnavailable();}
 const payload:unknown=await reply.json().catch(():unknown=>null);
 if(!crmCommandRecord(payload)||!crmCommandRecord(payload.data))return crmCommandUnavailable();
 const data=payload.data;
 if(!crmCommandId(data.id)||data.id!==expectedId||!crmCommandVersion(data.version))return crmCommandUnavailable();
 return {id:data.id,version:data.version};
}

async function translated<Result>(action:()=>Promise<Result>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export function crmIdentities(a:WorkContext){return translated(async()=>{const db=(await holdingResources(a.holdingId)).write,purchase=await requireCRMPurchasedRead(db,a),view=await application(a,db).workspace(),hotel=await crmReferenceHistory(db,a,'pms.reservations');return {...view,canGuestReview:view.canGuestReview&&hotel,...(purchase?{purchase,referencePurchases:await crmReferencePurchaseControls(db,a)}: {})};});}
export function changeCRMIdentity(a:WorkContext,raw:unknown,key:string){return translated(async()=>{const input=crmIdentityCommand.parse(raw),expectedId=input.action==='create-account'?`account-${key}`:input.action==='create-contact'?`contact-${key}`:input.action==='link-finance'?input.accountId:input.action==='guest-sharing'?input.linkId:input.contactId;return nativeCrmIdentityPost(a,key,input,expectedId);});}
