import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeInventoryReadFirst} from './native-inventory-read';
import {INVENTORY_LOCK_COMMERCE_ATTACHMENT_STOCK_SOURCES,nativeInventoryLockStatement} from './native-inventory-lock';
export function commerceAttachmentStockSourceLocks(database:SqlDatabase){return nativeInventoryLockStatement(INVENTORY_LOCK_COMMERCE_ATTACHMENT_STOCK_SOURCES,database);}
/** Actual persisted line IDs originate in the Commerce owner. A source label
 * cannot manufacture a reservation, receipt allocation or lot relationship.
 * Owner-native read: planned by `RD_COMMERCE_ATTACHMENT_STOCK_IMAGE` and
 * executed on the caller's unit; this module carries no SQL for it. */
export function commerceAttachmentStockSourceImage(database:SqlDatabase,input:{companyId:string;orderLineIds:readonly string[];fulfillmentLineIds:readonly string[];lotIds:readonly string[]}){
  return nativeInventoryReadFirst<{image:string}>(
    'inventory_rd_commerce_attachment_stock_image',
    [JSON.stringify(input.fulfillmentLineIds),input.companyId,JSON.stringify(input.lotIds),JSON.stringify(input.orderLineIds)],
    database,
  ).then(row=>row?.image??null);
}
