import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {inventoryAttachmentFinanceSourceLocks,inventoryAttachmentFinanceSourceImage} from '@erpx/finance-server/adapters/inventory-attachment-sources';
import {nativeFinanceReadFirst} from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';
/** Fixed Finance-owned point witnesses selected only by the original native
 * Commerce/Procurement FKs. No Finance management purchase or IAM is granted. */
export function commerceAttachmentFinanceSourceLocks(database:SqlDatabase){return [inventoryAttachmentFinanceSourceLocks(database),nativeFinanceLockEffect('finance_lock_commerce_attachment_sre',[],database)];}
export async function commerceAttachmentFinanceSourceImage(database:SqlDatabase,input:{companyId:string;partyIds:readonly string[];invoiceIds:readonly string[];journalIds:readonly string[]}){
 const source=await nativeFinanceReadFirst<{image:string;journal_ids:string[]}>('finance_rd_commerce_attachment_image',[input.companyId,JSON.stringify(input.invoiceIds),input.companyId,JSON.stringify(input.partyIds),input.companyId],database);
 return JSON.stringify([source?.image??null,await inventoryAttachmentFinanceSourceImage(database,input.companyId,[...new Set([...input.journalIds,...(source?.journal_ids??[])])].sort())]);
}
