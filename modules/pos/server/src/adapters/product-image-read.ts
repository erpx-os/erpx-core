import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {privateFileDenialAuthoritySourceLocks} from '@erpx/identity-access-server/public/private-file-denial-authority';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {companyPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-boundary-client';
import {posImageProductSourceLocks,posImageProductSourceImage} from '@erpx/commerce-server/public/pos-images-facts';
import {attachmentPrivateReadSourceLocks,attachmentReadSource,requirePrivateAttachmentReaderCurrent} from '@erpx/files-server/public/private-attachment-reads';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {requirePosPurchased} from '@erpx/pos-server/adapters/purchase-boundary';
import {requirePosImageSource} from '@erpx/pos-server/adapters/pos-image-source';
import {nativePosProductImageLock,nativePosProductImageReadStatement} from './native-pos-core-statement';

const identity=(actor:WorkContext)=>JSON.stringify(actor);
function changed(){return new ApiError(409,'POS_IMAGE_READ_CHANGED','The product image, original POS scope or current account changed while its private bytes were read.');}
async function image(database:SqlDatabase,companyId:string,imageId:string){
 return nativePosProductImageReadStatement(database,companyId,imageId);
}
/** The specialized POS endpoint consumes and checksums its complete bytes in
 * the original application. Keep its source and successful audit inside one
 * fresh owned unit, including when Commercial enforcement is disabled. */
export async function withPosProductImageRead<Result>(owner:SqlDatabase,actor:WorkContext,imageId:string,read:(database:SqlDatabase)=>Promise<Result>):Promise<Result>{
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'POS_IMAGE_READ_TRANSACTION_REQUIRED','Private product images require their fresh complete source-leased read transaction.');
 const context=identity(actor);
 return owner.transaction(async database=>{
  const purchase=companyPurchaseReadLocks(database,actor.companyId),imageLock=await nativePosProductImageLock(database,actor.companyId);
  await lockPackageSettlementSources(database);
  await database.batch([imageLock,posImageProductSourceLocks(database),attachmentPrivateReadSourceLocks(database),...privateFileDenialAuthoritySourceLocks(database)]);
  await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(purchase.slice(1));
  await requirePosPurchased(database,actor);
  const source=await requirePosImageSource(database,actor,imageId),before=await image(database,actor.companyId,imageId),product=await posImageProductSourceImage(database,actor.companyId,source.product_id),file=await attachmentReadSource(database,actor.companyId,source.attachment_link_id);
  if(!before||!product||!file)throw changed();
  const result=await read(database);
  await flushFinanceDeferredEffects(database);
  if(identity(actor)!==context)throw changed();
  try{await requirePrivateAttachmentReaderCurrent(database,actor);}catch(error){if(error instanceof ApiError&&error.code==='ATTACHMENT_FILE_READ_CHANGED')throw changed();throw error;}
  await requirePosPurchased(database,actor);await requirePosImageSource(database,actor,imageId);
  if(await image(database,actor.companyId,imageId)!==before||await posImageProductSourceImage(database,actor.companyId,source.product_id)!==product||(await attachmentReadSource(database,actor.companyId,source.attachment_link_id))?.witness!==file.witness)throw changed();
  return result;
 });
}
