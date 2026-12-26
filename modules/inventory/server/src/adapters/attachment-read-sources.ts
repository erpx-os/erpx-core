import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {inventoryAttachmentCommerceSourceLocks,inventoryAttachmentCommerceSourceImage} from '@erpx/commerce-server/public/inventory-attachment-sources';
import {inventoryAttachmentFinanceSourceLocks,inventoryAttachmentFinanceSourceImage} from '@erpx/finance-server/public/inventory-attachment-sources';
import {qualityPurchaseSourceReadLocks} from '@erpx/quality-server/public/purchase-sources';
import {attachmentLotImage,attachmentQualityImage} from './native-scoped-field';
import {nativeInventoryLock,nativeInventoryReadFirst} from './native-inventory-read';
const targets=['stock_count','inventory_stock_count','stock_transfer','inventory_transfer','inventory_transit','landed_cost','inventory_lot'] as const;
type InventoryAttachmentReadTarget=typeof targets[number];
export function isInventoryAttachmentReadTarget(target:string):target is InventoryAttachmentReadTarget{return (targets as readonly string[]).includes(target);}
/** Every statement is a query-free lease, before any advisory lock or business
 * snapshot. Native child/lot rows and real Commerce/Finance FKs stay fenced. */
export async function inventoryAttachmentReadSourceLocks(database:SqlDatabase){
 const receipts=await nativeInventoryLock('inventory_lock_count_source_receipts',[],database);
 const inventory=await nativeInventoryLock('inventory_lock_attachment_read_sources',[],database);
 return [...receipts,inventoryAttachmentCommerceSourceLocks(database),...await qualityPurchaseSourceReadLocks(database),...inventory,inventoryAttachmentFinanceSourceLocks(database)];}
type Native={image:string;warehouse_ids:string[];product_ids:string[];lot_ids:string[];journal_ids:(string|null)[];receipt_id:string|null;quality_hold_id?:string|null};
const imageKind=(target:InventoryAttachmentReadTarget)=>target==='stock_count'||target==='inventory_stock_count'?'inventory_rd_attachment_image_stock_count':target==='landed_cost'?'inventory_rd_attachment_image_landed_cost':target==='inventory_lot'?'inventory_rd_attachment_image_lot':target==='inventory_transit'?'inventory_rd_attachment_image_transit':'inventory_rd_attachment_image_transfer';
/** Fixed owner image for one attachment source target. */
async function inventoryAttachmentImage(database:SqlDatabase,actor:WorkContext,target:InventoryAttachmentReadTarget,id:string){
 return nativeInventoryReadFirst<Native>(imageKind(target),[id,actor.companyId],database);
}
/** Full private native identity, children and actual linked point observations.
 * Missing optional legacy relations are absence witnesses, never new grants. */
export async function inventoryAttachmentReadSourceImage(database:SqlDatabase,actor:WorkContext,target:InventoryAttachmentReadTarget,id:string){
 const companyId=actor.companyId;
 const native=await inventoryAttachmentImage(database,actor,target,id);if(!native)return null;
 const lotImage=await attachmentLotImage(database,companyId,native.lot_ids);
 const commerce=await inventoryAttachmentCommerceSourceImage(database,{actor,warehouseIds:native.warehouse_ids,productIds:native.product_ids,receiptId:native.receipt_id});
 const journals=[...new Set([...native.journal_ids,commerce.journalId].filter((value):value is string=>!!value))].sort();
 const finance=await inventoryAttachmentFinanceSourceImage(database,companyId,journals);
 const quality=native.quality_hold_id?await attachmentQualityImage(database,id,companyId):null;
 const manufacturing=target==='stock_count'||target==='inventory_stock_count'?(await nativeInventoryReadFirst<{image:string}>('inventory_rd_attachment_manufacturing_count_image',[id,companyId],database))?.image??null:null;
 return JSON.stringify([native.image,lotImage,commerce.image,finance,quality,manufacturing]);
}
