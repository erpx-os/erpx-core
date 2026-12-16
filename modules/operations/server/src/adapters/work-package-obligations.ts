import 'server-only';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {lockWorkApprovalSettlementSources} from '@erpx/workflow-server/public/work-package-obligation-sources';
import {lockWorkSocialSettlementSources} from '@erpx/collaboration-server/public/work-package-obligation-sources';
import {lockWorkOperationsSettlementSources} from '@erpx/operations-server/adapters/work-package-obligation-sources';
import {nativeOperationsReadAll} from './native-operations-read';
import {nativeOperationsLock} from './native-operations-plan';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockWorkOperationsPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await lockWorkOperationsSettlementSources(database);await lockWorkApprovalSettlementSources(database);await lockWorkSocialSettlementSources(database);await nativeOperationsLock('operations_lock_command_receipts',database).run();sources.set(database,companyId);}
/** The obligation facts union is owner-planned: the native registry owns the
 *  exact composed literal (the ten obligation arms and their owner-planned
 *  receipt/project/social predicates); the caller runs it on its already-open
 *  unit with the unchanged `[company, package, now, now]` bind. */
export async function workOperationsPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error('WORK_OPERATIONS_OBLIGATION_SOURCE_REQUIRED');
 if(input.moduleId!=='operations'||!['work','work-routines','work-social'].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error('WORK_OPERATIONS_OBLIGATION_SCOPE_REQUIRED');
 const facts=(await nativeOperationsReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>('operations_rd_work_operations_package_obligations',[input.companyId,input.packageId,input.now,input.now],database)).results;
 const revision=createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest('hex');
 return {companyId:input.companyId,packageId:input.packageId,moduleId:'operations',observedAt:input.now,revision,outstanding:facts.filter(fact=>fact.pending).length};
}
