import { financeCommerceFacts } from '@erpx/collaboration-server/public/native/native-finance-commerce-facts';
import "server-only";
import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import {nativeFinanceLockEffect} from './native-finance-lock';
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
export function CommerceReturnsFinanceFacts(db:SqlDatabase){return {
readFinanceJournalLines1:(facts:{invoiceId:string;companyId:string;})=>nativeFinanceReadFirst<{id:string;company_id:string;kind:string;currency:string;total_minor:number;fx_rate_micros:number;debit_account_id:string;credit_account_id:string;journal_id:string;chart_id:string;status:string;base_currency:string;control_base:number}>('finance_rd_commerce_return_invoice_control', [facts.invoiceId,facts.companyId], db),
readFinanceJournalLines2:(facts:{incoming:boolean;control:string;id:string;returnId:string;})=>nativeFinanceReadFirst<{transaction_total:number;base_total:number}>('finance_rd_commerce_return_transaction_total', [facts.incoming,facts.control,facts.id,facts.returnId], db),
readFinanceJournalLines3:(facts:{journal_id:string;})=>nativeFinanceReadAll<{account_id:string;transaction_amount:number;base_amount:number}>('finance_rd_commerce_return_journal_lines', [facts.journal_id], db),
prepareFinanceInvoices1:(facts:{id:string;})=>nativeFinanceLockEffect('finance_lock_invoice_rowu', [facts.id], db),
prepareFinanceJournalLines1:(facts:{baseDebit:number;baseCredit:number;id:string;ordinal:number;accountId:string;companyId:string;})=>financeCommerceFacts(db,facts.companyId).baseCarry({baseDebit:facts.baseDebit,baseCredit:facts.baseCredit,id:facts.id,ordinal:facts.ordinal,accountId:facts.accountId}),
guardRule2:(facts:{key:string;guardId:string;values:string[];})=>nativeFinanceGuard('finance_guard_commerce_return_balanced', facts.key, facts.guardId, facts.values)
};}
