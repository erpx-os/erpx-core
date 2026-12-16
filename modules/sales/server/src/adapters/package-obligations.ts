import 'server-only';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {salesCommerceSettlementSourceReadLocks} from '@erpx/commerce-server/public/sales-package-sources';
import {crmFinanceSourceReadLocks} from '@erpx/finance-server/public/crm-purchase-sources';
import {nativeSalesLock,nativeSalesReadAll} from './native-sales-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockSalesPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch([...salesCommerceSettlementSourceReadLocks(database),...crmFinanceSourceReadLocks(database)]);await (await nativeSalesLock('sales_lock_package_obligations',[],database)).run();sources.set(database,companyId);}
export function assertSalesPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error('SALES_PACKAGE_OBLIGATION_SOURCE_REQUIRED');}
/** Native sources, including failed lineage and provider uncertainty. Shared
 * customer identities and approved historical price books are retained records,
 * rather than an invented perpetual clearing obligation.
 * S4 plan-only exemption (retire.sales.plan-package-settlement): both
 * settlement kinds stay on caller-unit plan transport
 * (nativeSalesReadAll on the locked transaction database). Pool
 * row transport (nativeSalesReadRows) would miss own-writes and held
 * source locks, and its 500-row cap would truncate these unbounded
 * UNION ALL facts, corrupting the revision hash and outstanding
 * count. Never add these kinds to READ_EXECUTE_KINDS without an
 * in-transaction native transport; see the settlement pin in
 * native_lane_30/read_execute.rs. */
export async function readSalesPackageSettlementFacts(database:SqlDatabase,_companyId:string,selection:'sales'|'ecommerce'){
 const kind=selection==='ecommerce'?'sales_rd_package_settlement_ecommerce':'sales_rd_package_settlement_sales';
 return (await nativeSalesReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>(kind,[_companyId],database)).results;
}
export async function salesPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertSalesPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=='sales'||input.packageId!=='sales'||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error('SALES_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
 const facts=await readSalesPackageSettlementFacts(database,input.companyId,'sales');
 return {companyId:input.companyId,packageId:input.packageId,moduleId:'sales',observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest('hex'),outstanding:facts.filter(fact=>fact.pending).length};
}
