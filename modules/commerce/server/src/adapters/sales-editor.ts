import 'server-only';
import {randomUUID} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {checkPurchasedCapability, companyPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-command-boundary';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {salesEditorFinanceReferences,salesEditorFinanceSourceReadLocks} from '@erpx/finance-server/public/sales-editor-sources';
import {CommerceSalesFacts} from '@erpx/sales-server/public/commerce-facts';
import {commerceOwnerPricingSourceReadLocks} from '@erpx/sales-server/public/commerce-owner-sources';
import {requireCommerceCurrentAuthority} from '@erpx/commerce-server/adapters/purchase-boundary';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {isTransactionalSqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeCommerceReadAll} from './native-commerce-read';
import {COMMERCE_LOCK_SETUP_SHARE,nativeCommerceLockContract} from './native-commerce-lock';

export type SalesEditorOptions={
 currency:string;
 parties:{id:string;name:string;kind:string;status:string;currency:string}[];
 products:{id:string;sku:string;name:string;status:string;item_type:string;price_minor:number;tax_bps:number}[];
 warehouses:{id:string;name:string;status:string}[];
 nodes:[];
 priceLists:{id:string;name:string;customer_id:string|null;valid_from:string;valid_until:string}[];
 priceListItems:{price_list_id:string;product_id:string;price_minor:number;tax_bps:number}[];
};
/** Initial Sales editor content only: no order collection, supplier, stock,
 * movement, cost or private Finance snapshot is serialized to OrderEditor. */
export async function salesEditorOptions(actor:WorkContext,kind:'quote'|'sales'):Promise<SalesEditorOptions>{
 requirePermission(actor,'commerce.read');requirePermission(actor,'commerce.sales');
 const write=(await holdingResources(actor.holdingId)).write,key=`sales-editor:${randomUUID()}`,mode=await commercePackageEnforcementMode();
 if(!isTransactionalSqlDatabase(write))throw new ApiError(503,'TRANSACTION_REQUIRED','Sales editor references require their owned Holding read.');
 return write.transaction(async database=>{
 const purchase=companyPurchaseReadLocks(database,actor.companyId);
 await database.batch([purchase[0],...nativeCommerceLockContract(COMMERCE_LOCK_SETUP_SHARE,database),...salesEditorFinanceSourceReadLocks(database),...commerceOwnerPricingSourceReadLocks(database)]);
 await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(purchase.slice(1));
 const current=async()=>{await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:kind==='quote'?'sales.quotes':'sales.orders',purpose:'new-work'});await requireCommerceCurrentAuthority(database,actor,['commerce.read','commerce.sales'],null,key);await assertProductionModuleEnabled(database,actor.companyId,'sales');await assertProductionModuleEnabled(database,actor.companyId,'finance');};
 await current();
 const finance=await salesEditorFinanceReferences(database,actor.companyId);
 if(!finance)throw new ApiError(409,'COMMERCE_SETUP_REQUIRED','Prepare and independently approve service Sales posting defaults.');
 const products=await nativeCommerceReadAll<SalesEditorOptions['products'][number]>('commerce_rd_sales_editor_products',[actor.companyId],database);
 const warehouses=await nativeCommerceReadAll<SalesEditorOptions['warehouses'][number]>('commerce_rd_sales_editor_warehouses',[actor.companyId,actor.branchId,actor.branchId],database);
 const sales=CommerceSalesFacts(database),lists=(await sales.readSalesPriceLists1({companyId:actor.companyId})).results,items=(await sales.readSalesPriceListItems1({companyId:actor.companyId})).results;
 await current();
 return {currency:finance.currency,parties:finance.customers,products,warehouses,nodes:[],priceLists:lists.map(item=>({id:String(item.id),name:String(item.name),customer_id:item.customer_id===null?null:String(item.customer_id),valid_from:String(item.valid_from),valid_until:String(item.valid_until)})),priceListItems:items.map(item=>({price_list_id:String(item.price_list_id),product_id:String(item.product_id),price_minor:Number(item.price_minor),tax_bps:Number(item.tax_bps)}))};
 });
}
