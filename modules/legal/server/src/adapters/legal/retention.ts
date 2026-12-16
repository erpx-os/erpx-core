import {recordLegalRetentionExecution} from "@erpx/legal-server/adapters/retention-execution";
import {legalPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {withLegalPurchasedCommand,requireLegalItemPurchasedRead,legalPurchaseControls,inLegacyLegalOperationsUnit} from '@erpx/legal-server/adapters/purchases';
import "server-only";
import {samePerson} from "@erpx/platform-contracts/iam";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeLegalCommandCommit} from "../native-legal-command";
import {access,guards,lock} from "@erpx/legal-server/adapters/legal/access";
import {execFile} from "node:child_process";
import {isAbsolute} from "node:path";
import {promisify} from "node:util";
import {runtimeResourcePath} from "@erpx/platform-runtime-server/public/runtime/resources";
import {createLegalRetentionApplication,type LegalDestructionManifest} from "@erpx/legal-server/application/retention";
import type {LegalWrite} from "@erpx/legal-server/application/service";
import {legalRetention} from '@erpx/collaboration-server/public/native/native-legal-retention';
import {nativeLegalAuxiliaryRead} from '../native-legal-auxiliary';
import {nativeLegalGuard,nativeLegalReadFirst} from '../native-legal-read';
/** Exact projection of the native `retention` auxiliary read; the transport accepts
 * every authoritative field and no SQL text remains in TypeScript. */
type LegalRetentionRead={policies:Record<string,unknown>[];assignment:(Record<string,unknown>&{id:string})|null;requests:(Record<string,unknown>&{id:string})[];};
const execDispatch=promisify(execFile);
/** Native `legal-destruction-dispatch` read (`legal_rd_destruction_manifest`, excluded from planned read kinds): the Rust serializable unit owns the composite manifest; this bridge parses only its bounded JSON reply. No TypeScript SQL fallback. Mirrors the `pdf-validation` execFile precedent. */
async function legalDestructionManifestRead(company:string,item:string):Promise<LegalDestructionManifest>{
 if(!company||company.length>200||!item||item.length>200)throw new Error("LEGAL_DESTRUCTION_MANIFEST_INVALID");
 const bin=process.env.ERPX_LEGAL_DESTRUCTION_DISPATCH_BIN??runtimeResourcePath("bin/erpx-server"),config=process.env.ERPX_LEGAL_DESTRUCTION_RUNTIME_CONFIG;
 if(!isAbsolute(bin)||!config||!isAbsolute(config))throw new Error("LEGAL_DESTRUCTION_DISPATCH_UNAVAILABLE");
 let stdout:string;
 try{({stdout}=await execDispatch(bin,["legal-destruction-dispatch","--once","--runtime-config",config,"--kind","legal_rd_destruction_manifest","--company",company,"--item",item,"--destruction","","--keys",""],{timeout:30000,maxBuffer:4*1024*1024}));}
 catch(error){const code=String((error as {stderr?:unknown})?.stderr??"").trim().split(/\s+/).pop();throw new Error(code&&/^[A-Z][A-Z0-9_]+$/.test(code)?code:"LEGAL_DESTRUCTION_DISPATCH_FAILED");}
 let value:{holdings?:{result?:{result?:unknown}}[]};
 try{value=JSON.parse(stdout);}catch{throw new Error("LEGAL_DESTRUCTION_DISPATCH_FAILED");}
 const result=value.holdings?.[0]?.result?.result;
 if(!result||typeof result!=="object"||Array.isArray(result))throw new Error("LEGAL_DESTRUCTION_DISPATCH_FAILED");
 return result as LegalDestructionManifest;
}
function application(db:SqlDatabase,a:WorkContext,view?:LegalRetentionRead){const nativeWrites=new WeakMap<LegalWrite,SqlStatement>();const nativeRet=legalRetention(db,a.companyId,a.userId);const stage=(statement:SqlStatement):LegalWrite=>{const write:LegalWrite={owner:"legal"};nativeWrites.set(write,statement);return write;};return createLegalRetentionApplication({actor:a,access:(id,p)=>access(db,a,id,p),require:p=>requirePermission(a,p),samePerson:id=>samePerson(a,id),manifest:(id,company)=>legalDestructionManifestRead(company,id),clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},error:(status,code,message)=>new ApiError(status,code,message),repository:{
policies:async()=>({results:view?.policies??[]}),
assignment:async()=>view?.assignment??null,
requests:async()=>({results:view?.requests??[]}),
async createPolicy(facts){return stage(await nativeRet.createPolicy(facts));},
policy:(facts:{policyId:string | undefined;companyId:string;})=>nativeLegalReadFirst<{
          id: string;
          created_by: string;
          state: string;
          version: number;
        }>('legal_rd_retention_policy',[facts.policyId??null,facts.companyId],db),
async decidePolicy(facts){return stage(await nativeRet.decidePolicy(facts));},
approvedPolicy:(facts:{policyId:string | undefined;companyId:string;})=>nativeLegalReadFirst<{ id: string; days: number; version: number }>('legal_rd_retention_policy_approved',[facts.policyId??null,facts.companyId],db),
async assignRetention(facts){return stage(await nativeRet.assignRetention(facts));},
eligibleAssignment:(facts:{id:string;now:number;})=>nativeLegalReadFirst<{ policy_id: string; policy_version: number }>('legal_rd_retention_assignment_eligible',[facts.id,facts.now],db),
async requestDestruction(facts){return stage(await nativeRet.requestDestruction(facts));},
destruction:(facts:{requestId:string | undefined;id:string;})=>nativeLegalReadFirst<{
        id: string;
        state: string;
        requested_by: string;
        approved_by: string | null;
      }>('legal_rd_retention_destruction',[facts.requestId??null,facts.id],db),
async changeDestruction(facts){return stage(await nativeRet.changeDestruction(facts));},
async advanceRecord(facts){return stage(await nativeRet.advanceRecord({now:facts.now,itemId:facts.id}));},
requireRetentionPolicyVersion:(key,values)=>stage(nativeLegalGuard('legal_guard_retention_policy_version',key,"retention-policy-version",values,db)),
requireRetentionNoHold:(key,values)=>stage(nativeLegalGuard('legal_guard_retention_no_hold',key,"retention-no-hold",values,db)),
guardChanges:(id,version,key,edit,allowFrozen)=>guards(db,a,id,version,key,edit,allowFrozen).map(stage),companyLock:()=>stage(lock(db,a.companyId)),event:async(id,action,note,version,identifier,now)=>stage(await nativeRet.event({id,action,note,version,identifier,now})),replay:(key,operation,id,input)=>replayCommand(db,a,key,operation,id,input),commit:async(key,operation,input,id,version,result,writes)=>{const receipt=await nativeLegalCommandCommit(db,a,key,operation,input,id,version,result,writes.map(write=>{const statement=nativeWrites.get(write);if(!statement)throw new Error("LEGAL_RETENTION_REPOSITORY_MISMATCH");return statement;}));await recordLegalRetentionExecution(db,a,key,operation,input);return receipt;},
}});}
export async function retentionView(db:SqlDatabase,a:WorkContext,id?:string){requirePermission(a,"legal.read");if(await legalPackageEnforcementMode()!=="disabled"){if(id)await requireLegalItemPurchasedRead(db,a,await access(db,a,id),["legal.obligations"]);else if((await legalPurchaseControls(db,a))?.["legal.obligations"]?.history===false)throw new ApiError(403,"PACKAGE_REQUIRED","Legal obligations history is required.");}const view=await nativeLegalAuxiliaryRead<LegalRetentionRead>(a,'retention',id);return application(db,a,view).retentionView(id);}
export async function retentionCommand(db:SqlDatabase,a:WorkContext,raw:unknown,key:string){
 if(await legalPackageEnforcementMode()==='disabled')return inLegacyLegalOperationsUnit(db,a.companyId,tx=>application(tx,a).retentionCommand(raw,key));
 const input=(raw&&typeof raw==='object'?raw:{}) as Record<string,unknown>,policy=['retention.policy','retention.approve-policy','retention.retire-policy'].includes(String(input.action));return withLegalPurchasedCommand(db,a,{key,id:policy?undefined:typeof input.id==='string'?input.id:undefined,operation:String(input.action),purpose:input.action==='retention.policy'?'new-work':'history',permission:policy?'legal.manage':'legal.destroy',additional:['legal.obligations'],ownerSource:policy?{table:'legal_retention_policies',id:input.action==='retention.policy'?key:String(input.policyId)}:undefined},tx=>application(tx,a).retentionCommand(raw,key));
}
