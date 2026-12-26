import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeCommerceReadFirst} from './native-commerce-read';
import {COMMERCE_LOCK_INVENTORY_ATTACHMENT_SOURCES,nativeCommerceLock} from './native-commerce-lock';
/** Query-free native leases. Only actual Inventory FKs select these private
 * point images; they cannot grant Commerce collections or source ownership. */
export function inventoryAttachmentCommerceSourceLocks(database:SqlDatabase){return nativeCommerceLock(COMMERCE_LOCK_INVENTORY_ATTACHMENT_SOURCES,database);}
export async function inventoryAttachmentCommerceSourceImage(database:SqlDatabase,input:{actor:WorkContext;warehouseIds:readonly string[];productIds:readonly string[];receiptId:string|null}){
 const companyId=input.actor.companyId,readActor={userId:input.actor.userId,companyId:input.actor.companyId,assignmentId:input.actor.assignmentId};
 const warehouses=await nativeCommerceReadFirst<string>('commerce_rd_inventory_attachment_warehouses',[companyId,JSON.stringify(input.warehouseIds)],database,readActor);
 const products=await nativeCommerceReadFirst<string>('commerce_rd_inventory_attachment_products',[companyId,JSON.stringify(input.productIds)],database,readActor);
 const stock=await nativeCommerceReadFirst<string>('commerce_rd_inventory_attachment_stock',[companyId,JSON.stringify(input.warehouseIds),JSON.stringify(input.productIds)],database,readActor);
 const receipt=input.receiptId?await nativeCommerceReadFirst<{image:string;journal_id:string|null}>('commerce_rd_inventory_attachment_receipt',[companyId,input.receiptId],database,readActor):null;
 return {image:JSON.stringify([warehouses,products,stock,receipt?.image??null]),journalId:receipt?.journal_id??null};
}
