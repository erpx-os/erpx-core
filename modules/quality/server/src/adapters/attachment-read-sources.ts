import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {commerceQualityAttachmentReadSourceLocks} from '@erpx/commerce-server/public/quality-attachment-read-sources';
import {nativeQualityPlanFirst,nativeQualityLock} from './native-quality-read';
import {QUALITY_LOCK_ATTACHMENT_READ_SOURCES} from './native-quality-lock';

export function isQualityAttachmentReadTarget(target:string){return target==='quality_hold'||target==='inventory_quality_hold'||target==='inventory_quality_spec';}
export async function qualityAttachmentReadSourceLocks(database:SqlDatabase){return [
 ...commerceQualityAttachmentReadSourceLocks(database),
 ...await nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES,database),
];}
/** Full current evidence and captured specification supplement the deliberately
 * stable purchase lineage. Optional legacy origin remains optional, without
 * upgrading a manual hold into an included Sales/Supply source. */
export function qualityAttachmentReadSourceImage(database:SqlDatabase,companyId:string,target:string,id:string){
 if(!isQualityAttachmentReadTarget(target))throw new Error('QUALITY_FILE_SOURCE_TARGET_REQUIRED');
 return nativeQualityPlanFirst<string>(target==='inventory_quality_spec'?'quality_rd_attachment_image_spec':'quality_rd_attachment_image_hold',[id,companyId],database,'image');
}
