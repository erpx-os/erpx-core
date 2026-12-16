import {nativeCommerceGuard, nativeCommerceReadFirst} from './native-commerce-read';
import { COMMERCE_LOCK_SETTINGS_WRITER, nativeCommerceLockContract } from './native-commerce-lock';

import { nativePostingCommit } from '@erpx/commerce-server/adapters/native-owner-write';
import 'server-only';
import {createHash,randomUUID} from 'node:crypto';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {companyPurchaseReadLocks,readPurchasedAccesses,checkPurchasedCapability,primePurchaseBoundary,runPurchaseBoundary,purchaseCommandFailure} from '@erpx/commercial-server/public/purchase-boundary-client';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {requireSalesGoodsPostingFinanceAuthority,salesGoodsPostingFinanceSourceLocks,salesGoodsPostingFinanceState,validateSalesGoodsPostingFinanceState,salesGoodsPostingEffectiveService} from '@erpx/finance-server/public/sales-goods-posting-setup';
import {commerceCompleteOwnerSourceReadLocks} from '@erpx/commerce-server/adapters/owner-source-locks';
import {salesGoodsPostingSetupSchema,type SalesGoodsPostingSetupInput,type SalesGoodsPostingSetupResult,type SalesGoodsPostingSetupView} from '@erpx/commerce-server/domain/sales-goods-posting-setup';
import type {CommercePostingSetupConfiguration} from '@erpx/commerce-server/domain/posting-setup';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";

const operation='commerce.sales-goods-posting-setup.initialize';
const capabilities=['sales.orders','inventory.stock-core','finance.sales-posting'] as const;
const columns={chartId:'chart_id',currency:'currency',receivableAccountId:'receivable_account_id',payableAccountId:'payable_account_id',revenueAccountId:'revenue_account_id',inventoryAccountId:'inventory_account_id',clearingAccountId:'clearing_account_id',cogsAccountId:'cogs_account_id',inputTaxAccountId:'input_tax_account_id',outputTaxAccountId:'output_tax_account_id',cashAccountId:'cash_account_id'} as const;
const fields=Object.keys(columns) as Array<keyof typeof columns>;
async function current(database:SqlDatabase,companyId:string){return nativeCommerceReadFirst<CommercePostingSetupConfiguration>('commerce_rd_posting_mapping_state', [companyId], database);}
function mapping(input:SalesGoodsPostingSetupInput):CommercePostingSetupConfiguration{return Object.fromEntries(fields.map(field=>[field,input[field]])) as CommercePostingSetupConfiguration;}
function sameMapping(a:CommercePostingSetupConfiguration|null,b:CommercePostingSetupConfiguration){return !!a&&fields.every(field=>a[field]===b[field]);}
/** Native Commerce intent and economics stay separate: an unfulfilled order
 * does not invent prior goods valuation. Original Supply's ANY-history rule
 * is unchanged; this is a distinct Sales owner decision. */
async function documentState(database:SqlDatabase,companyId:string){
 const row=await nativeCommerceReadFirst<{history:boolean;goods:boolean;image:string}>('commerce_rd_sales_goods_posting_document_state',[companyId],database);
 if(!row)throw new ApiError(503,'SALES_GOODS_POSTING_SOURCE_UNAVAILABLE','The original Sales posting source is unavailable.');return row;
}
function authorityImage(actor:WorkContext){return JSON.stringify([actor.holdingId,actor.companyId,actor.branchId,actor.departmentId,actor.userId,actor.assignmentId,actor.role,actor.authority??null,actor.iam]);}
function contextKey(actor:WorkContext,finance:Awaited<ReturnType<typeof salesGoodsPostingFinanceState>>,documents:Awaited<ReturnType<typeof documentState>>,configuration:CommercePostingSetupConfiguration|null){return createHash('sha256').update(JSON.stringify([authorityImage(actor),finance.image,finance.service,finance.expectedSalesDefaults,documents,configuration])).digest('hex');}
async function owner(actor:WorkContext){const write=(await holdingResources(actor.holdingId)).write;if(!isTransactionalSqlDatabase(write))throw new ApiError(503,'TRANSACTION_REQUIRED','Sales goods setup requires its original owned Holding transaction.');return write;}
async function leases(database:SqlDatabase,companyId:string){
 const purchase=companyPurchaseReadLocks(database,companyId);
 await database.batch([purchase[0],...(await commerceCompleteOwnerSourceReadLocks(database)),...nativeCommerceLockContract(COMMERCE_LOCK_SETTINGS_WRITER,database),...salesGoodsPostingFinanceSourceLocks(database)]);
 await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(purchase.slice(1));
}
const unavailable=(companyId:string,reason:'authority-required'|'purchase-required'):SalesGoodsPostingSetupView=>({companyId,available:false,configured:null,version:null,canConfigure:false,contextKey:null,configuration:null,charts:[],accounts:[],expectedSalesDefaults:null,requiresApprovedDefaults:false,unavailableReason:reason});
export async function salesGoodsPostingSetup(actor:WorkContext):Promise<SalesGoodsPostingSetupView>{
 if(actor.scope.kind!=='holding'||actor.branchId||actor.departmentId||!hasPermission(actor,'finance.read')||!hasPermission(actor,'finance.write'))return unavailable(actor.companyId,'authority-required');
 return (await owner(actor)).transaction(async database=>{
  await leases(database,actor.companyId);const authority=await requireSalesGoodsPostingFinanceAuthority(database,actor),access=await readPurchasedAccesses(database,'enforced',actor.companyId,capabilities);
  if(!capabilities.every(capability=>access[capability].history))return unavailable(actor.companyId,'purchase-required');
  const configuration=await current(database,actor.companyId),finance=await salesGoodsPostingFinanceState(database,actor),documents=await documentState(database,actor.companyId);
  const reason=configuration?null:documents.goods||finance.historyInvalid?'goods-history-requires-review' as const:finance.defaultsBlocked||documents.history&&!finance.defaults?'sales-defaults-required' as const:null;
  if(authorityImage(authority)!==authorityImage(await requireSalesGoodsPostingFinanceAuthority(database,actor)))throw new ApiError(409,'SALES_GOODS_POSTING_CONTEXT_CHANGED','The selected Finance authority changed during Sales goods setup discovery.');
  for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose:'history'});
  return {companyId:actor.companyId,available:true,configured:!!configuration,version:configuration?1:0,canConfigure:!configuration&&!reason&&capabilities.every(capability=>access[capability].newWork),contextKey:contextKey(authority,finance,documents,configuration),configuration,expectedSalesDefaults:finance.expectedSalesDefaults,requiresApprovedDefaults:documents.history,
   charts:finance.references.charts.filter(row=>row.status==='active').map(row=>({id:row.id,name:row.name,baseCurrency:row.base_currency})),accounts:finance.references.accounts.filter(row=>row.status==='active').map(row=>({id:row.id,chartId:row.chart_id,code:row.code,name:row.name,category:row.category,currency:row.currency,controlKind:row.control_kind})),unavailableReason:reason};
 });
}
export async function initializeSalesGoodsPostingSetup(actor:WorkContext,raw:unknown,key:string):Promise<SalesGoodsPostingSetupResult>{
 const input=salesGoodsPostingSetupSchema.parse(raw);
 try{return await (await owner(actor)).transaction(async database=>{
  await leases(database,actor.companyId);const authority=await requireSalesGoodsPostingFinanceAuthority(database,actor);
  const receipt=await nativeCommerceReadFirst('commerce_rd_posting_receipt',[key,operation,actor.userId,actor.companyId],database),purpose=receipt?'history' as const:'new-work' as const;
  for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose});
  const guard=`sales-goods-posting:${randomUUID()}`,boundaries=await Promise.all(capabilities.map(async (capability,index)=>({key:`${guard}:${index}`,boundary:(await primePurchaseBoundary(database,'enforced',`${guard}:${index}`,{companyId:actor.companyId,capability,purpose}))!})));
  await runPurchaseBoundary(database,boundaries.flatMap(item=>item.boundary.before));
  const configuration=await current(database,actor.companyId),finance=await salesGoodsPostingFinanceState(database,actor),documents=await documentState(database,actor.companyId);
  const replay=await replayCommand<SalesGoodsPostingSetupResult>(database,actor,key,operation,actor.companyId,input);let result:SalesGoodsPostingSetupResult;
  if(replay)result=replay;
  else{
   if(configuration)throw new ApiError(409,'COMMERCE_POSTING_ALREADY_CONFIGURED','The existing Company posting mapping is retained. Initial setup cannot replace it.');
   if(input.contextKey!==contextKey(authority,finance,documents,configuration))throw new ApiError(409,'SALES_GOODS_POSTING_CONTEXT_CHANGED','The selected context, reviewed defaults or original documents changed. Keep the draft and review the current setup.');
   if(documents.goods)throw new ApiError(409,'SALES_GOODS_POSTING_HISTORY_REQUIRES_REVIEW','Goods economics without their original mapping require owner reconciliation. Initial Sales setup cannot repair them.');
   await validateSalesGoodsPostingFinanceState(database,actor,input,documents.history);
   result=await nativePostingCommit(database,actor,key,operation,input,actor.companyId,1,{id:actor.companyId,status:'configured' as const,version:1 as const},'settings.initialize',[actor.companyId,...fields.map(field=>input[field])],[
    nativeCommerceGuard(database,key,'sales-goods-posting-absent','commerce_rd_guard_posting_absent',[actor.companyId]),
   ]);
  }
  await flushFinanceDeferredEffects(database);
  if(authorityImage(authority)!==authorityImage(await requireSalesGoodsPostingFinanceAuthority(database,actor)))throw new ApiError(409,'SALES_GOODS_POSTING_CONTEXT_CHANGED','The selected Finance authority changed before Sales goods setup completed.');
  if(!sameMapping(await current(database,actor.companyId),mapping(input)))throw new ApiError(409,'SALES_GOODS_POSTING_SOURCE_CHANGED','The original goods posting mapping changed before completion.');
  const finalFinance=await salesGoodsPostingFinanceState(database,actor),finalDocuments=await documentState(database,actor.companyId);
  if(finance.image!==finalFinance.image||documents.image!==finalDocuments.image||!replay&&finance.defaults&&JSON.stringify(finance.service)!==JSON.stringify(await salesGoodsPostingEffectiveService(database,actor)))throw new ApiError(409,'SALES_GOODS_POSTING_SOURCE_CHANGED','The original reviewed Sales settings or document economics changed before completion.');
  await runPurchaseBoundary(database,boundaries.flatMap(item=>[...item.boundary.after,clearWorkflowCommandAssertions(database, item.key)]));return result;
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}

// Closed owner-local source reuse; no additional purchase or command port.
export {documentState as manufacturingPostingDocumentState};
