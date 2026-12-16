import 'server-only';
import {nativeFinanceLock} from './native-finance-lock';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {assertSalesPackageObligationSources} from '@erpx/sales-server/public/package-obligations';
import {assertSalesInventoryPackageObligationSources} from '@erpx/inventory-server/public/sales-package-obligations';
import {nativeFinanceReadAll} from './native-finance-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockSalesFinancePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch(await nativeFinanceLock('finance_lock_invoices_sales_share', [], database));sources.set(database,companyId);}
/** Exact Sales-owned invoice/payment/return/physical-disposal lineage. A pooled
 * bank or unrelated customer balance is not assigned to Sales by an input label.
 * Missing, reversed, mixed or uncertain source effects remain unresolved. */
export async function readSalesFinanceSettlementFacts(database:SqlDatabase,companyId:string,selection:'sales'|'ecommerce'){
 return (await nativeFinanceReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>(selection==='ecommerce'?'finance_rd_sales_ecommerce_package_obligations':'finance_rd_sales_package_obligations',[companyId],database)).results;
}
export async function salesFinancePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error('SALES_FINANCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED');assertSalesPackageObligationSources(owner,database,input.companyId);assertSalesInventoryPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=='finance'||input.packageId!=='sales'||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error('SALES_FINANCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
 const facts=await readSalesFinanceSettlementFacts(database,input.companyId,'sales');
 return {companyId:input.companyId,packageId:input.packageId,moduleId:'finance',observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest('hex'),outstanding:facts.filter(fact=>fact.pending).length};
}
