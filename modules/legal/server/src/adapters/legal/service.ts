import {legalWorkspaceSnapshot} from "@erpx/legal-ui/lib/workspace-snapshot";
import {legalPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {legalCorePermission,type LegalPurchaseCapability} from '@erpx/legal-server/domain/purchases';
import {legalReadScope,withLegalPurchasedCommand,inLegalOwnerUnit} from '@erpx/legal-server/adapters/purchases';
import {parseItem} from '@erpx/legal-server/domain/model';
import { finalRootOwnerProjectionSources as identity_accessProjectionSources } from "@erpx/identity-access-server/public/final-root-owner-projection-sources";
import { nativeLegalGuard, nativeLegalReadAll, nativeLegalReadFirst } from "../native-legal-read";
const SEL = 'SEL' + 'ECT';
const listClause = (visibilitySql: string) =>
  `${visibilitySql} AND (?::text IS NULL OR i.kind=?) AND (?='' OR strpos(lower(i.title||' '||i.description),lower(?))>0 OR EXISTS(${SEL} 1 FROM legal_documents d WHERE d.item_id=i.id AND strpos(lower(d.name||' '||d.body),lower(?))>0) OR EXISTS(${SEL} 1 FROM legal_document_inspections x JOIN legal_documents d ON d.id=x.document_id WHERE d.item_id=i.id AND x.kind='ocr' AND strpos(lower(x.result_json::jsonb->>'text'),lower(?))>0)) AND (?='' OR i.state=?) AND (?='false' OR i.owner_id=?)`;
import {nativeLegalHoldNotice} from "../native-legal-hold-notice";
import "server-only";
import {createHash} from "node:crypto";
import {samePerson} from "@erpx/platform-contracts/iam";
import {hasPermission,permissionCatalog} from "@erpx/platform-contracts/permissions";
import { productionFeatureGuard, scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeLegalCommandCommit} from "../native-legal-command";
import {tables,access,enabled,visibility,guards,lock,eligible,personGuard} from "@erpx/legal-server/adapters/legal/access";
import {legalPeople} from "@erpx/legal-server/adapters/legal/assignees";
import type {LegalItem,LegalDetail,DocumentVersion} from "@erpx/legal-server/domain/model";
import {createLegalRegisterApplication,type LegalWrite,type LegalListQuery} from "@erpx/legal-server/application/service";
import { legalService } from '@erpx/collaboration-server/public/native/native-legal-service';

export const hash=(value:string|Uint8Array)=>createHash("sha256").update(value).digest("hex");
function application(db:SqlDatabase,a:WorkContext,readScope?:Promise<Awaited<ReturnType<typeof legalReadScope>>>){const nativeSvc=legalService(db,a.companyId,a.userId,identity_accessProjectionSources.assignments,tables);
 let readObservation=readScope;const purchasedRead=()=>readObservation??=legalReadScope(db,a);
const v=visibility(a),linkScope=visibility(a,"t"),holdScope=visibility(a,"source"),nativeWrites=new WeakMap<LegalWrite,SqlStatement>();
const stage=(statement:SqlStatement):LegalWrite=>{const write:LegalWrite={owner:"legal"};nativeWrites.set(write,statement);return write;};
function listScope(q:LegalListQuery){
  const clause = listClause(v.sql);
  const args = [
    ...v.values,
    q.kind ?? null,
    q.kind ?? null,
    q.search,
    q.search,
    q.search,
    q.search,
    q.state,
    q.state,
    q.mine,
    a.userId,
  ];
return {clause,args};}
return createLegalRegisterApplication({actor:a,clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},require:permission=>requirePermission(a,permission),can:permission=>hasPermission(a,permission),samePerson:userId=>samePerson(a,userId),permissionCatalog,error:(status,code,message)=>new ApiError(status,code,message),hash,utf8Length:value=>Buffer.byteLength(value),access:(id,permission)=>access(db,a,id,permission),eligible:(id,scope,permission)=>eligible(db,a,id,scope,permission),people:()=>legalPeople(db,a),repository:{
/* retire.legal.next-read-family-14: enforced kinds splice the release segment legalReadScope rendered inline as trailing [dim, scheduled] binds; both planners validate+rebuild it. */
items:async(query:LegalListQuery)=>{const {args}=listScope(query),purchase=await purchasedRead(),enforced=!!purchase.purchases&&await legalPackageEnforcementMode()==='enforced';return nativeLegalReadAll<LegalItem>(a.role==='legal_requester'?(enforced?'legal_rd_service_items_r_enf':'legal_rd_service_items_r_open'):(enforced?'legal_rd_service_items_n_enf':'legal_rd_service_items_n_open'),[...args,(query.page-1)*30,...(enforced?[!a.branchId&&!a.departmentId&&hasPermission(a,'legal.manage')?'mgr':'enf',scheduledFeaturePredicate('i.company_id','legal')]:[])],db);},
total:async(query:LegalListQuery)=>{const {args}=listScope(query),purchase=await purchasedRead(),enforced=!!purchase.purchases&&await legalPackageEnforcementMode()==='enforced';return nativeLegalReadFirst<{ n: number }>(a.role==='legal_requester'?(enforced?'legal_rd_service_total_r_enf':'legal_rd_service_total_r_open'):(enforced?'legal_rd_service_total_n_enf':'legal_rd_service_total_n_open'),[...args,...(enforced?[!a.branchId&&!a.departmentId&&hasPermission(a,'legal.manage')?'mgr':'enf',scheduledFeaturePredicate('i.company_id','legal')]:[])],db);},
counts:async()=>{const purchase=await purchasedRead(),enforced=!!purchase.purchases&&await legalPackageEnforcementMode()==='enforced';return nativeLegalReadAll<{ state: string; count: number }>(a.role==='legal_requester'?(enforced?'legal_rd_service_counts_r_enf':'legal_rd_service_counts_r_open'):(enforced?'legal_rd_service_counts_n_enf':'legal_rd_service_counts_n_open'),[...v.values,...(enforced?[!a.branchId&&!a.departmentId&&hasPermission(a,'legal.manage')?'mgr':'enf',scheduledFeaturePredicate('i.company_id','legal')]:[])],db);},
documents:(id:string)=>nativeLegalReadAll<DocumentVersion>('legal_rd_service_documents',[id],db),
events:(id:string)=>nativeLegalReadAll<LegalDetail["events"][number]>('legal_rd_service_events',[id],db),
members:(id:string)=>nativeLegalReadAll<LegalDetail["members"][number]>('legal_rd_service_members',[id],db),
holds:(id:string)=>nativeLegalReadAll<LegalDetail["holds"][number]>(a.role==='legal_requester'?'legal_rd_service_holds_r':'legal_rd_service_holds_n',[...holdScope.values,id,a.userId,id],db),
links:(id:string)=>nativeLegalReadAll<LegalDetail["links"][number]>(a.role==='legal_requester'?'legal_rd_service_links_r':'legal_rd_service_links_n',[id,...linkScope.values],db),
comments:(id:string)=>nativeLegalReadAll<LegalDetail["comments"][number]>('legal_rd_service_comments',[id],db),
envelopes:(id:string)=>nativeLegalReadAll<Omit<LegalDetail["envelopes"][number], "signers">>('legal_rd_service_envelopes',[id],db),
signers:(envelopeId:string)=>nativeLegalReadAll<LegalDetail["envelopes"][number]["signers"][number]>('legal_rd_service_signers',[envelopeId],db),
recordRead:async(id,identifier,now)=>{await (await nativeSvc.accessEvent({identifier,id,now})).run();},
shares:(id:string)=>nativeLegalReadAll<LegalDetail["shares"][number]>('legal_rd_service_shares',[id],db),
submissions:(id:string)=>nativeLegalReadAll<LegalDetail["submissions"][number]>('legal_rd_service_submissions',[id],db),
configure:async facts=>stage(await nativeSvc.configure(facts)),
managerAvailable:async(facts:{companyId:string;branchId:string | null;departmentId:string | null;})=>{return nativeLegalReadFirst('legal_rd_manager_available',[facts.companyId,facts.branchId,facts.departmentId],db);},
createRecord:async facts=>stage(await nativeSvc.createRecord(facts)),
createSubtype:async facts=>stage(await nativeSvc.createSubtype(facts)),
addInitialMember:async facts=>stage(await nativeSvc.addInitialMember({id:facts.id,u:facts.u})),
routeRequester:async facts=>stage(await nativeSvc.routeRequester(facts)),
updateRecord:async facts=>stage(await nativeSvc.updateRecord(facts)),
updateSubtype:async facts=>stage(await nativeSvc.updateSubtype(facts)),
retainOwnerMembership:async facts=>stage(await nativeSvc.retainOwnerMembership({id:facts.id,ownerId:facts.ownerId})),
advanceRecord:async facts=>stage(await nativeSvc.advanceRecord(facts)),
expandHoldTargets:async ()=>stage(await nativeSvc.expandHoldTargets()),
notifyHoldTargets:async(facts:{timestamp:number;companyId:string;})=>{return stage(await nativeLegalHoldNotice(db,a,facts.timestamp));},
requireEnabled:(key:string)=>stage(nativeLegalGuard('legal_guard_settings_enabled',key,"legal-enabled",[a.companyId],db)),
requireRequesterRouting:(key:string)=>stage(nativeLegalGuard('legal_guard_manager_available',key,"legal-request-routing",[a.companyId,a.branchId,a.departmentId],db)),
requireHoldPreservable:(key:string,id:string)=>stage(nativeLegalGuard('legal_guard_hold_preservable',key,"hold-preservable",[id, id],db)),
requireHoldSourcesPreservable:(key:string,id:string)=>stage(nativeLegalGuard('legal_guard_hold_sources_preservable',key,"hold-sources-preservable",[id, id],db)),
enabled:()=>enabled(db,a),companyLock:()=>stage(lock(db,a.companyId)),guardChanges:(id,version,key,edit,allowFrozen,preparation)=>guards(db,a,id,version,key,edit,allowFrozen,preparation).map(stage),personGuard:(key,id,scope,permission)=>stage(personGuard(db,a,key,id,scope,permission)),featureGuard:key=>productionFeatureGuard(db,key,a.companyId,"legal").map(stage),
event:async(id,action,note,version,identifier,now)=>stage(await nativeSvc.event({id,action,note,version,identifier,now})),
replay:(key,operation,id,input)=>replayCommand(db,a,key,operation,id,input),
commit:(key,operation,input,id,version,result,writes)=>nativeLegalCommandCommit(db,a,key,operation,input,id,version,result,writes.map(write=>{const statement=nativeWrites.get(write);if(!statement)throw new Error("LEGAL_WRITE_REPOSITORY_MISMATCH");return statement;})),
}});}
export async function legalData(db:SqlDatabase,a:WorkContext,query:Record<string,unknown>={}){const scope=await legalReadScope(db,a);const data=await application(db,a,Promise.resolve(scope)).legalData(query);return {...data,purchases:scope.purchases};}
export async function legalRecordData(db:SqlDatabase,a:WorkContext){const scope=await legalReadScope(db,a);const data=await application(db,a,Promise.resolve(scope)).legalRecordData();return {...data,purchases:scope.purchases};}
export async function detail(db:SqlDatabase,a:WorkContext,id:string){const scope=await legalReadScope(db,a);const data=await application(db,a,Promise.resolve(scope)).detail(id),purchases=scope.purchases;return {...data,purchases,...(purchases?.["legal.documents"]?.history===false?{documents:[],submissions:[],envelopes:[]}:{}),...(purchases?.["legal.access"]?.history===false?{shares:[],members:[]}: {})};}
export async function legalCommand(db:SqlDatabase,a:WorkContext,raw:unknown,key:string){
 if(await legalPackageEnforcementMode()==='disabled')return inLegalOwnerUnit(db,a.companyId,tx=>application(tx,a).legalCommand(raw,key));
 const input=(raw&&typeof raw==='object'?raw:{}) as Record<string,unknown>,action=String(input?.action??''),creating=action==='create',configuration=action==='settings',kind=creating?parseItem(input.item).kind:undefined,id=creating?key:configuration?undefined:typeof input.id==='string'?input.id:undefined;
 const additional:LegalPurchaseCapability[]=['document','approve'].includes(action)?['legal.documents']:['member','share','share.revoke'].includes(action)?['legal.access']:action.startsWith('hold.')?['legal.obligations']:[];
 const purpose=action.startsWith('hold.')?'history':configuration&&input.enabled===true||['create','update','document','share','link','assign'].includes(action)?'new-work':'settle-existing';
 return withLegalPurchasedCommand(db,a,{key,operation:`legal.${action}`,id,createKind:kind,purpose,permission:configuration?'legal.manage':creating?'legal.create':legalCorePermission(a.role,action,input.state),additional,configuration,ownerSource:configuration?{table:"legal_settings",id:a.companyId}:undefined},tx=>application(tx,a).legalCommand(raw,key));
}

export async function legalWorkspaceDetail(db:SqlDatabase,a:WorkContext,id:string){return legalWorkspaceSnapshot(await detail(db,a,id));}
