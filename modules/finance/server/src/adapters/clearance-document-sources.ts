import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFinanceReadFirst} from './native-finance-read';
export function clearanceFinanceDocument(db:SqlDatabase,companyId:string,id:string,kind:'invoice'|'journal'){return nativeFinanceReadFirst<{status:string;label:string}>(kind==='invoice'?'finance_rd_clearance_invoice_document':'finance_rd_clearance_journal_document',[id,companyId],db);}
