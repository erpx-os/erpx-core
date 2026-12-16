import 'server-only';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {executeNativeAll} from '@erpx/platform-runtime-server/public/native-plan';
import {nativeLegalPackageObligationPlan} from './native-legal-package-obligations';
import {nativeLegalLock} from './native-legal-lock';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockLegalPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await nativeLegalLock(database, 'legal_lock_package_obligations').run();sources.set(database,companyId);}
/** Company-wide raw retained obligations; never derive a zero from a viewer's
 * purchase, membership, release or Work projection. Content stays owner-private.
 * The statement is planned by the native Legal owner and executed on the
 * caller's unit, so the read still observes uncommitted effects under the
 * source locks. */
export async function legalPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error('LEGAL_PACKAGE_OBLIGATION_SOURCE_REQUIRED');if(input.moduleId!=='legal'||input.packageId!=='legal'||input.packageVersion!==1||!input.companyId||!Number.isSafeInteger(input.now)||input.now<0)throw Error('LEGAL_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
 const plan=await nativeLegalPackageObligationPlan(input.companyId,input.now);
 const facts=(await executeNativeAll(database, plan)).results;
 return {companyId:input.companyId,packageId:input.packageId,moduleId:'legal',observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest('hex'),outstanding:facts.length};
}
