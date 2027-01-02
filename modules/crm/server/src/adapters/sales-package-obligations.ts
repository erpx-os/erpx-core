import 'server-only';
import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {assertSalesPackageObligationSources} from '@erpx/sales-server/public/package-obligations';
import {crmFinanceSourceReadLocks} from '@erpx/finance-server/public/crm-purchase-sources';
import {crmHotelSourceReadLocks} from '@erpx/pms-server/public/crm-purchase-sources';
import {nativeCrmReadAll,nativeCrmLock} from './native-crm-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockSalesCRMPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await executeWithNativeEffects(database,[...crmFinanceSourceReadLocks(database),...crmHotelSourceReadLocks(database),...await nativeCrmLock('crm_lock_sales_package_obligations',[],database)],{db:database,companyId});sources.set(database,companyId);}
/** Retained customer identities are not an obligation. Actual open Sales work
 * and invalid terminal handoffs remain visible even when Work/IAM projections
 * would omit them. Hotel outcomes retain their original owner after handoff. */
export async function salesCRMPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error('SALES_CRM_PACKAGE_OBLIGATION_SOURCE_REQUIRED');assertSalesPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=='crm'||input.packageId!=='sales'||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error('SALES_CRM_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
 const facts=(await nativeCrmReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>('crm_rd_sales_package_obligations',[input.companyId],database)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:'crm',observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest('hex'),outstanding:facts.filter(fact=>fact.pending).length};
}
