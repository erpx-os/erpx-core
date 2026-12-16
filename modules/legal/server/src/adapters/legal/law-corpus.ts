import "server-only";
import {samePerson} from "@erpx/platform-contracts/iam";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeLegalCommandCommit} from "../native-legal-command";
import {legalCorpusSourceFacts} from "@erpx/files-server/public/legal-corpus-source-facts";
import {access,guards} from "@erpx/legal-server/adapters/legal/access";
import {documentAccess} from "@erpx/legal-server/adapters/legal/documents";
import {hash} from "@erpx/legal-server/adapters/legal/service";
import {createLegalLawCorpusApplication} from "@erpx/legal-server/application/law-corpus";
import {officialLawUrl as canonicalUrl,bangkokSourceCheckDate as checkDate,type ReviewRow} from "@erpx/legal-server/domain/law-corpus";
import type {LegalWrite} from "@erpx/legal-server/application/service";
import { legalLawCorpus } from '@erpx/collaboration-server/public/native/native-legal-law-corpus';
import {nativeLegalAuxiliaryRead} from '../native-legal-auxiliary';
import {nativeLegalGuard,nativeLegalReadFirst,nativeLegalWriteStatement} from '../native-legal-read';
export {drainLegalSourceChecks} from "@erpx/legal-server/adapters/legal/law-source-worker";
export function officialLawUrl(value:string){return canonicalUrl(value,(status,code,message)=>new ApiError(status,code,message));}
export function bangkokSourceCheckDate(now=Date.now()){return checkDate(now);}
/** Exact projection of the native `laws` auxiliary read; no view SQL remains in TypeScript. */
type LawCorpusView={
  sources:Record<string,unknown>[];
  revisions:Record<string,unknown>[];
  applicability:Record<string,unknown>[];
  textReviews:Record<string,unknown>[];
  checks:Record<string,unknown>[];
  chunks:({item_id:string;document_id:string}&Record<string,unknown>)[];
  impacts:Record<string,unknown>[];
  notice:string;
};
function application(db:SqlDatabase,a:WorkContext,view?:LawCorpusView){const nativeCorpus=legalLawCorpus(db,a.companyId,a.userId);const fileFacts=legalCorpusSourceFacts(db),nativeWrites=new WeakMap<LegalWrite,SqlStatement>();const stage=(statement:SqlStatement):LegalWrite=>{const write:LegalWrite={owner:"legal"};nativeWrites.set(write,statement);return write;};
return createLegalLawCorpusApplication({actor:a,access:(id,p)=>access(db,a,id,p),document:id=>documentAccess(db,a,id),require:p=>requirePermission(a,p),samePerson:id=>samePerson(a,id),hash,clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},error:(status,code,message)=>new ApiError(status,code,message),repository:{
cleanSourceLink:facts=>fileFacts.cleanSourceLink(facts),
inspection:(facts:{inspectionId:string;documentId:string;})=>nativeLegalReadFirst<{ result_json: string }>('legal_rd_law_inspection_ocr',[facts.inspectionId,facts.documentId],db),
async insertChunk(facts){return stage(await nativeCorpus.insertChunk(facts));},
async registerSource(facts){return stage(await nativeCorpus.registerSource(facts));},
registeredSource:(facts:{sourceId:string;id:string;companyId:string;})=>nativeLegalReadFirst('legal_rd_law_source_active',[facts.sourceId,facts.id,facts.companyId],db),
pendingCheck:(facts:{sourceCheckId:string;sourceId:string;companyId:string;checksum:string;})=>nativeLegalReadFirst('legal_rd_law_source_check_pending',[facts.sourceCheckId,facts.sourceId,facts.companyId,facts.checksum],db),
async importRevision(facts){return stage(await nativeCorpus.importRevision(facts));},
async bindSourceCheck(facts){return stage(await nativeCorpus.bindSourceCheck(facts));},
async importDocumentText(facts){return stage(await nativeCorpus.importDocumentText(facts));},
approvedRevision:(facts:{revisionId:string;id:string;companyId:string;})=>nativeLegalReadFirst('legal_rd_law_revision_approved',[facts.revisionId,facts.id,facts.companyId],db),
async proposeApplicability(facts){return stage(await nativeCorpus.proposeApplicability(facts));},
applicability:(facts:{applicabilityId:string;id:string;companyId:string;})=>nativeLegalReadFirst<ReviewRow>('legal_rd_law_applicability_point',[facts.applicabilityId,facts.id,facts.companyId],db),
async approveApplicability(facts){return stage(await nativeCorpus.approveApplicability(facts));},
review:(facts:{id:string;id2:string;companyId:string;reviewKind:"law"|"document";})=>nativeLegalReadFirst<ReviewRow>(facts.reviewKind==='law'?'legal_rd_law_review':'legal_rd_law_text_review',[facts.id,facts.id2,facts.companyId],db),
decideReview:(facts:{fact0:"approved" | "retired";actorId:string;now:number;reason:string;id:string;reviewKind:"law"|"document";})=>stage(nativeLegalWriteStatement(db,facts.reviewKind==='law'?'legal_write_law_review_update':'legal_write_doc_review_update',[facts.fact0,facts.actorId,facts.now,facts.reason,facts.id])),
async reviewSourceCheck(facts){return stage(await nativeCorpus.reviewSourceCheck(facts));},
async advanceRecord(facts){return stage(await nativeCorpus.advanceRecord({now:facts.now,id:facts.id}));},
requireLegalCorpusSourceClean:(key:string,values:string[])=>stage(nativeLegalGuard('legal_guard_corpus_source_clean',key,"legal-corpus-source-clean",values,db)),
requireLawSourceCurrent:(key:string,values:string[])=>stage(nativeLegalGuard('legal_guard_law_source_current',key,"law-source-current",values,db)),
requireLawSourceCheckCurrent:(key:string,values:string[])=>stage(nativeLegalGuard('legal_guard_law_source_check_current',key,"law-source-check-current",values,db)),
requireLawRevisionCurrent:(key:string,values:string[])=>stage(nativeLegalGuard('legal_guard_law_revision_current',key,"law-revision-current",values,db)),
requireLawApplicabilityCurrent:(key:string,values:(string | number)[])=>stage(nativeLegalGuard('legal_guard_law_applicability_current',key,"law-applicability-current",values,db)),
requireLawReviewCurrent:(key:string,reviewKind:"law"|"document",retiring:boolean,values:(string | number)[])=>stage(nativeLegalGuard(retiring?(reviewKind==="law"?'legal_guard_law_review_retiring':'legal_guard_text_review_retiring'):(reviewKind==="law"?'legal_guard_law_review_current':'legal_guard_text_review_current'),key,"law-review-current",values,db)),
sources:async()=>view?.sources??[],revisions:async()=>view?.revisions??[],applicabilityList:async()=>view?.applicability??[],textReviews:async()=>view?.textReviews??[],checks:async()=>view?.checks??[],impacts:async()=>view?.impacts??[],chunks:async()=>view?.chunks??[],recordReads:async()=>{}, // native `laws` read owns corpus access events
guardChanges:(id,version,key,edit,allowFrozen,preparation)=>guards(db,a,id,version,key,edit,allowFrozen,preparation).map(stage),event:async(id,action,note,version,identifier,now)=>stage(await nativeCorpus.event({id,action,note,version,identifier,now})),replay:<Result extends object=Record<string,unknown>>(key:string,operation:string,id:string,input:unknown)=>replayCommand<Result>(db,a,key,operation,id,input),commit:(key,operation,input,id,version,result,writes)=>nativeLegalCommandCommit(db,a,key,operation,input,id,version,result,writes.map(write=>{const statement=nativeWrites.get(write);if(!statement)throw new Error("LEGAL_CORPUS_REPOSITORY_MISMATCH");return statement;})),
}});}
export function lawCorpusCommand(db:SqlDatabase,a:WorkContext,raw:unknown,key:string){return application(db,a).lawCorpusCommand(raw,key);}
export async function lawCorpusView(db:SqlDatabase,a:WorkContext,ruleId?:string){requirePermission(a,"legal.read");const view=await nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId);return application(db,a,view).lawCorpusView(ruleId);}
