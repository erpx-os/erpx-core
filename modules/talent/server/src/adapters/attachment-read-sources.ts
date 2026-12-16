import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {executeNativeFirst,nativeStatement} from '@erpx/platform-runtime-server/public/native-plan';
import {talentHirePeopleSourceReadLocks} from '@erpx/people-payroll-server/public/hire-purchase-sources';
import {nativeTalentPlan} from './native-talent-read';

export function isTalentAttachmentReadTarget(target:string){return target==='talent_candidate'||target==='talent_offer';}
export async function talentAttachmentReadSourceLocks(database:SqlDatabase){return [
 nativeStatement(database,await nativeTalentPlan('talent_rd_attachment_source_locks',[])),
 ...talentHirePeopleSourceReadLocks(database),
];}
/** Current original application ownership, branch/department, candidate
 * privacy and exact accepted-hire delivery remain private server witnesses. */
export async function talentAttachmentReadSourceImage(database:SqlDatabase,companyId:string,target:string,id:string){
 if(!isTalentAttachmentReadTarget(target))throw new Error('TALENT_FILE_SOURCE_TARGET_REQUIRED');
 const kind=target==='talent_candidate'?'talent_rd_attachment_read_candidate':'talent_rd_attachment_read_offer';
 const row=await executeNativeFirst<{image:string}>(database,await nativeTalentPlan(kind,[id,companyId]));
 return row?.image??null;
}
