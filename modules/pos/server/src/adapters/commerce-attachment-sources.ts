import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePosCommerceAttachmentImageStatement} from './native-pos-core-statement';
import {nativePosLock} from './native-pos-lock';
/** Original generic product-image fallback remains POS-owned. This private
 * witness exposes no catalog or register-management permission. */
export function commerceAttachmentPosSourceLocks(database:SqlDatabase){return nativePosLock('pos_lock_commerce_attachment_sources',database);}
export function commerceAttachmentPosSourceImage(database:SqlDatabase,companyId:string,productId:string){return nativePosCommerceAttachmentImageStatement<{image:string}>(database,companyId,productId).then(row=>row?.image??null);}
