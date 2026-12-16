import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {COMMERCE_LOCK_QUALITY_ATTACHMENT_SOURCES,nativeCommerceLockContract} from './native-commerce-lock';

/** Quality reads can append their original access audit/source effects. Acquire
 * writer-safe leases before the first snapshot, including absent source rows. */
export function commerceQualityAttachmentReadSourceLocks(database:SqlDatabase){
 return nativeCommerceLockContract(COMMERCE_LOCK_QUALITY_ATTACHMENT_SOURCES,database);
}

/** Closed native source image. Only an actual reciprocal Quality-origin row
 * selects the order/return; caller source labels never select another record. */
