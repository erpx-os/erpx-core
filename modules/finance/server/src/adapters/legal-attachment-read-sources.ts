import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {financeSourceDocumentReadLeases} from '@erpx/finance-server/adapters/document-purchases';
import {nativeFinanceReadFirst} from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';
/** Retain the actual payable and its original source joins under Legal's
 * complete parent. No generic Finance or included-source mutation is granted. */
export async function legalInvoiceAttachmentSourceLocks(database:SqlDatabase,companyId:string){return [...await financeSourceDocumentReadLeases(database,companyId),nativeFinanceLockEffect('finance_lock_legal_invoice_attachment_sre',[],database)];}
export function legalInvoiceAttachmentSourceImage(database:SqlDatabase,companyId:string,id:string){return nativeFinanceReadFirst<string>('finance_rd_legal_invoice_attachment_image',[id,companyId],database);}
