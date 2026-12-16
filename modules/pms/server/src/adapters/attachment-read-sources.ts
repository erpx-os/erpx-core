import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePmsLockStatement,nativePmsReadFirst} from './native-pms-read';
type PmsAttachmentReadTarget='pms_property'|'pms_room_type'|'pms_guest'|'pms_reservation'|'pms_stay'|'pms_task'|'pms_lost_property';
export function isPmsAttachmentReadTarget(target:string):target is PmsAttachmentReadTarget{return ['pms_property','pms_room_type','pms_guest','pms_reservation','pms_stay','pms_task','pms_lost_property'].includes(target);}
/** Query-free leases cover the original property/record scope before the
 * private byte reader takes its first data snapshot. No PMS authority is added. */
export function pmsAttachmentReadSourceLocks(database:SqlDatabase){return nativePmsLockStatement('pms_lock_attachment_read_sources',[],database);}
/** The image SQL is planned in Rust and run on the caller's already-open read
 * unit, so the caller's source lease is observed; no TypeScript SQL remains. */
export function pmsAttachmentReadSourceImage(database:SqlDatabase,companyId:string,target:PmsAttachmentReadTarget,id:string){
 const kind=target==='pms_property'?'pms_rd_attachment_property_image':'pms_rd_attachment_record_image';
 return nativePmsReadFirst<{image:string}>(kind,[id,companyId],database).then(row=>row?.image??null);
}
