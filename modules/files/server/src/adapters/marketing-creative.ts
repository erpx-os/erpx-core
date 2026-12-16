import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {createHash} from 'node:crypto';
import {nativeFilesGuard} from "./native-files-command";
import {nativeFilesRead} from './native-files-command';
import {FILES_LOCK_MARKETING_CREATIVE_SOURCES,FILES_LOCK_MARKETING_PUBLICATION_SHARE,nativeFilesLock,nativeFilesLockContract} from './native-files-lock';
export function prepareMarketingCreativeGuards(db:SqlDatabase,key:string,companyId:string,publicationId:string,assetId:string):SqlStatement[]{return [nativeFilesLock(FILES_LOCK_MARKETING_PUBLICATION_SHARE,db,[publicationId,companyId]),nativeFilesGuard('files_guard_marketing_media',key,'form-media',[publicationId,companyId,assetId])];}
export function approvedMarketingCreative(db:SqlDatabase,companyId:string,publicationId:string,assetId:string){return nativeFilesRead<{id:string;alt_text:string;revision:number;derivative_media_type:string}>('RD_FILES_MARKETING_CREATIVE',[publicationId,publicationId,companyId,assetId],db,companyId);}
/** Form presentation is a read of the actual reviewed public creative, not a
 * staff file authorization. Lease its complete native relation before the
 * form reader's first snapshot; the private image never leaves the server. */
export function marketingCreativeSourceReadLocks(db:SqlDatabase):SqlStatement[]{return nativeFilesLockContract(FILES_LOCK_MARKETING_CREATIVE_SOURCES,db);}
export async function marketingCreativeSourceImage(db:SqlDatabase,companyId:string,publicationId:string,assetId:string){
 const image=await nativeFilesRead<string>('RD_FILES_MARKETING_IMAGE',[publicationId,companyId,assetId],db,companyId);
 return image===null?null:createHash('sha256').update(image).digest('hex');
}
