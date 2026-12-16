import {withLegalPortalSnapshotRead} from '@erpx/legal-server/adapters/portal-snapshot-read';
import {legalPortalPurchasePredicate,withLegalPortalPurchasedCommand,legalPortalPurchaseControls} from '@erpx/legal-server/adapters/portal-purchases';
import {legalPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import "server-only";
import type {SqlDatabase,SqlStatement,FileStore} from "@erpx/platform-runtime-server/public/runtime/types";
import {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import {holdingBindingBySlug,holdingResources} from "../../../../../../platform/runtime/server/src/public/runtime";
import {currentSession} from "@erpx/identity-access-server/public/authorization";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {legalPortalBindingStatements} from "@erpx/collaboration-server/public/native/native-legal-portal-binding";
import {legalPortalJournal} from "@erpx/workflow-server/public/legal-portal-journal";
import {lock} from "@erpx/legal-server/adapters/legal/access";
import {hash} from "@erpx/legal-server/adapters/legal/service";
import {stagePortalAttachment} from "@erpx/legal-server/adapters/legal/portal-attachments";
import {nativeLegalReadAll,nativeLegalReadFirst} from '../native-legal-read';
import {legalPortalActor,type PortalActor} from "@erpx/legal-server/domain/portal";
import {createLegalPortalApplication,type LegalPortalWrite,type LegalPortalUnit,type LegalPortalRepository,type LegalPortalShare,type LegalPortalShareFacts} from "@erpx/legal-server/application/portal";
import { legalPortalWrites } from '@erpx/collaboration-server/public/native/native-legal-portal-writes';
import {scheduledFeaturePredicate} from "@erpx/pms-server/public/feature-availability";
export async function portalContext(slug:string){const {session}=await currentSession();const actor=legalPortalActor(session.user,session.session.id,(status,code,message)=>new ApiError(status,code,message)),binding=await holdingBindingBySlug(slug),resources=await holdingResources(binding.id);return {...resources,actor};}
/* retire.legal.next-read-family-13: enforced kinds splice the scheduled segment legalPortalPurchasePredicate rendered inline as a trailing validated+stripped bind; both planners validate+strip it. */
async function shareRecord(database:SqlDatabase,facts:LegalPortalShareFacts,strictHistory=false){const enforced=strictHistory||await legalPackageEnforcementMode()==='enforced',kind=enforced?'legal_rd_portal_share_enforced':'legal_rd_portal_share_open';return nativeLegalReadFirst<LegalPortalShare>(kind,[facts.id,facts.email,facts.actorId,facts.now,...(enforced?[scheduledFeaturePredicate('i.company_id','legal')]:[])],database);}
function unit(db:SqlDatabase):LegalPortalUnit{const nw=legalPortalWrites(db);const legalNative=legalPortalBindingStatements(db),journal=legalPortalJournal(db),writes=new WeakMap<LegalPortalWrite,SqlStatement>();function stage(statement:SqlStatement):LegalPortalWrite{const write:LegalPortalWrite={owner:"legal"};writes.set(write,statement);return write;}
return {
shares:async(facts:{email:string;actorId:string;now:number;})=>{const enforced=await legalPackageEnforcementMode()==='enforced';return nativeLegalReadAll(enforced?'legal_rd_portal_shares_enforced':'legal_rd_portal_shares_open',[facts.email,facts.actorId,facts.now,...(enforced?[scheduledFeaturePredicate('i.company_id','legal')]:[])],db);},
share:facts=>shareRecord(db,facts),
retentionFrozen:(facts:{item_id:string;})=>nativeLegalReadFirst('legal_rd_portal_retention_frozen',[facts.item_id],db),
documentSummary:(facts:{document_id:string;})=>nativeLegalReadFirst('legal_rd_portal_document_summary',[facts.document_id],db),
comments:(facts:{item_id:string;document_id:string;})=>nativeLegalReadAll('legal_rd_portal_comments',[facts.item_id,facts.document_id],db),
envelopes:(facts:{item_id:string;document_id:string;actorId:string;})=>nativeLegalReadAll('legal_rd_portal_envelopes',[facts.item_id,facts.document_id,facts.actorId],db),
viewRead:facts=>(async()=>{await (await nw.accessEvent({...facts,action:facts.fact4})).run();return {results:[]};})(),
billing:(facts:{item_id:string;actorId:string;})=>nativeLegalReadAll<{id:string;title:string;state:string;data:unknown;version:number}>('legal_rd_portal_billing',[facts.item_id,facts.actorId],db),
receipt:(facts:{key:string;})=>nativeLegalReadFirst<{ user_id: string; request_hash: string; result_json: string }>('legal_rd_portal_receipt',[facts.key],db),
enabled:(facts:{company_id:string;})=>nativeLegalReadFirst('legal_rd_portal_enabled',[facts.company_id],db),
acceptShare:facts=>(async()=>{await (await nw.acceptShare(facts)).run();return {results:[]};})(),
externalComment:facts=>(async()=>{await (await nw.externalComment(facts)).run();return {results:[]};})(),
counselEntry:facts=>(async()=>{await (await nw.counselEntry(facts)).run();return {results:[]};})(),
counselHistory:facts=>(async()=>{await (await nw.counselHistory(facts)).run();return {results:[]};})(),
advanceItem:facts=>(async()=>{await (await nw.advanceItem(facts)).run();return {results:[]};})(),
actionableEnvelope:(facts:{envelopeId:string | undefined;item_id:string;document_id:string;actorId:string;now:number;})=>nativeLegalReadFirst<{
          id: string;
          ordinal: number;
          viewed_at: number | null;
          consent: string;
          document_hash: string;
        }>('legal_rd_portal_actionable_envelope',[facts.envelopeId??null,facts.item_id,facts.document_id,facts.actorId,facts.now],db),
viewEnvelope:facts=>(async()=>{await (await nw.viewEnvelope(facts)).run();return {results:[]};})(),
interactionEvent:facts=>(async()=>{await (await nw.interactionEvent(facts)).run();return {results:[]};})(),
interactionReceipt:facts=>(async()=>{await (await nw.receipt(facts)).run();return {results:[]};})(),
uploadReceipt:(facts:{key:string;actorId:string;})=>nativeLegalReadFirst<{ request_hash: string; result_json: string }>('legal_rd_portal_upload_receipt',[facts.key,facts.actorId],db),
uploadEnabled:(facts:{company_id:string;})=>nativeLegalReadFirst('legal_rd_portal_enabled',[facts.company_id],db),
uploadReplay:(facts:{key:string;actorId:string;})=>nativeLegalReadFirst<{ request_hash: string; result_json: string }>('legal_rd_portal_upload_receipt',[facts.key,facts.actorId],db),
externalUpload:facts=>(async()=>{await (await nw.externalUpload(facts)).run();return {results:[]};})(),
bindLink:async facts=>stage(await legalNative.bindLink(facts)),
bindSet:async facts=>stage(await legalNative.bindSet(facts)),
advanceUploadItem:async facts=>stage(await nw.advanceUploadItem({companyId:facts.company_id,now:facts.now,item_id:facts.item_id,expectedTargetVersion:facts.expectedTargetVersion})),
bindEvent:async facts=>stage(await legalNative.bindEvent(facts)),
uploadEvent:facts=>(async()=>{await (await nw.uploadEvent(facts)).run();return {results:[]};})(),
uploadCommandReceipt:facts=>(async()=>{await (await nw.receipt(facts)).run();return {results:[]};})(),
item:(facts:{itemId:string;})=>nativeLegalReadFirst<{
      company_id: string;
      branch_id: string | null;
      department_id: string | null;
      version: number;
    }>('legal_rd_portal_item',[facts.itemId],db),
audit:facts=>journal.audit(facts),
outbox:facts=>journal.outbox(facts),lock:companyId=>lock(db,companyId).run(),batch:steps=>db.batch(steps.map(write=>{const statement=writes.get(write);if(!statement)throw new Error("LEGAL_PORTAL_REPOSITORY_MISMATCH");return statement;})),};}
function application(db:SqlDatabase,a:PortalActor,files?:FileStore,command?:{shareId:string;key:string;assertCurrent?:()=>Promise<void>}){const repository:LegalPortalRepository={...unit(db),transaction:async work=>{if(command&&(command.assertCurrent||await legalPackageEnforcementMode()!=="disabled"))return withLegalPortalPurchasedCommand(db,a,command,tx=>work(unit(tx)),command.assertCurrent);if(!(db instanceof PostgresDatabase))throw new Error("LEGAL_PORTAL_TRANSACTION_REQUIRED");return db.transaction(tx=>work(unit(tx)));}};return createLegalPortalApplication({requestUploadReplay:!!command?.assertCurrent,actor:a,repository,clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},hash,decode:bytes=>Buffer.from(bytes).toString(),error:(status,code,message)=>new ApiError(status,code,message),attachments:{stage:(actorId,scope,name,mediaType,bytes,key)=>{if(!files||!(db instanceof PostgresDatabase))throw new Error("LEGAL_PORTAL_UPLOAD_CONTEXT_REQUIRED");return stagePortalAttachment(db,files,actorId,scope,name,mediaType,bytes,key);}}});}
/** Retained for the page presentation snapshot consumer
 * (portal-snapshot-request -> legal-portal page); the API detail route is native. */
export async function portalSnapshot(db:SqlDatabase,a:PortalActor,selectedId?:string,assertCurrent?:()=>Promise<void>){return withLegalPortalSnapshotRead(db,a,async database=>{
 const portal=application(database,a),initial=await portal.portalList();
 if(!selectedId)return {initial,initialDetail:undefined};
 const detail=await portal.portalDetail(selectedId),purchase=await legalPortalPurchaseControls(database,a,selectedId);
 return {initial,initialDetail:{...detail,signingEnabled:false as const,...(purchase?{purchase}:{})}};
},assertCurrent);}
export function portalCommand(db:PostgresDatabase,a:PortalActor,raw:unknown,key:string,assertCurrent?:()=>Promise<void>){const shareId=raw&&typeof raw==="object"&&"shareId" in raw&&typeof raw.shareId==="string"?raw.shareId:null;return application(db,a,undefined,shareId?{shareId,key,assertCurrent}:undefined).portalCommand(raw,key);}
export function portalUpload(db:PostgresDatabase,files:FileStore,a:PortalActor,shareId:string,name:string,mediaType:string,bytes:Uint8Array,key:string,assertCurrent?:()=>Promise<void>){return application(db,a,files,{shareId,key,assertCurrent}).portalUpload(shareId,name,mediaType,bytes,key);}

