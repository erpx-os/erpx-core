import {legalReadScope} from '@erpx/legal-server/adapters/purchases';
import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {access,visibility} from "@erpx/legal-server/adapters/legal/access";
import {documentAccess} from "@erpx/legal-server/public/legal/documents";
import {createLegalKnowledgeApplication} from "@erpx/legal-server/application/knowledge";
import {validateLegalAiCitations as validateCitations,type LegalEvidenceSource,type LegalAiEvidence} from "@erpx/legal-server/domain/knowledge";
import { legalAccessEvent } from '@erpx/collaboration-server/public/native/native-legal-access-event';
import { nativeLegalAuxiliaryRead } from '../native-legal-auxiliary';
import { nativeLegalTextApproved } from '../native-lane-26/client';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import { engineeringVerificationPredicate, engineeringVerificationContext } from "@erpx/platform-administration-server/public/engineering-verification";
import { hasPermission as hasPerm } from "@erpx/platform-contracts/permissions";
import { nativeLegalReadFirst } from '../native-legal-read';
const KNOWLEDGE_KINDS={n:{open:'legal_rd_knowledge_document_available_n_open',enf:'legal_rd_knowledge_document_available_n_enf',mgr:'legal_rd_knowledge_document_available_n_mgr',false:'legal_rd_knowledge_document_available_n_false'},r:{open:'legal_rd_knowledge_document_available_r_open',enf:'legal_rd_knowledge_document_available_r_enf',mgr:'legal_rd_knowledge_document_available_r_mgr',false:'legal_rd_knowledge_document_available_r_false'}} as const;
const KNOWLEDGE_PROD_KINDS={n:{enf:'legal_rd_knowledge_document_available_n_enf_prod',mgr:'legal_rd_knowledge_document_available_n_mgr_prod'},r:{enf:'legal_rd_knowledge_document_available_r_enf_prod',mgr:'legal_rd_knowledge_document_available_r_mgr_prod'}} as const;
const KNOWLEDGE_BUILT_KINDS={n:{enf:'legal_rd_knowledge_document_available_n_enf_built',mgr:'legal_rd_knowledge_document_available_n_mgr_built'},r:{enf:'legal_rd_knowledge_document_available_r_enf_built',mgr:'legal_rd_knowledge_document_available_r_mgr_built'}} as const;
const KNOWLEDGE_ENG_KINDS={n:'legal_rd_knowledge_document_available_n_eng',r:'legal_rd_knowledge_document_available_r_eng'} as const;
/** Exact projection of the native `knowledge` auxiliary read; the transport accepts
 * every authoritative field and no view SQL remains in TypeScript. */
type LegalKnowledgeView = { sources: LegalEvidenceSource[]; conflicts: number; authoredItems?: LegalEvidenceSource[] };
/** Exact projection of the native `law-citations` auxiliary read. */
type LegalLawCitation = LegalEvidenceSource;
function knowledgeParams(q: string, asOf?: string, itemId?: string) { const p = new URLSearchParams({ q }); if (asOf) p.set("asOf", asOf); if (itemId) p.set("itemId", itemId); return p; }
function citationParams(asOf?: string) { const p = new URLSearchParams(); if (asOf) p.set("asOf", asOf); return p; }
function application(db:SqlDatabase,a:WorkContext,view?:LegalKnowledgeView,citation?:LegalLawCitation){const v=visibility(a);let observation:ReturnType<typeof legalReadScope>|undefined;const purchase=async()=>{const scope=await(observation??=legalReadScope(db,a));return scope.purchases?.["legal.documents"]?.history===false?{...scope,where:"FALSE"}:scope;};return createLegalKnowledgeApplication({require:()=>requirePermission(a,"legal.read"),access:id=>access(db,a,id,"legal.ai"),document:id=>documentAccess(db,a,id),error:(status,code,message)=>new ApiError(status,code,message),clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},repository:{
 lawSources:async()=>(view?.sources??[]).filter(source=>source.kind==="law"),
 lawConflicts:async()=>view?.conflicts??0,
 lawSource:async(id,asOf)=>citation??await nativeLegalAuxiliaryRead<LegalEvidenceSource>(a,"citations",`law:${id.replace(/^law:/,"")}`,citationParams(asOf)),
 reviewed:async()=>(view?.sources??[]).filter(source=>source.kind==="document"),
 authored:async()=>[],
 authoredItem:async()=>view?.authoredItems??[],
 // Census (retire.legal.remaining-misc-sites): 18 documentAvailable kinds — 8 base + 4 prod static + 4 built + 2 eng (x enf/mgr dims = 8 prod/eng shapes); unmatched shapes fail closed (500) below.
 documentAvailable:async id=>{const d={id};const purchaseScope=await purchase();const scheduled=scheduledFeaturePredicate('i.company_id','legal');const vis=a.role==='legal_requester'?'r':'n';const mgrFlag=!a.branchId&&!a.departmentId&&hasPerm(a,'legal.manage');let kind:string|null=null;let extra:(string|number|null)[]=[];const releaseTail=mgrFlag?`(${scheduled} OR i.kind IN ('rule','template'))`:`AND ${scheduled}`;const prodGate=process.env.NODE_ENV==='production'&&engineeringVerificationPredicate('engineering_subject.company_id')==='FALSE'&&scheduled.startsWith('EXISTS(')&&scheduled.includes("FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'")&&scheduled.includes('AND FALSE ELSE');const builtGate=process.env.NODE_ENV==='production'&&engineeringVerificationPredicate('engineering_subject.company_id')==='FALSE'&&scheduled.startsWith('EXISTS(')&&scheduled.includes("FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'")&&scheduled.includes('company_release_acceptances')&&/release\.software_version='release-[0-9a-f]{64}'/.test(scheduled);if(purchaseScope.where==='FALSE')kind=KNOWLEDGE_KINDS[vis].false;else if(purchaseScope.where==='TRUE')kind=KNOWLEDGE_KINDS[vis].open;else if(scheduled==='TRUE'){if(mgrFlag&&purchaseScope.where.endsWith("OR i.kind IN ('rule','template'))"))kind=KNOWLEDGE_KINDS[vis].mgr;else if(!mgrFlag&&purchaseScope.where.endsWith('AND TRUE'))kind=KNOWLEDGE_KINDS[vis].enf;}else if(prodGate&&purchaseScope.where.endsWith(releaseTail))kind=KNOWLEDGE_PROD_KINDS[vis][mgrFlag?'mgr':'enf'];else if(builtGate&&purchaseScope.where.endsWith(releaseTail)){kind=KNOWLEDGE_BUILT_KINDS[vis][mgrFlag?'mgr':'enf'];extra=[scheduled];}else if(engineeringVerificationContext()&&scheduled.includes('engineering_verification_contexts')&&purchaseScope.where.endsWith(releaseTail)){kind=KNOWLEDGE_ENG_KINDS[vis];extra=[mgrFlag?'mgr':'enf',scheduled];}if(!kind)throw new ApiError(500,'NATIVE_LEGAL_READ_PLAN_INVALID','The native Legal read plan was invalid.');return Boolean(await nativeLegalReadFirst(kind,[d.id,...v.values,...extra],db));},
 textApproved:async(reviewId,documentId)=>nativeLegalTextApproved(a,reviewId,documentId),
 recordReads:async rows=>{const ai=rows.filter(row=>row.action==="ai.source.read");if(ai.length){const statements=await Promise.all(ai.map(source=>legalAccessEvent(db,a.companyId,a.userId).record(source.identifier,source.action,source.item_id,source.document_id,source.now)));await db.batch(statements);}}
 }});}
export async function lawKnowledge(db:SqlDatabase,a:WorkContext,query:unknown,asOf?:unknown){const q=String(query),date=asOf==null?undefined:String(asOf),view=await nativeLegalAuxiliaryRead<LegalKnowledgeView>(a,"knowledge",undefined,knowledgeParams(q,date));return application(db,a,view).lawKnowledge(query,asOf);}
export async function lawCitation(db:SqlDatabase,a:WorkContext,id:string,asOf?:unknown){const date=asOf==null?undefined:String(asOf),citation=await nativeLegalAuxiliaryRead<LegalLawCitation>(a,"citations",`law:${id.replace(/^law:/,"")}`,citationParams(date));return application(db,a,undefined,citation).lawCitation(id,asOf);}
export async function legalKnowledge(db:SqlDatabase,a:WorkContext,query:unknown,asOf?:unknown){const q=String(query),date=asOf==null?undefined:String(asOf),view=await nativeLegalAuxiliaryRead<LegalKnowledgeView>(a,"knowledge",undefined,knowledgeParams(q,date));return application(db,a,view).legalKnowledge(query,asOf);}
export async function retrieveLegalAiEvidence(db:SqlDatabase,a:WorkContext,itemId:string,question:string){const q=question.slice(0,200),view=await nativeLegalAuxiliaryRead<LegalKnowledgeView>(a,"knowledge",undefined,knowledgeParams(q,undefined,itemId));return application(db,a,view).retrieveLegalAiEvidence(itemId,question);}
export function revalidateLegalAiEvidence(db:SqlDatabase,a:WorkContext,evidence:LegalAiEvidence){return application(db,a).revalidateLegalAiEvidence(evidence);}
export function validateLegalAiCitations<T extends {sources:string[];claims:{text:string;sources:string[];quotes?:{sourceId:string;quote:string}[]}[]}>(proposal:T,evidence:LegalAiEvidence){return validateCitations(proposal,evidence,(status,code,message)=>new ApiError(status,code,message));}
