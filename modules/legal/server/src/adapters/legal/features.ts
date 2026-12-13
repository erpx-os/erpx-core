import {legalPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {withLegalPurchasedCommand,requireLegalItemPurchasedRead,inLegacyLegalOperationsUnit} from '@erpx/legal-server/adapters/purchases';
import {samePerson as samePrincipal} from '@erpx/platform-contracts/iam';
import "server-only";
import {samePerson} from "@erpx/platform-contracts/iam";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeLegalCommandCommit} from "../native-legal-command";
import {access,guards,eligible,personGuard,lock} from "@erpx/legal-server/adapters/legal/access";
import type {LegalWrite} from "@erpx/legal-server/application/service";
import {featureSpecs,featureKinds,type FeatureRow} from "@erpx/legal-ui/lib/legal/features";
import {createLegalFeaturesApplication} from "@erpx/legal-server/application/features";
import { legalFeatureStatements } from '@erpx/collaboration-server/public/native/native-legal-features';
import {nativeLegalReadAll,nativeLegalReadFirst} from '../native-legal-read';
const featureReadKinds:Record<string,{count:string;list:string;row:string;owner:string}>={ legal_case_events:{count:'legal_rd_feature_count_case_events',list:'legal_rd_feature_list_case_events',row:'legal_rd_feature_row_case_events',owner:'legal_rd_feature_owner_case_events'}, legal_compliance_actions:{count:'legal_rd_feature_count_compliance_actions',list:'legal_rd_feature_list_compliance_actions',row:'legal_rd_feature_row_compliance_actions',owner:'legal_rd_feature_owner_compliance_actions'}, legal_privacy_cases:{count:'legal_rd_feature_count_privacy_cases',list:'legal_rd_feature_list_privacy_cases',row:'legal_rd_feature_row_privacy_cases',owner:'legal_rd_feature_owner_privacy_cases'}, legal_corporate_actions:{count:'legal_rd_feature_count_corporate_actions',list:'legal_rd_feature_list_corporate_actions',row:'legal_rd_feature_row_corporate_actions',owner:'legal_rd_feature_owner_corporate_actions'}, legal_ip_actions:{count:'legal_rd_feature_count_ip_actions',list:'legal_rd_feature_list_ip_actions',row:'legal_rd_feature_row_ip_actions',owner:'legal_rd_feature_owner_ip_actions'}, legal_counsel_entries:{count:'legal_rd_feature_count_counsel_entries',list:'legal_rd_feature_list_counsel_entries',row:'legal_rd_feature_row_counsel_entries',owner:'legal_rd_feature_owner_counsel_entries'}, legal_obligation_schedule:{count:'legal_rd_feature_count_obligation_schedule',list:'legal_rd_feature_list_obligation_schedule',row:'legal_rd_feature_row_obligation_schedule',owner:'legal_rd_feature_owner_obligation_schedule'}, legal_custody_events:{count:'legal_rd_feature_count_custody_events',list:'legal_rd_feature_list_custody_events',row:'legal_rd_feature_row_custody_events',owner:'legal_rd_feature_owner_custody_events'}, legal_policy_acknowledgements:{count:'legal_rd_feature_count_policy_acknowledgements',list:'legal_rd_feature_list_policy_acknowledgements',row:'legal_rd_feature_row_policy_acknowledgements',owner:'legal_rd_feature_owner_policy_acknowledgements'}, legal_intake_questions:{count:'legal_rd_feature_count_intake_questions',list:'legal_rd_feature_list_intake_questions',row:'legal_rd_feature_row_intake_questions',owner:'legal_rd_feature_owner_intake_questions'},};
function application(db:SqlDatabase,a:WorkContext){const nativeWrites=new WeakMap<LegalWrite,SqlStatement>();const nativeFeatures=legalFeatureStatements(db,a.companyId,a.userId);const stage=(statement:SqlStatement):LegalWrite=>{const write:LegalWrite={owner:"legal"};nativeWrites.set(write,statement);return write;};
return createLegalFeaturesApplication({actor:a,access:(id,p)=>access(db,a,id,p),eligible:(id,item,p)=>eligible(db,a,id,item,p),samePerson:id=>samePerson(a,id),require:permission=>requirePermission(a,permission),clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},error:(status,code,message)=>new ApiError(status,code,message),repository:{
featureCount:async(facts:{id:string;search:string;search2:string;capability:(typeof featureKinds)[number];})=>{const row=await nativeLegalReadFirst<{n:number}>(featureReadKinds[featureSpecs[facts.capability].table]!.count,[facts.id,facts.search,facts.search2],db);return (row?row.n:null) as unknown as Record<string,unknown>|null;},
features:(facts:{id:string;search:string;search2:string;fact3:number;capability:(typeof featureKinds)[number];})=>nativeLegalReadAll<FeatureRow>(featureReadKinds[featureSpecs[facts.capability].table]!.list,[facts.id,facts.search,facts.search2,facts.fact3],db),
feature:(facts:{featureId:string;itemId:string;capability:(typeof featureKinds)[number];})=>nativeLegalReadFirst<FeatureRow>(featureReadKinds[featureSpecs[facts.capability].table]!.row,[facts.featureId,facts.itemId],db),
ownerMembership:(facts:{itemId:string;ownerId:string;})=>nativeLegalReadFirst('legal_rd_member_present',[facts.itemId,facts.ownerId],db),
attachedDocument:(facts:{documentId:string;itemId:string;})=>nativeLegalReadFirst('legal_rd_document_item_pair',[facts.documentId,facts.itemId],db),
async createFeature(facts){return stage(await nativeFeatures.createFeature({...facts,table:featureSpecs[facts.capability].table}));},
conflictCleared:(facts:{itemId:string;})=>nativeLegalReadFirst('legal_rd_counsel_conflict',[facts.itemId],db),
approvedFees:(facts:{itemId:string;id:string;})=>nativeLegalReadFirst<{ amount: number }>('legal_rd_counsel_fees',[facts.itemId,facts.id],db),
async updateFeature(facts){return stage(await nativeFeatures.updateFeature({...facts,table:featureSpecs[facts.capability].table}));},
async recordFeatureHistory(facts){return stage(await nativeFeatures.recordFeatureHistory(facts));},
async advanceRecord(facts){return stage(await nativeFeatures.advanceRecord(facts));},
guardChanges:(id,version,key,edit)=>guards(db,a,id,version,key,edit).map(stage),companyLock:()=>stage(lock(db,a.companyId)),personGuard:(key,id,item,permission)=>stage(personGuard(db,a,key,id,item,permission)),
async event(id,action,note,version,identifier,now){return stage(await nativeFeatures.event({id,action,note,version,identifier,now}));},
replay:(key,operation,id,input)=>replayCommand(db,a,key,operation,id,input),
commit:(key,operation,input,id,version,result,writes)=>nativeLegalCommandCommit(db,a,key,operation,input,id,version,result,writes.map(write=>{const statement=nativeWrites.get(write);if(!statement)throw new Error("LEGAL_REPOSITORY_MISMATCH");return statement;})),
}});}
export async function featureDetail(db:SqlDatabase,a:WorkContext,id:string,query:Record<string,unknown>={}){if(await legalPackageEnforcementMode()!=="disabled")await requireLegalItemPurchasedRead(db,a,await access(db,a,id),["legal.obligations"]);return application(db,a).featureDetail(id,query);}
export async function featureCommand(db:SqlDatabase,a:WorkContext,raw:unknown,key:string){
 if(await legalPackageEnforcementMode()==="disabled")return inLegacyLegalOperationsUnit(db,a.companyId,tx=>application(tx,a).featureCommand(raw,key));
 const input=(raw&&typeof raw==='object'?raw:{}) as Record<string,unknown>,spec=featureSpecs[input.category as keyof typeof featureSpecs],id=typeof input.id==='string'?input.id:undefined;
 const row=spec&&typeof input.featureId==='string'?await nativeLegalReadFirst<{owner_id:string}>(featureReadKinds[spec.table]!.owner,[input.featureId,id??null],db):null,ownerResponse=row&&samePrincipal(a,row.owner_id)&&['intake','policy_ack'].includes(String(input.category))&&input.action!=='feature.create';
 return withLegalPurchasedCommand(db,a,{key,id,operation:String(input.action),purpose:input.action==='feature.transition'?'settle-existing':'new-work',permission:ownerResponse?'legal.read':'legal.edit',additionalPermissions:(spec?.independentStates as readonly string[]|undefined)?.includes(String(input.state))?['legal.approve']:[],additional:['legal.obligations']},tx=>application(tx,a).featureCommand(raw,key));
}
