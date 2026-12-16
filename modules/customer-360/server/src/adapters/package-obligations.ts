import 'server-only';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {executeNativeAll,executeNativeRun} from '@erpx/platform-runtime-server/public/native-plan';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {assertPortalAuthorityPackageObligationSources} from '@erpx/customer-authority-server/public/package-obligations';
import {LK_PORTAL_ACTIONS_SOURCE,nativeC360LockStatement,nativeC360ReadStatement} from './native-customer-360-read';
const sources=new WeakMap<SqlDatabase,string>();type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
export async function lockPortalCustomerPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);assertPortalAuthorityPackageObligationSources(owner,database,companyId);await executeNativeRun(database,await nativeC360LockStatement(LK_PORTAL_ACTIONS_SOURCE,[]));sources.set(database,companyId);}
/** Native synchronous staff notifications/outbox are retained evidence, not a
 * claimed external-provider send. Original actions have no external callback. */
export async function portalCustomerPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error('PORTAL_CUSTOMER_PACKAGE_OBLIGATION_SOURCE_REQUIRED');assertPortalAuthorityPackageObligationSources(owner,database,input.companyId);if(input.packageId!=='sales-portal'||input.packageVersion!==1||input.moduleId!=='customer_360'||!Number.isSafeInteger(input.now)||input.now<0)throw Error('PORTAL_CUSTOMER_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
  const facts=(await executeNativeAll<{kind:string;id:string;fact:unknown;pending:boolean|null}>(database,await nativeC360ReadStatement('c360_rd_portal_package_obligations',[input.companyId]))).results;return {companyId:input.companyId,packageId:input.packageId,moduleId:'customer_360',observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest('hex'),outstanding:facts.filter(row=>row.pending!==false).length};
}
