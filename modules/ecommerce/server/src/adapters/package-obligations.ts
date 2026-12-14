import 'server-only';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {salesCommerceSettlementSourceReadLocks} from '@erpx/commerce-server/public/sales-package-sources';
import {lockEcommerceFilePackageObligationSources,ecommerceFilePackageObligationFacts} from '@erpx/files-server/public/ecommerce-package-obligation-sources';
import {ecommerceCommerceSourceReadLocks} from '@erpx/ecommerce-server/adapters/commerce-source-locks';
import {LOCK_PACKAGE_SOURCES,ecommerceNativeLock} from './ecommerce-read-tail-r3-sources';
import {ecommerceCommerceSettlementSourcesAsync} from '@erpx/commerce-server/public/ecommerce-package-sources';
import {commercialOwnerProjectionSources as finance} from '@erpx/finance-server/public/commercial-owner-projection-sources';
import {RD_PACKAGE_OBLIGATIONS,nativeEcommerceR33Read} from './attachments-operational-facts';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockEcommercePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch([...salesCommerceSettlementSourceReadLocks(database),...ecommerceCommerceSourceReadLocks(database)]);await ecommerceNativeLock(database,LOCK_PACKAGE_SOURCES).run();await lockEcommerceFilePackageObligationSources(owner,lock);sources.set(database,companyId);}
export function assertEcommercePackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error('ECOMMERCE_PACKAGE_OBLIGATION_SOURCE_REQUIRED');}
/** Native retained facts are hashed even after closure. No purchased Work
 * projection or unrelated Sales/CRM record can manufacture a zero result. */
export async function ecommercePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertEcommercePackageObligationSources(owner,database,input.companyId);if(input.packageId!=='sales-ecommerce'||input.packageVersion!==1||input.moduleId!=='ecommerce'||!Number.isSafeInteger(input.now)||input.now<0)throw Error('ECOMMERCE_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
 const commerce=await ecommerceCommerceSettlementSourcesAsync();
 const financeSources=await finance();
 const facts=(await (await nativeEcommerceR33Read(database,RD_PACKAGE_OBLIGATIONS,{commerceProducts:commerce.products,financeParties:financeSources.finance_parties,commerceWarehouses:commerce.warehouses,commerceOrders:commerce.orders,commerceDeliveries:commerce.deliveries,commerceReturns:commerce.returns},[input.companyId])).all<{kind:string;id:string;fact:unknown;pending:boolean|null}>()).results;
 const files=await ecommerceFilePackageObligationFacts(owner,database,input.companyId);return {companyId:input.companyId,packageId:input.packageId,moduleId:'ecommerce',observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts,files})).digest('hex'),outstanding:facts.filter(row=>row.pending!==false).length+files.filter(row=>row.pending!==false).length};
}
