import 'server-only';
import {createHash} from 'node:crypto';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {companyPurchaseReadLocks,readPurchasedAccesses,checkPurchasedCapability} from '@erpx/commercial-server/public/purchase-command-boundary';
import {manufacturingPostingCommerceReadLocks} from '@erpx/commerce-server/public/manufacturing-posting-setup-sources';
import {manufacturingPostingInventorySourceLocks} from '@erpx/inventory-server/public/manufacturing-posting-setup-sources';
import {requireManufacturingPostingFinanceAuthority,manufacturingPostingFinanceReadLocks,manufacturingPostingProfileReferenceSnapshot} from '@erpx/finance-server/public/manufacturing-posting-setup';
import {manufacturingPostingSourceReadLocks} from '@erpx/manufacturing-server/adapters/posting-setup-sources';
import {nativeManufacturingReadAll,planLockEffects} from './native-manufacturing-read';
import type {ManufacturingPostingProfilesView} from '@erpx/manufacturing-server/domain/posting-profiles';
type NativeProfile={id:string;company_id:string;chart_id:string;currency:string;inventory_account_id:string;wip_account_id:string;labor_account_id:string;overhead_account_id:string;scrap_account_id:string;status:'draft'|'approved'|'rejected'|'retired';version:number;created_by:string;source:string};
const capabilities=['manufacturing.materials','manufacturing.costs','inventory.stock-core','finance.production-costing'] as const;
function authorityImage(actor:WorkContext){return JSON.stringify([actor.holdingId,actor.companyId,actor.branchId,actor.departmentId,actor.userId,actor.assignmentId,actor.role,actor.authority??null,actor.iam]);}
async function owner(actor:WorkContext){const db=(await holdingResources(actor.holdingId)).write;if(!isTransactionalSqlDatabase(db))throw new ApiError(503,'TRANSACTION_REQUIRED','Production profile continuation requires its owned Holding transaction.');return db;}
const unavailable=(companyId:string,unavailableReason:ManufacturingPostingProfilesView['unavailableReason']):ManufacturingPostingProfilesView=>({companyId,available:false,contextKey:null,canPrepare:false,unsupportedExistingMapping:false,currency:null,chartId:null,charts:[],accounts:[],profiles:[],unavailableReason});
export async function manufacturingPostingProfiles(actor:WorkContext):Promise<ManufacturingPostingProfilesView>{
 if(actor.beta||actor.scope.kind!=='holding'||actor.branchId||actor.departmentId||!hasPermission(actor,'finance.read'))return unavailable(actor.companyId,'authority-required');
 return (await owner(actor)).transaction(async database=>{
  const purchase=companyPurchaseReadLocks(database,actor.companyId);
  await database.batch([purchase[0]]);
  await database.batch(manufacturingPostingCommerceReadLocks(database));
  await database.batch(await planLockEffects([...manufacturingPostingSourceReadLocks(database,false),...manufacturingPostingInventorySourceLocks(database),...manufacturingPostingFinanceReadLocks(database)]));
  await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);
  const current=await requireManufacturingPostingFinanceAuthority(database,actor,'finance.read'),access=await readPurchasedAccesses(database,'enforced',actor.companyId,capabilities);
  if(!capabilities.every(capability=>access[capability].history))return unavailable(actor.companyId,'purchase-required');
  const refs=await manufacturingPostingProfileReferenceSnapshot(database,actor),rows=(await nativeManufacturingReadAll<NativeProfile>('accounting-profiles-source',{companyId:actor.companyId},database)).results,active=capabilities.every(capability=>access[capability].newWork),settle=capabilities.every(capability=>access[capability].settleExisting),supported=refs.state.configured&&!refs.state.unsupportedExistingMapping&&refs.rows.chart.some(row=>row.id===refs.state.chartId&&row.status==='active'),canReview=hasPermission(current,'finance.approve');
  const final=await requireManufacturingPostingFinanceAuthority(database,actor,'finance.read');if(authorityImage(current)!==authorityImage(final))throw new ApiError(409,'MANUFACTURING_POSTING_CONTEXT_CHANGED','Current Company Finance authority changed.');for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose:'history'});
  return {companyId:actor.companyId,available:true,contextKey:createHash('sha256').update(JSON.stringify([authorityImage(current),refs.image,rows.map(row=>row.source)])).digest('hex'),canPrepare:supported&&active&&hasPermission(current,'finance.write'),unsupportedExistingMapping:refs.state.unsupportedExistingMapping,currency:supported?'THB':null,chartId:refs.state.chartId,
   charts:refs.rows.chart.filter(row=>row.id===refs.state.chartId||rows.some(profile=>profile.chart_id===row.id)).map(row=>({id:row.id,name:row.name,baseCurrency:row.base_currency})),accounts:refs.rows.account.filter(row=>rows.some(profile=>[profile.inventory_account_id,profile.wip_account_id,profile.labor_account_id,profile.overhead_account_id,profile.scrap_account_id].includes(row.id))||row.chart_id===refs.state.chartId&&row.status==='active'&&row.control_kind==='none'&&['asset','liability','expense','other_expense'].includes(row.category)).map(row=>({id:row.id,chartId:row.chart_id,code:row.code,name:row.name,category:row.category,currency:row.currency,controlKind:row.control_kind,status:row.status})),
   profiles:rows.map(row=>({id:row.id,status:row.status,version:Number(row.version),chartId:row.chart_id,currency:row.currency,inventoryAccountId:row.inventory_account_id,wipAccountId:row.wip_account_id,laborAccountId:row.labor_account_id,overheadAccountId:row.overhead_account_id,scrapAccountId:row.scrap_account_id,canApprove:canReview&&row.created_by!==actor.userId&&row.status==='draft'&&active&&supported&&row.chart_id===refs.state.chartId&&row.inventory_account_id===refs.state.inventoryAccountId,canReject:canReview&&row.created_by!==actor.userId&&row.status==='draft'&&settle,canRetire:canReview&&row.created_by!==actor.userId&&row.status==='approved'&&settle})),unavailableReason:refs.state.unsupportedExistingMapping?'unsupported-existing-mapping':!refs.state.configured?'posting-mapping-required':null};
 });
}
