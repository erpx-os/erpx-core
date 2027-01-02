import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {procurementAttachmentCommerceSourceLocks,procurementAttachmentCommerceSourceImage} from '@erpx/commerce-server/public/procurement-attachment-sources';
import {commerceAttachmentFinanceSourceImage} from '@erpx/finance-server/public/commerce-attachment-sources';
import {procurementCommerceSourceReadLocks} from '@erpx/procurement-server/adapters/commerce-source-locks';
import {nativeProcurementReadFirst} from './native-procurement-read';
const targets=['procurement_rfq','supplier_bill_match'] as const;
type ProcurementAttachmentReadTarget=typeof targets[number];
export function isProcurementAttachmentReadTarget(target:string):target is ProcurementAttachmentReadTarget{return (targets as readonly string[]).includes(target);}
export async function procurementAttachmentReadSourceLocks(database:SqlDatabase){return [...procurementAttachmentCommerceSourceLocks(database),...(await procurementCommerceSourceReadLocks(database))];}
type Native={image:string;warehouse_id:string|null;product_ids:string[];supplier_ids:string[];order_id:string|null;invoice_id:string|null;receipt_ids:string[]};
export async function procurementAttachmentReadSourceImage(database:SqlDatabase,actor:WorkContext,target:ProcurementAttachmentReadTarget,id:string){
 const companyId=actor.companyId;
 const source=await nativeProcurementReadFirst<Native>(target==='procurement_rfq'?'procurement_rd_attachment_rfq_source_image':'procurement_rd_attachment_bill_source_image',[id,companyId],database);
 if(!source)return null;
 return JSON.stringify([source.image,await procurementAttachmentCommerceSourceImage(database,{actor,warehouseId:source.warehouse_id,productIds:source.product_ids,orderId:source.order_id,receiptIds:source.receipt_ids}),await commerceAttachmentFinanceSourceImage(database,{companyId,partyIds:[...new Set(source.supplier_ids)].sort(),invoiceIds:source.invoice_id?[source.invoice_id]:[],journalIds:[]})]);
}
