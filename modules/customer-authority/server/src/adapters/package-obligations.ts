import 'server-only';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {commerceCompleteOwnerSourceReadLocks} from '@erpx/commerce-server/public/owner-source-locks';
import {lockPortalFilePackageObligationSources,portalFilePackageObligationFacts} from '@erpx/files-server/public/portal-package-obligation-sources';
import {customerPortalSourceReadLocks} from '@erpx/customer-authority-server/adapters/portal-source-locks';
import {portalSupportSourceReadLocks} from '@erpx/customer-authority-server/adapters/portal-support-sources';
import {nativeCompanyReadAll} from './native-owner-read';
import {CA_LOCK_COMMAND_LEDGER,nativeCustomerAuthorityLock} from './native-lock-plan';
const sources=new WeakMap<SqlDatabase,string>();
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
export async function lockPortalAuthorityPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await database.batch([...(await commerceCompleteOwnerSourceReadLocks(database)),...customerPortalSourceReadLocks(database),...portalSupportSourceReadLocks(database)]);await nativeCustomerAuthorityLock(database,CA_LOCK_COMMAND_LEDGER).run();await lockPortalFilePackageObligationSources(owner,lock);sources.set(database,companyId);}
export function assertPortalAuthorityPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error('PORTAL_AUTHORITY_PACKAGE_OBLIGATION_SOURCE_REQUIRED');}
export async function portalAuthorityPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){assertPortalAuthorityPackageObligationSources(owner,database,input.companyId);if(input.packageId!=='sales-portal'||input.packageVersion!==1||input.moduleId!=='customer_authority'||!Number.isSafeInteger(input.now)||input.now<0)throw Error('PORTAL_AUTHORITY_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
 const facts=(await nativeCompanyReadAll<{kind:string;id:string;fact:unknown;pending:boolean|null}>('customer_authority_rd_package_obligation_facts',[input.companyId],database,input.companyId)).results,files=await portalFilePackageObligationFacts(owner,database,input.companyId);return {companyId:input.companyId,packageId:input.packageId,moduleId:'customer_authority',observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts,files})).digest('hex'),outstanding:facts.filter(row=>row.pending!==false).length+files.filter(row=>row.pending!==false).length};
}
