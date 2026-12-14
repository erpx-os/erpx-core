import 'server-only';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {lockWorkOperationsSettlementSources} from '@erpx/operations-server/public/work-package-obligation-sources';
import {lockWorkCalendarSettlementSources} from '@erpx/work-projection-server/public/work-calendar-package-obligation-sources';
import {COLLABORATION_LOCK_WORK_PACKAGE_OBLIGATIONS,nativeCollaborationLock} from './native-collaboration-lock';
import {nativeOwnerReadAll} from './native-owner-read';
import {projectSocialSourceReadLocks} from '@erpx/projects-server/public/social-purchase-sources';
import {socialPmsSourceReadLocks} from '@erpx/pms-server/public/social-source-facts';
import {messagingFileSettlementSourceLocks} from '@erpx/files-server/public/messaging-file-settlements';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockWorkCollaborationPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);
 await (await nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_PACKAGE_OBLIGATIONS)).run();
 await lockWorkOperationsSettlementSources(database);await lockWorkCalendarSettlementSources(database);await database.batch([await projectSocialSourceReadLocks(database),socialPmsSourceReadLocks(database),messagingFileSettlementSourceLocks(database)]);sources.set(database,companyId);
}
/** Only native sources prove ownership. A task/project/PMS source belonging to
 * another product keeps that owner; shared Inbox notices are not all Work. */
export async function workCollaborationPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 owner.assertActiveTransaction(database);if(sources.get(database)!==input.companyId)throw Error('WORK_COLLABORATION_OBLIGATION_SOURCE_REQUIRED');
 if(input.moduleId!=='collaboration'||!['work','work-social','work-messages','work-routines'].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error('WORK_COLLABORATION_OBLIGATION_SCOPE_REQUIRED');
  const facts=(await nativeOwnerReadAll<{kind:string;id:string;version:number;state:string;image:unknown;pending:boolean}>(database,input.companyId,'work_package_obligation_facts',[input.companyId,input.packageId,input.now,input.now])).results;
 const revision=createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest('hex');
 return {companyId:input.companyId,packageId:input.packageId,moduleId:'collaboration',observedAt:input.now,revision,outstanding:facts.filter(fact=>fact.pending).length};
}
