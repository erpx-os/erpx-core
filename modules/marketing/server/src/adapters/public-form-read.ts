import 'server-only';
import {createHash} from 'node:crypto';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {marketingCreativeSourceReadLocks,marketingCreativeSourceImage} from '@erpx/files-server/public/marketing-creative';
import {marketingPresentationReferences} from '@erpx/marketing-server/domain/presentation';
import {nativeMarketingLock,nativeMarketingReadFirst} from './native-marketing-read';

async function image(database:SqlDatabase,id:string,submissionKey?:string){
 const form=await nativeMarketingReadFirst<{company_id:string;status:string;configuration_json:string;image:string}>('public-form-image-form',{assetId:id},database);
 if(!form)return null;
 // Inactive/non-consented forms retain the original reader's 404. There is
 // no reason to resolve a retired form's supporting presentation first.
 if(form.status!=='active'||JSON.parse(form.configuration_json).consentRequired!==true)return createHash('sha256').update(form.image).digest('hex');
 const refs=marketingPresentationReferences(form.configuration_json),contentRef=refs.contentAssetId?await nativeMarketingReadFirst<{image:string}>('public-form-image-content',{assetId:refs.contentAssetId,companyId:form.company_id},database):null,
 content=contentRef?.image??null,
 creative=refs.mediaPublicationId?await marketingCreativeSourceImage(database,form.company_id,refs.mediaPublicationId,refs.contentAssetId!):null,
 receiptRef=submissionKey?await nativeMarketingReadFirst<{image:string}>('public-form-image-receipt',{companyId:form.company_id,assetId:id,submissionKey},database):null,
 receipt=receiptRef?.image??null;
 return createHash('sha256').update(JSON.stringify([form.image,content,creative,receipt])).digest('hex');
}
/** Anonymous tenant reads have no staff role to inherit. Own a fresh source
 * snapshot, keep exact consent/publication/receipt rules in the original
 * reader, then recheck after all effects before exposing the presentation. */
export async function withPublicMarketingFormRead<Result>(owner:SqlDatabase,id:string,submissionKey:string|undefined,read:(database:SqlDatabase)=>Promise<Result>):Promise<Result>{
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'FORM_READ_TRANSACTION_REQUIRED','Public form presentation requires its fresh owned read transaction.');
 return owner.transaction(async database=>{
  await lockPackageSettlementSources(database);
  await database.batch([await nativeMarketingLock('marketing-lock-public-form-read',{},database),...marketingCreativeSourceReadLocks(database)]);
  await lockScheduledFeatureSources(database);
  const before=await image(database,id,submissionKey),result=await read(database);
  await flushFinanceDeferredEffects(database);
  if(await image(database,id,submissionKey)!==before)throw new ApiError(409,'FORM_READ_CHANGED','The approved form or public creative changed during its presentation. Reload the form.');
  if(JSON.stringify(await read(database))!==JSON.stringify(result))throw new ApiError(409,'FORM_READ_CHANGED','The approved form presentation changed. Reload the form.');
  return result;
 });
}
