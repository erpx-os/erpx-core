import {salesPricingPurchaseControls} from '@erpx/sales-server/adapters/pricing-purchases';
import {salesPricingCurrency,salesPricingProducts} from "@erpx/commerce-server/public/sales-order-sources";
import {salesPricingCustomers} from "@erpx/finance-server/public/sales-customer-sources";
import {createSalesPricingApplication} from "@erpx/sales-server/application/pricing";
import type {SalesPricingInput} from "@erpx/sales-server/domain/pricing";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import 'server-only';
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";


import {createPriceListApplication,type PriceListRepository} from '@erpx/sales-server/application/price-lists';
import {readPriceListWorkspace} from './native-lane-30/pricing-client';
import {nativeSalesReadRows} from './native-sales-read';
type Row=Record<string,string|number|null>;
function access(actor:WorkContext){requirePermission(actor,'commerce.read');requirePermission(actor,'commerce.sales');}
function application(actor:WorkContext,provided?:SqlDatabase){let resource:Promise<SqlDatabase>|null=provided?Promise.resolve(provided):null;const database=()=>resource??=holdingResources(actor.holdingId).then(x=>x.write);return createPriceListApplication({companyScope:!actor.branchId&&!actor.departmentId,authorize:()=>access(actor),canApprove:hasPermission(actor,'commerce.approve'),repository:async()=>repository(await database(),actor)});}
function repository(write:SqlDatabase,actor:WorkContext):PriceListRepository{return {
 async workspace(){const [products,customers,settings]=await Promise.all([
 salesPricingProducts(write,actor),
 salesPricingCustomers(write,actor),
 salesPricingCurrency(write,actor),
 ]);const native=await readPriceListWorkspace(actor);return {lists:native.lists as Row[],items:native.items as Row[],products:products.results,customers:customers.results,settings};},
};}
async function translated<Result>(action:()=>Promise<Result>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export function pricingWorkspace(actor:WorkContext){return translated(async()=>{const database=(await holdingResources(actor.holdingId)).write,purchase=await salesPricingPurchaseControls(database,actor),view=await application(actor,database).workspace();return {...view,...(purchase?{purchase}: {})};});}
export async function resolveSalesPricing(actor:WorkContext,input:SalesPricingInput){
 const application=createSalesPricingApplication({
 async list(input){if(input.priceListId)return (await nativeSalesReadRows<Row>('sales_rd_pricing_list_active_by_id',[input.priceListId,actor.companyId,actor.companyId,input.orderDate,input.orderDate,input.partyId]))[0]??null;
 return (await nativeSalesReadRows<Row>('sales_rd_pricing_list_active',[actor.companyId,actor.companyId,input.orderDate,input.orderDate,input.partyId,input.partyId]))[0]??null;},
 async items(id,productIds){if(!productIds.length)return [];
 const distinct=[...new Set(productIds)];
 if(distinct.length>500||distinct.some(productId=>!productId||productId.includes(',')))throw new ApiError(503,'SALES_NATIVE_READ_UNAVAILABLE','The native Sales read service is unavailable.');
 return nativeSalesReadRows<Row>('sales_rd_pricing_items_by_list_products',[id,distinct.join(',')]);}
 });try{return await application(input);}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}
}

