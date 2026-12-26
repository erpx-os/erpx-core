import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {commerceAttachmentFinanceSourceLocks,commerceAttachmentFinanceSourceImage} from '@erpx/finance-server/public/commerce-attachment-sources';
import {commerceAttachmentStockSourceLocks,commerceAttachmentStockSourceImage} from '@erpx/inventory-server/public/commerce-attachment-sources';
import {commerceAttachmentPosSourceLocks,commerceAttachmentPosSourceImage} from '@erpx/pos-server/public/commerce-attachment-sources';
import { nativeCommerceReadFirst } from './native-commerce-read';
import { COMMERCE_LOCK_ATTACHMENT_SOURCES, nativeCommerceLockContract } from './native-commerce-lock';
const targets=['purchase_order','purchase_receipt','commerce_order','commerce_order_delivery','commerce_fulfillment','commerce_return','product'] as const;
type CommerceAttachmentReadTarget=typeof targets[number];
export function isCommerceAttachmentReadTarget(target:string):target is CommerceAttachmentReadTarget{return (targets as readonly string[]).includes(target);}
/** Query-free source leases, never a Company advisory/data observation. */
export function commerceAttachmentReadSourceLocks(database:SqlDatabase){return [...nativeCommerceLockContract(COMMERCE_LOCK_ATTACHMENT_SOURCES,database),...commerceAttachmentFinanceSourceLocks(database),commerceAttachmentStockSourceLocks(database),commerceAttachmentPosSourceLocks(database)];}
type Native={image:string;order_id:string;party_id:string;invoice_ids:string[];journal_ids:(string|null)[];order_line_ids:string[];fulfillment_line_ids:string[];lot_ids:string[]};
/** Aliases select their actual original physical owner, not a claimed source
 * label. Every original kind/Company/record decision remains in the full policy. */
export async function commerceAttachmentReadSourceImage(database:SqlDatabase,actor:WorkContext,target:CommerceAttachmentReadTarget,id:string):Promise<string|null>{
 const companyId=actor.companyId,readActor={userId:actor.userId,companyId:actor.companyId,assignmentId:actor.assignmentId};
 if(target==='product'){
  const product=await nativeCommerceReadFirst<string>('commerce_rd_attachment_product_image',[id,companyId],database,readActor);
  return product?JSON.stringify([product,await commerceAttachmentPosSourceImage(database,companyId,id)]):null;
 }
 const kind=target==='purchase_order'||target==='purchase_receipt'?'commerce_rd_attachment_source_image_purchase':target==='commerce_order'?'commerce_rd_attachment_source_image_order':target==='commerce_order_delivery'?'commerce_rd_attachment_source_image_delivery':target==='commerce_fulfillment'?'commerce_rd_attachment_source_image_fulfillment':'commerce_rd_attachment_source_image_return';
 const source=await nativeCommerceReadFirst<Native>(kind,[id,companyId],database,readActor);
 if(!source)return null;
 return JSON.stringify([source.image,await commerceAttachmentFinanceSourceImage(database,{companyId,partyIds:[source.party_id],invoiceIds:source.invoice_ids,journalIds:source.journal_ids.filter((value):value is string=>!!value)}),await commerceAttachmentStockSourceImage(database,{companyId,orderLineIds:source.order_line_ids,fulfillmentLineIds:source.fulfillment_line_ids,lotIds:source.lot_ids})]);
}
