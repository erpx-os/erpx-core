import 'server-only';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {holdingPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-boundary-client';
import {attachmentPrivateReadSourceLocks} from '@erpx/files-server/public/private-attachment-reads';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import type {PortalActor} from '@erpx/legal-server/domain/portal';
import {legalPortalSnapshotSourceImage} from '@erpx/legal-server/adapters/portal-purchases';
import {nativeLegalLock,LEGAL_LOCK_PORTAL_SOURCES} from './native-legal-lock';


/** The complete list and optional selected detail share one owned source
 * snapshot and audit commit. No private source image leaves this continuation. */
export async function withLegalPortalSnapshotRead<Result>(owner:SqlDatabase,actor:PortalActor,read:(database:SqlDatabase)=>Promise<Result>,assertCurrent?:()=>Promise<void>){
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'LEGAL_PORTAL_READ_TRANSACTION_REQUIRED','Shared Legal collections require their fresh owned read.');
 const context=JSON.stringify(actor);
 return owner.transaction(async database=>{
  const purchases=holdingPurchaseReadLocks(database);
  await database.batch([purchases[0],nativeLegalLock(database, LEGAL_LOCK_PORTAL_SOURCES),attachmentPrivateReadSourceLocks(database)]);
  await lockScheduledFeatureSources(database);await database.batch(purchases.slice(1));
  const before=await legalPortalSnapshotSourceImage(database,actor),result=await read(database);
  await flushFinanceDeferredEffects(database);
  if(JSON.stringify(actor)!==context||await legalPortalSnapshotSourceImage(database,actor)!==before)throw new ApiError(409,'LEGAL_SHARE_CHANGED','The shared Legal collection changed.');
  if(assertCurrent)await assertCurrent();
  return result;
 });
}
