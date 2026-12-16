import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeCommerceReadFirst} from './native-commerce-read';
import {COMMERCE_LOCK_INVENTORY_ATTACHMENT_SOURCES,nativeCommerceLock} from './native-commerce-lock';
/** Query-free native leases. Only actual Inventory FKs select these private
 * point images; they cannot grant Commerce collections or source ownership. */
export function inventoryAttachmentCommerceSourceLocks(database:SqlDatabase){return nativeCommerceLock(COMMERCE_LOCK_INVENTORY_ATTACHMENT_SOURCES,database);}
export async function inventoryAttachmentCommerceSourceImage(database:SqlDatabase,input:{companyId:string;warehouseIds:readonly string[];productIds:readonly string[];receiptId:string|null}){
 const warehouses=await nativeCommerceReadFirst<string>('commerce_rd_inventory_attachment_warehouses',[input.companyId,JSON.stringify(input.warehouseIds)],database);
 const products=await nativeCommerceReadFirst<string>('commerce_rd_inventory_attachment_products',[input.companyId,JSON.stringify(input.productIds)],database);
 const stock=await nativeCommerceReadFirst<string>('commerce_rd_inventory_attachment_stock',[input.companyId,JSON.stringify(input.warehouseIds),JSON.stringify(input.productIds)],database);
 const receipt=input.receiptId?await nativeCommerceReadFirst<{image:string;journal_id:string|null}>('commerce_rd_inventory_attachment_receipt',[input.companyId,input.receiptId],database):null;
 return {image:JSON.stringify([warehouses,products,stock,receipt?.image??null]),journalId:receipt?.journal_id??null};
}
