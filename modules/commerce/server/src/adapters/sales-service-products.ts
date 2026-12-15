import 'server-only';
import {createHash,randomUUID} from 'node:crypto';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {decimalToMinor} from '@erpx/platform-contracts/money';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {lockQueuedCommandAuthority,requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {companyPurchaseReadLocks,readPurchasedAccesses,checkPurchasedCapability,primePurchaseBoundary,runPurchaseBoundary,purchaseCommandFailure} from '@erpx/commercial-server/public/purchase-boundary-client';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import {salesServiceProductFinanceLeases,salesServiceProductFinanceSource,salesServiceProductMoneySource,salesServiceProductMoneyMatches} from '@erpx/finance-server/public/sales-service-product-sources';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {createSalesServiceProductInTransaction} from '@erpx/commerce-server/adapters/commerce';
import {salesServiceProductSchema,type SalesServiceProductInput,type SalesServiceProductResult,type SalesServiceProductsView} from '@erpx/commerce-server/domain/sales-service-products';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {nativeCommerceReadAll, nativeCommerceReadFirst} from "./native-commerce-read";
import {COMMERCE_LOCK_RECEIPTS_PRODUCTS_SHARE,COMMERCE_LOCK_RECEIPTS_PRODUCTS_WRITER,COMMERCE_LOCK_SETTINGS_SHARE,COMMERCE_LOCK_WORK_CONTEXTS_EXCLUSIVE,nativeCommerceLock} from "./native-commerce-lock";
const capabilities=['sales.quotes','sales.orders','finance.sales-posting'] as const;
const changed=()=>new ApiError(409,'SALES_SERVICE_PRODUCT_SOURCE_CHANGED','The original Sales posting, product or price source changed before completion.');
const authorityImage=(actor:WorkContext)=>JSON.stringify([actor.companyId,actor.branchId,actor.departmentId,actor.userId,actor.assignmentId,actor.role,actor.authority??null,actor.iam]);
async function authority(database:SqlDatabase,actor:WorkContext,write=false){
 if(write&&actor.departmentId)throw new ApiError(403,'SALES_SERVICE_SCOPE_REQUIRED','Use a current Company or Branch Sales assignment.');
 let current=actor;for(const permission of ['commerce.read','commerce.sales',...(write?['inventory.prepare']:[])]){requirePermission(actor,permission);current=await requireQueuedCommandAuthority(database,actor,permission);}
 for(const feature of ['sales','finance',...(write?['inventory']:[])] as const)await assertProductionModuleEnabled(database,actor.companyId,feature);
 return current;
}
async function leases(database:SqlDatabase,actor:WorkContext,write=false){
 const purchase=companyPurchaseReadLocks(database,actor.companyId);await lockPackageSettlementSources(database);
 if(write)await nativeCommerceLock(COMMERCE_LOCK_WORK_CONTEXTS_EXCLUSIVE,database).run();
 await nativeCommerceLock(write?COMMERCE_LOCK_RECEIPTS_PRODUCTS_WRITER:COMMERCE_LOCK_RECEIPTS_PRODUCTS_SHARE,database).run();
 await nativeCommerceLock(COMMERCE_LOCK_SETTINGS_SHARE,database).run();await database.batch(salesServiceProductFinanceLeases(database,write));
 await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(purchase.slice(1));
}
async function owner(actor:WorkContext){const database=(await holdingResources(actor.holdingId)).write;if(!isTransactionalSqlDatabase(database))throw new ApiError(503,'TRANSACTION_REQUIRED','Sales service creation requires its original Holding transaction.');return database;}
async function product(database:SqlDatabase,actor:WorkContext,id:string){return nativeCommerceReadFirst<string>('commerce_rd_product_source_image',[id,actor.companyId],database);}
async function receipt(database:SqlDatabase,actor:WorkContext,key:string,id:string){return nativeCommerceReadFirst<string>('commerce_rd_product_create_receipt',[key,id,actor.userId,actor.companyId],database);}
function matches(source:string|null,actor:WorkContext,input:SalesServiceProductInput,id:string){if(!source)return false;const p=JSON.parse(source) as Record<string,unknown>;return p.id===id&&p.company_id===actor.companyId&&Number(p.version)===1&&p.item_type==='service'&&p.tracking_mode==='none'&&p.sku===input.sku&&p.name===input.name&&p.unit===input.unit&&p.status===input.status&&Number(p.price_minor)===decimalToMinor(input.price)&&Number(p.tax_bps)===input.taxBps;}
export async function salesServiceProducts(actor:WorkContext):Promise<SalesServiceProductsView>{
 const empty=(unavailableReason:SalesServiceProductsView['unavailableReason']):SalesServiceProductsView=>({companyId:actor.companyId,available:false,contextKey:null,currency:null,canCreate:false,products:[],unavailableReason});
 if(!hasPermission(actor,'commerce.read')||!hasPermission(actor,'commerce.sales'))return empty('authority-required');
 return (await owner(actor)).transaction(async database=>{
  await leases(database,actor);const current=await authority(database,actor),access=await readPurchasedAccesses(database,'enforced',actor.companyId,capabilities);
  if(!capabilities.every(capability=>access[capability].history))return empty('purchase-required');
  const finance=await salesServiceProductFinanceSource(database,actor.companyId),products=await nativeCommerceReadAll<{id:string;sku:string;name:string;unit:string;price_minor:number;tax_bps:number;status:'active'|'archived';version:number}>('commerce_rd_service_products',[actor.companyId],database);
  const canCreate=!actor.departmentId&&!!finance.effective&&hasPermission(current,'inventory.prepare')&&capabilities.every(capability=>access[capability].newWork);
  if(canCreate)await authority(database,actor,true);
  if(authorityImage(current)!==authorityImage(await authority(database,actor))||finance.image!==(await salesServiceProductFinanceSource(database,actor.companyId)).image)throw changed();
  for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose:'history'});
  return {companyId:actor.companyId,available:true,contextKey:createHash('sha256').update(JSON.stringify([authorityImage(current),finance.image])).digest('hex'),currency:finance.effective?String(finance.effective.currency):null,canCreate,products:products.map(p=>({id:p.id,sku:p.sku,name:p.name,unit:p.unit,priceMinor:p.price_minor,taxBps:p.tax_bps,status:p.status,version:p.version})),unavailableReason:finance.effective?null:'sales-posting-required'};
 });
}
export async function createSalesServiceProduct(actor:WorkContext,raw:unknown,key:string):Promise<SalesServiceProductResult>{
 const input=salesServiceProductSchema.parse(raw),id=`products-${key}`,operation='commerce.products.create';
 try{return await (await owner(actor)).transaction(async database=>{
  await leases(database,actor,true);const current=await authority(database,actor,true),originalReceipt=await receipt(database,actor,key,id),purpose=originalReceipt?'history' as const:'new-work' as const,guard=`sales-service:${randomUUID()}`;
  for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose});
  const boundaries=await Promise.all(capabilities.map(async (capability,index)=>({key:`${guard}:${index}`,boundary:(await primePurchaseBoundary(database,'enforced',`${guard}:${index}`,{companyId:actor.companyId,capability,purpose}))!})));await runPurchaseBoundary(database,boundaries.flatMap(item=>item.boundary.before));
  const finance=await salesServiceProductFinanceSource(database,actor.companyId),before=await product(database,actor,id),beforeMoney=await salesServiceProductMoneySource(database,actor.companyId,id);
  let result:{id:string;version:number};let captured:Awaited<ReturnType<typeof createSalesServiceProductInTransaction>>['money']=null;
  if(originalReceipt){const replay=await replayCommand<{id:string;version:number}>(database,actor,key,operation,id,input);if(!replay||!before||JSON.parse(before).item_type!=='service'||JSON.parse(before).tracking_mode!=='none')throw changed();result=replay;}
  else{
   if(!finance.effective)throw new ApiError(409,'COMMERCE_SETUP_REQUIRED','Prepare and independently approve service Sales posting defaults first.');if(before||beforeMoney.length)throw changed();
   const created=await createSalesServiceProductInTransaction(database,actor,input,key);result=created.result;captured=created.money;
   if(!matches(await product(database,actor,id),actor,input,id)||!captured||!salesServiceProductMoneyMatches(await salesServiceProductMoneySource(database,actor.companyId,id),actor.companyId,id,captured))throw changed();
  }
  if(result.id!==id||result.version!==1)throw changed();const savedProduct=await product(database,actor,id),savedMoney=await salesServiceProductMoneySource(database,actor.companyId,id),savedReceipt=await receipt(database,actor,key,id);if(!savedReceipt)throw changed();
  const bornReplay=await replayCommand<{id:string;version:number}>(database,actor,key,operation,id,input);if(!bornReplay||bornReplay.id!==id||bornReplay.version!==1||savedReceipt!==await receipt(database,actor,key,id))throw changed();
  const native=JSON.parse(savedReceipt) as {request_hash:string;result_json:string},nativeResult=JSON.parse(native.result_json) as {id?:unknown;version?:unknown};if(!native.request_hash||nativeResult.id!==id||nativeResult.version!==1)throw changed();
  await runPurchaseBoundary(database,boundaries.flatMap(item=>[...item.boundary.after,clearWorkflowCommandAssertions(database, item.key)]));await flushFinanceDeferredEffects(database);
  if(savedProduct!==await product(database,actor,id)||savedReceipt!==await receipt(database,actor,key,id)||JSON.stringify(savedMoney)!==JSON.stringify(await salesServiceProductMoneySource(database,actor.companyId,id))||finance.image!==(await salesServiceProductFinanceSource(database,actor.companyId)).image)throw changed();
  if(originalReceipt&&(before!==savedProduct||JSON.stringify(beforeMoney)!==JSON.stringify(savedMoney)))throw changed();
  if(!originalReceipt&&(!matches(savedProduct,actor,input,id)||!captured||!salesServiceProductMoneyMatches(savedMoney,actor.companyId,id,captured)))throw changed();
  if(authorityImage(current)!==authorityImage(await authority(database,actor,true)))throw new ApiError(403,'QUEUED_AUTHORITY_CHANGED','The original Sales product assignment changed before completion.');
  for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose});return {id,version:1};
 });}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}
