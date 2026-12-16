import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeCommerceReadFirst} from './native-commerce-read';
import {COMMERCE_LOCK_ORDERS_WRITER,nativeCommerceLock} from './native-commerce-lock';
/** Fixed original quote/sale identity, never a caller-supplied source label. */
export function crmAttachmentOrderSourceLocks(database:SqlDatabase){return nativeCommerceLock(COMMERCE_LOCK_ORDERS_WRITER,database);}
export function crmAttachmentOrderSourceImage(database:SqlDatabase,companyId:string,id:string){return nativeCommerceReadFirst<string>('commerce_rd_crm_order_source_image',[id,companyId],database);}
