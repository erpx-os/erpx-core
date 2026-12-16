import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePosWrite} from './native-owner-write';
import {nativePosAttachmentBackfillImagesStatement} from './native-pos-core-statement';
export function attachmentMigrationpos(database:SqlDatabase){return {
readBackfillSpecializedAttachmentsImages(){return nativePosAttachmentBackfillImagesStatement(database);},
stageBackfillSpecializedAttachmentsEffect13(setId:string,linkId:string,attachmentId:string,checksum:string,id:string){return nativePosWrite('attach_stagebackfillspecializedattachmentseffect13_5',[setId,linkId,attachmentId,checksum,id]);}
};}
