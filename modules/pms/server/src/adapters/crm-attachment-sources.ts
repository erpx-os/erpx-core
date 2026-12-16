import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePmsLockStatement,nativePmsReadFirst} from './native-pms-read';
/** CRM's actual guest/reservation relationship remains owned by Hotel. */
export function crmAttachmentHotelSourceLocks(database:SqlDatabase){return nativePmsLockStatement('pms_lock_crm_attachment_sources',[],database);}
export function crmAttachmentHotelSourceImage(database:SqlDatabase,companyId:string,id:string){return nativePmsReadFirst<{image:string}>('pms_rd_crm_attachment_image',[id,companyId],database).then(row=>row?.image??null);}
