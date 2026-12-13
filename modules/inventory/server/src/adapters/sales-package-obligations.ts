import {recordAttachmentVersionSourceReadLocks} from '@erpx/files-server/public/record-version-receipts';
import 'server-only';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {assertSalesPackageObligationSources} from '@erpx/sales-server/public/package-obligations';
import {salesQualitySettlementSourceReadLocks} from '@erpx/quality-server/public/sales-package-sources';
import {nativeInventoryLock,nativeInventoryReadAll} from './native-inventory-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockSalesInventoryPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch(await salesQualitySettlementSourceReadLocks(database));await database.batch(recordAttachmentVersionSourceReadLocks(database));await database.batch(await nativeInventoryLock('inventory_lock_sales_package_obligations',[],database));sources.set(database,companyId);}
export function assertSalesInventoryPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error('SALES_INVENTORY_PACKAGE_OBLIGATION_SOURCE_REQUIRED');assertSalesPackageObligationSources(owner,database,companyId);}
export async function readSalesInventorySettlementFacts(database:SqlDatabase,companyId:string,selection:'sales'|'ecommerce'){
 const kind=selection==='ecommerce'?'inventory_rd_sales_package_obligations_ecommerce':'inventory_rd_sales_package_obligations_sales';
 return (await nativeInventoryReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>(kind,[companyId],database)).results;
}
export async function salesInventoryPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertSalesInventoryPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=='inventory'||input.packageId!=='sales'||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error('SALES_INVENTORY_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
 const facts=await readSalesInventorySettlementFacts(database,input.companyId,'sales');
 return {companyId:input.companyId,packageId:input.packageId,moduleId:'inventory',observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest('hex'),outstanding:facts.filter(fact=>fact.pending).length};
}
