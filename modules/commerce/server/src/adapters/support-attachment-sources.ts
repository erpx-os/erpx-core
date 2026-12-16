import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeCommerceReadFirst} from './native-commerce-read';
import {COMMERCE_LOCK_ORDERS_WRITER,nativeCommerceLock} from './native-commerce-lock';
/** The existing Helpdesk ticket's actual order FK, including its native
 * version and customer identity. This does not grant Commerce collection read. */
export function supportOrderAttachmentSourceLocks(database:SqlDatabase){return nativeCommerceLock(COMMERCE_LOCK_ORDERS_WRITER,database);}
export function supportOrderAttachmentSourceImage(database:SqlDatabase,companyId:string,id:string){return nativeCommerceReadFirst<string>('commerce_rd_support_order_source_image',[id,companyId],database);}
