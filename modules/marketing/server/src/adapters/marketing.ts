import { nativeCreateCandidate, nativeRecordEngagement, nativeReviewAsset } from '@erpx/marketing-ui/public/native/native-marketing-wave2';
import {filterMarketingPurchasedWork} from "@erpx/marketing-server/adapters/record-purchases";
import {
  LANE40_ACTIVE_FORM_SOURCE,
  LANE40_CAMPAIGN_SUMMARY,
  LANE40_CANDIDATE_DETAIL,
  LANE40_CANDIDATE_HISTORY,
  LANE40_CANDIDATE_LIST,
  readMarketingLane40,
} from './native-lane-40/client';

import "server-only";
import contract from "./marketing-select-head.json" with {type:'json'};

import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type {Row} from '@erpx/commerce-server/public/commerce';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { hasModuleAccess } from "@erpx/platform-catalogue/module-access";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import { ApiError } from "@erpx/platform-runtime-server/public/http";

import { marketingCampaigns, marketingCostSources } from "@erpx/marketing-server/adapters/campaigns";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import {marketingFormReadiness,marketingPresentationAssertions} from "@erpx/marketing-server/adapters/public-form";
import {
  nativeMarketingPlan,
  nativeMarketingReadAll,
  nativeMarketingReadFirst,
} from "./native-marketing-read";
import {listAttachmentPublications} from "@erpx/files-server/public/attachments/service";
import {attachmentsV2Readable} from "@erpx/files-server/public/attachments/feature";
import {isTransactionalSqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {executeNativeFirst} from "@erpx/platform-runtime-server/public/native-plan";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {createCRMLeadInTransaction} from "@erpx/crm-server/public/lead-handoff";
import {crmMarketingCandidateTransaction} from "@erpx/crm-server/public/purchases";
import {marketingActionSchema,marketingCandidateSchema} from "@erpx/marketing-server/domain/marketing";
import {requireMarketingPurchasedRead,marketingSourceAccess,marketingFinanceHistory,marketingHandoffControls,withMarketingPurchasedCommand} from "@erpx/marketing-server/adapters/purchases";
import {createMarketingApplication,type MarketingRepository,type MarketingMutation} from "@erpx/marketing-server/application/marketing";
import type {MarketingExecutiveEvidenceMetric} from "@erpx/marketing-server/domain/marketing";
export {createMarketingAsset} from "@erpx/marketing-server/adapters/asset";
function access(a: WorkContext, write = false) {
  requirePermission(a, write ? "records.write" : "records.read");
  if (!hasModuleAccess(a.modules, "marketing"))
    throw new ApiError(
      403,
      "MODULE_FORBIDDEN",
      "Your current role cannot access Marketing.",
    );
}

function repository(write:SqlDatabase,a:WorkContext,startTransaction:boolean):MarketingRepository<SqlStatement[]>{return {
...(startTransaction&&isTransactionalSqlDatabase(write)?{transaction:<Result>(action:(r:MarketingRepository<SqlStatement[]>)=>Promise<Result>)=>write.transaction(tx=>action(repository(tx,a,false)))}:{}),
async assets(){return (await nativeMarketingReadAll<Row>('marketing-asset-list',{companyId:a.companyId},write)).results;},
async candidates(){return readMarketingLane40(LANE40_CANDIDATE_LIST, a, {
        branchId: a.branchId,
        departmentId: a.departmentId,
        enforced: await commercePackageEnforcementMode() === 'enforced',
      });},
async branches(){return (await nativeMarketingReadAll<Row>('marketing-branches',{companyId:a.companyId,branchId:a.branchId},write)).results;},
async campaignSummary(){return readMarketingLane40(LANE40_CAMPAIGN_SUMMARY, a, {
        branchId: a.branchId,
        departmentId: a.departmentId,
        enforced: await commercePackageEnforcementMode() === 'enforced',
      });},
async sourceForm(formId,formVersion){
      const rows=await readMarketingLane40(LANE40_ACTIVE_FORM_SOURCE,a,{assetId:formId,version:formVersion});
      const row=rows[0];
      return row&&typeof row.configuration_json==='string'?{configuration_json:row.configuration_json}:null;},
async asset(id){return nativeMarketingReadFirst<Row>('marketing-asset-point',{assetId:id,companyId:a.companyId},write);},
candidate:async(id,lock=false)=>{
   if(!lock)return nativeMarketingReadFirst<Row>('marketing-candidate-point',{recordId:id,companyId:a.companyId,branchId:a.branchId,departmentId:a.departmentId,userId:a.userId,assignmentId:a.assignmentId,permissions:a.iam?.permissions},write);
   const plan=await nativeMarketingPlan('marketing-candidate-point',{recordId:id,companyId:a.companyId,branchId:a.branchId,departmentId:a.departmentId,userId:a.userId,assignmentId:a.assignmentId,permissions:a.iam?.permissions});
   return executeNativeFirst<Row>(write,{sql:`${plan.sql}${contract.candidatePointLockTail}`,values:plan.values});},
async detail(id){return (await readMarketingLane40(LANE40_CANDIDATE_DETAIL, a, {
      recordId: id,
      branchId: a.branchId,
      departmentId: a.departmentId,
    }))[0] ?? null;},
async history(id){return readMarketingLane40(LANE40_CANDIDATE_HISTORY, a, {recordId: id});},
async workRows(){return (await nativeMarketingReadAll<Row>((await commercePackageEnforcementMode())==='disabled'?'marketing-work-pending':'marketing-work-pending-purchased',{companyId:a.companyId,branchId:a.branchId,departmentId:a.departmentId,userId:a.userId,assignmentId:a.assignmentId,permissions:a.iam?.permissions},write)).results;},
async evidence(metric,recordId,range){if(metric==="marketing-lead-candidates")return nativeMarketingReadFirst<Row>('marketing-evidence-candidate',{recordId,companyId:a.companyId,branchId:a.branchId,departmentId:a.departmentId,userId:a.userId,assignmentId:a.assignmentId,permissions:a.iam?.permissions},write);if(!range)return null;return nativeMarketingReadFirst<Row>('marketing-evidence-event',{recordId,companyId:a.companyId,branchId:a.branchId,departmentId:a.departmentId,actorId:a.userId,assignmentId:a.assignmentId,permissions:a.iam?.permissions,userId:String(range.from),role:String(range.toExclusive)},write);},

campaigns:()=>marketingCampaigns(a),costSources:()=>marketingCostSources(a),formReadiness:configuration=>marketingFormReadiness(write,a.holdingSlug,a.companyId,configuration),publications:async(id)=>(await listAttachmentPublications(write,a,'marketing_asset',id)).items,preparePresentation:async (key,configuration)=>marketingPresentationAssertions(write,key,a.companyId,configuration),
replay:(key,operation,id,input)=>replayCommand(write,a,key,operation,id,input),createCRMLead:(raw,key)=>createCRMLeadInTransaction(write,a,raw,key),commit:(mutation,result)=>commit(write,a,mutation,result),
};}
function application(a:WorkContext,provided?:SqlDatabase,now?:number){let resource:Promise<SqlDatabase>|null=provided?Promise.resolve(provided):null;const database=()=>resource??=holdingResources(a.holdingId).then(x=>x.write);return createMarketingApplication({actorId:a.userId,clock:{now:()=>now??Date.now()},canRead:hasModuleAccess(a.modules,'marketing')&&hasPermission(a,'records.read'),canLinkCost:hasPermission(a,'finance.read')&&hasPermission(a,'records.write'),publicationsReadable:attachmentsV2Readable(),authorize:write=>access(a,write),repository:async()=>repository(await database(),a,!provided)});}
async function commit<Result>(write:SqlDatabase,a:WorkContext,m:MarketingMutation<SqlStatement[]>,result:Result):Promise<Result>{
  const {id,key}=m;
  switch(m.action){
    case "candidate": await nativeCreateCandidate(a,m.input,key); return result;
    case "asset": await nativeReviewAsset(a,id,m.input,key); return result;
    case "engagement": await nativeRecordEngagement(a,id,m.input,key); return result;
    case "handoff": throw new ApiError(503,'MARKETING_COMMAND_UNAVAILABLE','Candidate CRM handoff is not available on the native Marketing path.');
  }
}

async function translated<Result>(action:()=>Promise<Result>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export function marketingWorkspace(a:WorkContext){return translated(async()=>{const db=(await holdingResources(a.holdingId)).write,purchase=await requireMarketingPurchasedRead(db,a),view=await application(a,db).workspace();return {...view,...(purchase?{purchase,canWrite:hasPermission(a,'records.write'),costHistory:await marketingFinanceHistory(db,a)}: {})};});}
export function createMarketingCandidate(a:WorkContext,raw:unknown,key:string){return translated(()=>{const input=marketingCandidateSchema.parse(raw);return withMarketingPurchasedCommand(a,{key,operation:'marketing.candidate.create',target:{kind:'candidate',id:`marketing-candidate-${key}`},purpose:'new-work',sources:[{kind:'asset',id:input.formId}]},db=>application(a,db).createCandidate(input,key));});}
export function changeMarketing(a:WorkContext,kind:"asset"|"candidate",id:string,raw:unknown,key:string){return translated(()=>{const input=marketingActionSchema.parse(raw);return kind==='candidate'&&input.action==='handoff'?crmMarketingCandidateTransaction(a,id,input,key,(db,now)=>application(a,db,now).change(kind,id,input,key,repository(db,a,false))):withMarketingPurchasedCommand(a,{key,operation:kind==='asset'?`marketing.asset.${input.action}`:'marketing.candidate.engagement',target:{kind,id},existing:true,purpose:input.action==='activate'?'new-work':'settle-existing'},db=>application(a,db).change(kind,id,input,key));});}
export function marketingDetail(a:WorkContext,id:string){return translated(async()=>{const db=(await holdingResources(a.holdingId)).write,purchase=await requireMarketingPurchasedRead(db,a,{kind:'candidate',id}),view=await application(a,db).detail(id),handoff=purchase?await marketingHandoffControls(db,a):undefined;return {...view,...(purchase?{purchase,canWrite:hasPermission(a,'records.write'),canHandoff:!!handoff?.sales&&hasPermission(a,'records.write')&&view.candidate.created_by!==a.userId,handoffPurchase:handoff?.purchase}: {})};});}
export function marketingExecutiveEvidenceRow(db:SqlDatabase,a:WorkContext,metric:MarketingExecutiveEvidenceMetric,id:string,range?:{from:number;toExclusive:number}){return translated(async()=>{await requireMarketingPurchasedRead(db,a);return application(a,db).evidence(metric,id,range);});}
export function marketingWork(a:WorkContext){return translated(async()=>{if(!hasModuleAccess(a.modules,'marketing')||!hasPermission(a,'records.read'))return [];const db=(await holdingResources(a.holdingId)).write,purchase=await marketingSourceAccess(db,a);if(purchase&&!purchase.history)return [];const rows=await application(a,db).work();return filterMarketingPurchasedWork(db,a,purchase&&!purchase.settleExisting?rows.map(row=>({...row,canAct:false,queue:'waiting' as const})):rows);});}
