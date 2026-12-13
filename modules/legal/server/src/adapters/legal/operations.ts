import {inLegalOwnerUnit,inLegacyLegalOperationsUnit,legalReadScope,withLegalPurchasedCommand,requireLegalItemPurchasedRead} from '@erpx/legal-server/adapters/purchases';
import {legalPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {scheduledFeaturePredicate} from "@erpx/pms-server/public/feature-availability";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeLegalCommandCommit} from "../native-legal-command";
import {access,guards,visibility,tables} from "@erpx/legal-server/adapters/legal/access";
import {legalCommand,hash} from "@erpx/legal-server/adapters/legal/service";
import {executedCopies} from "@erpx/legal-server/adapters/legal/executed-copies";
import {previewLegalImport} from "@erpx/legal-server/domain/operations";
import type {LegalItem} from "@erpx/legal-server/domain/model";
import type {LegalWrite} from "@erpx/legal-server/application/service";
import {createLegalOperationsApplication,type LegalOperationUnit,type LegalOperationsRepository} from "@erpx/legal-server/application/operations";
import { legalOperations } from '@erpx/collaboration-server/public/native/native-legal-operations';
import {nativeLegalAuxiliaryRead} from '../native-legal-auxiliary';
import {nativeLegalReadAll,nativeLegalReadFirst} from '../native-legal-read';
/** Exact projection of the native `views` auxiliary read; no view SQL remains in TypeScript. */
type LegalSavedViewsView={name:string;query:unknown}[];
function unit(db:SqlDatabase,a:WorkContext,views?:LegalSavedViewsView):LegalOperationUnit{const nativeOps=legalOperations(db,a.companyId,a.userId);let observation:ReturnType<typeof legalReadScope>|undefined;const purchase=()=>observation??=legalReadScope(db,a);const v=visibility(a),writes=new WeakMap<LegalWrite,SqlStatement>();function stage(statement:SqlStatement):LegalWrite{const write:LegalWrite={owner:"legal"};writes.set(write,statement);return write;}function resolve(write:LegalWrite){const statement=writes.get(write);if(!statement)throw new Error("LEGAL_OPERATIONS_REPOSITORY_MISMATCH");return statement;}
return {
/** Register-rows fragment census (retire.legal.remaining-misc-sites): 12 fact tables x 2 visibility x (open + enf/mgr x prod/built/eng scheduled) = 168 caller shapes planned by the two OPS fragment templates; unmatched shapes fail closed (500) below. */
registerRows:async(kind)=>{const purchaseScope=await purchase(),scheduled=scheduledFeaturePredicate('i.company_id','legal'),mgr=!a.branchId&&!a.departmentId&&hasPermission(a,'legal.manage');if(purchaseScope.where==='TRUE')return nativeLegalReadAll<LegalItem>('legal_rd_ops_register_rows_open',[...v.values,kind,tables[kind],v.sql],db);const tail=mgr?`(${scheduled} OR i.kind IN ('rule','template'))`:`AND ${scheduled}`;if(!purchaseScope.where.endsWith(tail))throw new ApiError(500,'NATIVE_LEGAL_READ_PLAN_INVALID','The native Legal read plan was invalid.');return nativeLegalReadAll<LegalItem>('legal_rd_ops_register_rows_enf',[...v.values,kind,tables[kind],v.sql,mgr?'mgr':'enf',scheduled],db);},
async exportRead(facts){return stage(await nativeOps.accessEvent({identifier:facts.identifier,id:facts.id,actorId:facts.actorId,action:facts.fact4,now:facts.now}));},
savedViews:async()=>({results:views??[]}),
async saveView(facts){return stage(await nativeOps.saveView({companyId:facts.companyId,actorId:facts.actorId,name:facts.name,queryJson:facts.fact3}));},
async derivedLink(facts){return nativeOps.derivedLink({id:facts.id,id2:facts.id2});},
envelopes:(facts:{id:string;})=>nativeLegalReadAll('legal_rd_ops_envelopes',[facts.id],db),
documents:(facts:{id:string;})=>nativeLegalReadAll('legal_rd_ops_documents',[facts.id],db),
events:(facts:{id:string;})=>nativeLegalReadAll('legal_rd_ops_events',[facts.id],db),
accesses:(facts:{id:string;})=>nativeLegalReadAll('legal_rd_ops_accesses',[facts.id],db),
async evidenceRead(facts){return (await nativeOps.accessEvent({identifier:facts.identifier,id:facts.id,actorId:facts.actorId,action:facts.fact4,now:facts.now})).run();},
featureHistory:(facts:{id:string;})=>nativeLegalReadAll('legal_rd_ops_feature_history',[facts.id],db),
retention:(facts:{id:string;})=>nativeLegalReadAll('legal_rd_ops_retention',[facts.id],db),
/* retire.legal.next-read-family-14: enforced kinds splice the release segment legalReadScope rendered inline as trailing [dim, scheduled] binds; both planners validate+rebuild it. */
holdPreview:async(id)=>{const enforced=!!(await purchase()).purchases&&await legalPackageEnforcementMode()==='enforced';return nativeLegalReadAll(a.role==='legal_requester'?(enforced?'legal_rd_ops_hold_preview_r_enf':'legal_rd_ops_hold_preview_r_open'):(enforced?'legal_rd_ops_hold_preview_n_enf':'legal_rd_ops_hold_preview_n_open'),[id,...v.values,...(enforced?[!a.branchId&&!a.departmentId&&hasPermission(a,'legal.manage')?'mgr':'enf',scheduledFeaturePredicate('i.company_id','legal')]:[])],db);},
proposedAi:(facts:{proposalId:string;id:string;actorId:string;})=>nativeLegalReadFirst<{ source_version: number; source_hash: string; proposal: string }>('legal_rd_ops_proposed_ai',[facts.proposalId,facts.id,facts.actorId],db),
nextDocumentVersion:(facts:{id:string;})=>nativeLegalReadFirst<{ n: number }>('legal_rd_next_document_version',[facts.id],db),
async reviewedAiDocument(facts){return stage(await nativeOps.aiDocument({documentId:facts.documentId,itemId:facts.id,version:facts.next,name:facts.name,checksum:facts.checksum,bytes:facts.bytes,body:facts.body,actorId:facts.actorId,now:facts.now}));},
async acceptProposal(facts){return stage(await nativeOps.acceptProposal({proposalJson:facts.fact0,proposalId:facts.proposalId}));},
async advanceItem(facts){return stage(await nativeOps.advanceItem({now:facts.now,id:facts.id}));},
access:(id,p)=>access(db,a,id,p),command:(raw,key)=>legalCommand(db,a,raw,key),executedCopies:id=>executedCopies(db,a,id),batch:steps=>db.batch(steps.map(resolve)),guardChanges:(id,version,key,edit,allowFrozen,preparation)=>guards(db,a,id,version,key,edit,allowFrozen,preparation).map(stage),event:async(id,action,note,version,identifier,now)=>stage(await nativeOps.event({id,action,note,version,identifier,now})),replay:(key,operation,id,input)=>replayCommand(db,a,key,operation,id,input),commit:(key,operation,input,id,version,result,steps)=>nativeLegalCommandCommit(db,a,key,operation,input,id,version,result,steps.map(resolve)),
};}
function application(db:SqlDatabase,a:WorkContext,views?:LegalSavedViewsView){const repository:LegalOperationsRepository={...unit(db,a,views),transaction:async work=>{if(await legalPackageEnforcementMode()!=="disabled")return inLegalOwnerUnit(db,a.companyId,tx=>work(unit(tx,a,views)));return inLegacyLegalOperationsUnit(db,a.companyId,tx=>work(unit(tx,a,views)));}};return createLegalOperationsApplication({actor:a,repository,require:p=>requirePermission(a,p),clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},hash,byteLength:text=>Buffer.byteLength(text),error:(status,code,message)=>new ApiError(status,code,message)});}
export async function importPreview(a:WorkContext,raw:unknown){requirePermission(a,"legal.create");return previewLegalImport(raw,hash);}
export function importCommit(db:PostgresDatabase,a:WorkContext,raw:unknown,key:string){return application(db,a).importCommit(raw,key);}
export function exportRegister(db:SqlDatabase,a:WorkContext,kind:string){return application(db,a).exportRegister(kind);}
export async function savedViews(db:SqlDatabase,a:WorkContext){const views=await nativeLegalAuxiliaryRead<LegalSavedViewsView>(a,'views');return application(db,a,views).savedViews();}
export function saveView(db:SqlDatabase,a:WorkContext,raw:unknown,key:string){return application(db,a).saveView(raw,key);}
export function applyTemplate(db:PostgresDatabase,a:WorkContext,raw:unknown,key:string){return application(db,a).applyTemplate(raw,key);}
export function convertRequest(db:PostgresDatabase,a:WorkContext,raw:unknown,key:string){return application(db,a).convertRequest(raw,key);}
export async function evidenceBundle(db:SqlDatabase,a:WorkContext,id:string){if(await legalPackageEnforcementMode()!=="disabled")await requireLegalItemPurchasedRead(db,a,await access(db,a,id),["legal.documents","legal.obligations"]);return application(db,a).evidenceBundle(id);}
export function holdPreview(db:SqlDatabase,a:WorkContext,id:string){return application(db,a).holdPreview(id);}
export async function applyAiDraft(db:SqlDatabase,a:WorkContext,raw:unknown,key:string){
 if(await legalPackageEnforcementMode()==='disabled')return inLegacyLegalOperationsUnit(db,a.companyId,tx=>application(tx,a).applyAiDraft(raw,key));
 const input=(raw&&typeof raw==="object"?raw:{}) as Record<string,unknown>;return withLegalPurchasedCommand(db,a,{key,id:typeof input.id==="string"?input.id:undefined,operation:"legal.ai.apply",purpose:"new-work",permission:"legal.ai",additionalPermissions:["legal.edit"],additional:["legal.documents"]},tx=>application(tx,a).applyAiDraft(raw,key));
}
export function startRevision(db:PostgresDatabase,a:WorkContext,raw:unknown,key:string){return application(db,a).startRevision(raw,key);}
