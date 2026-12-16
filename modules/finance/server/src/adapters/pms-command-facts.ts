import { financePostingGuard, financeReferenceOptions, type Lane4Actor } from './native-lane-4/client';
import { nativePmsFinanceFacts } from '@erpx/collaboration-server/public/native/native-pms-finance-facts';
import "server-only";
import {nativeFinanceLockEffect} from './native-finance-lock';
import {nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
export function pmsFinanceFacts(db: SqlDatabase, actor: Lane4Actor = {}) {
    return {
        readFinanceAccounts: (facts: {
            companyId: string;
        }) => financeReferenceOptions('accounts', facts.companyId, actor),
        readFinanceCharts: (facts: {
            companyId: string;
        }) => financeReferenceOptions('charts', facts.companyId, actor),
        readFinanceParties: (facts: {
            companyId: string;
        }) => financeReferenceOptions('parties', facts.companyId, actor),
        readReceiptAllocationCredits: (facts: {
            companyId: string; propertyId: string; branchId: string;
            chartId: string; currency: string; receivableAccountId: string;
            advanceAccountId: string;
            postings: Array<{entryId: string; date: string; journalId: string}>;
        }) => nativeFinanceReadAll<{entryId: string; amount: string}>('finance_rd_pms_receipt_credits',[JSON.stringify(facts.postings),facts.companyId,facts.chartId,facts.currency,facts.propertyId,facts.receivableAccountId,facts.advanceAccountId,facts.propertyId,facts.branchId],db).then(r=>r.results),
        readFinanceJournalLines: (facts: {
            id: string;
        }) => nativeFinanceReadAll<{
            account_id: string;
            debit: number;
            credit: number;
        }>('finance_rd_pms_journal_lines',[facts.id],db).then(r=>r.results),
        readFinanceBankTransactions: (facts: {
            companyId: string;
            bank: string;
            currency: string;
        }) => nativeFinanceReadAll<{
            id: string;
            transaction_date: string;
            external_id: string;
            amount_minor: number;
            currency: string;
            version: number;
        }>('finance_rd_pms_bank_transactions',[facts.companyId, facts.bank, facts.currency],db).then(r=>r.results),
        readFinanceCharts2: (facts: {
            chartId: string;
            companyId: string;
            currency: string;
        }) => financePostingGuard('chart_active', facts.companyId, actor, { id: facts.chartId, currency: facts.currency }),
        readFinanceAccounts2: (facts: {
            id: string;
            companyId: string;
            chartId: string;
            currency: string;
        }) => nativeFinanceLockEffect('finance_lock_accounts_category_rows', [facts.id,facts.companyId,facts.chartId,facts.currency], db).first<{category:string}>(),
        readFinanceAccounts3: (facts: {
            account: string;
            companyId: string;
            chartId: string;
            currency: string;
        }) => nativeFinanceReadFirst<Record<string,unknown>>('finance_rd_pms_revenue_account',[facts.account, facts.companyId, facts.chartId, facts.currency],db),
        readFinanceAccounts4: (facts: {
            id: string;
            companyId: string;
            chartId: string;
            currency: string;
        }) => financePostingGuard('account_liability', facts.companyId, actor, { id: facts.id, chartId: facts.chartId, currency: facts.currency }),
        readFinancePeriods: (facts: {
            companyId: string;
            date: string;
            date2: string;
        }) => nativeFinanceLockEffect('finance_lock_periods_open_rows', [facts.companyId,facts.date,facts.date2], db).raw<{id:string}>(),
        insertFinanceParties: (facts: {
            party: string;
            companyId: string;
            fact2: string;
            name: string;
            currency: string;
            now: number;
            now2: number;
        }) => nativePmsFinanceFacts(db, facts.companyId).party([facts.party, facts.companyId, facts.fact2, facts.name, facts.currency, facts.now, facts.now2]).then(s => s.run()),
        insertFinanceInvoices: (facts: {
            id: string;
            companyId: string;
            party: string;
            fact3: string;
            businessDate: string;
            fact5: string;
            currency: string;
            fact7: number;
            tax: number;
            total: number;
            currentDue: number;
            receivable: string;
            revenue: string;
            tax2: string;
            id2: string;
            fact15: "paid" | "posted";
            fact16: string | null;
            userId: string;
            approvedBy: string | null;
            now: number;
            now2: number;
            now3: number;
        }) => nativePmsFinanceFacts(db, facts.companyId).invoice([facts.id, facts.companyId, facts.party, facts.fact3, facts.businessDate, facts.fact5, facts.currency, facts.fact7, facts.tax, facts.total, facts.currentDue, facts.receivable, facts.revenue, facts.tax2, facts.id2, facts.fact15, facts.fact16, facts.userId, facts.approvedBy, facts.now, facts.now2, facts.now3]).then(s => s.run()),
        insertFinancePayments: (facts: {
            id: string;
            companyId: string;
            party: string;
            fact3: "refund" | "receipt";
            fact4: string;
            businessDate: string;
            currency: string;
            amount: number;
            fact8: string;
            fact9: string | null;
            userId: string;
            userId2: string;
            now: number;
            now2: number;
        }) => nativePmsFinanceFacts(db, facts.companyId).payment([facts.id, facts.companyId, facts.party, facts.fact3, facts.fact4, facts.businessDate, facts.currency, facts.amount, facts.fact8, facts.fact9, facts.userId, facts.userId2, facts.now, facts.now2]).then(s => s.run()),
        deleteFinanceAllocations: (facts: {
            id: string;
            companyId: string;
        }) => nativePmsFinanceFacts(db, facts.companyId).allocationDelete([facts.id, facts.companyId]).then(s => s.run()),
        updateFinanceInvoices: (facts: {
            outstanding: number;
            outstanding2: number;
            outstanding3: number;
            outstanding4: number;
            fact4: number;
            id: string;
            companyId: string;
        }) => nativePmsFinanceFacts(db, facts.companyId).invoiceUpdate([facts.outstanding, facts.outstanding2, facts.outstanding3, facts.outstanding4, facts.fact4, facts.id, facts.companyId]).then(s => s.run()),
        insertFinanceAllocations: (facts: {
            fact0: `${string}-${string}-${string}-${string}-${string}`;
            companyId: string;
            id: string;
            id2: string;
            n: number;
            userId: string;
            fact6: number;
        }) => nativePmsFinanceFacts(db, facts.companyId).allocationInsert([facts.fact0, facts.companyId, facts.id, facts.id2, facts.n, facts.userId, facts.fact6]).then(s => s.run()),
        readFinanceParties2: (facts: {
            partyId: string;
            companyId: string;
            currency: string;
        }) => financePostingGuard('party_customer', facts.companyId, actor, { id: facts.partyId, currency: facts.currency }),
        updateFinanceBankTransactions: (facts: {
            bankTransactionId: string;
            companyId: string;
        }) => nativeFinanceLockEffect('finance_lock_bank_transactions_b_rowu', [facts.bankTransactionId,facts.companyId], db).first<{
            id: string;
            version: number;
            match_status: string;
            bank_account: string;
            currency: string;
            amount_minor: number;
            external_id: string;
            transaction_date: string;
        }>(),
        updateFinanceBankTransactions2: (facts: {
            id: string;
            matchedBankId: string;
            companyId: string;
        }) => nativePmsFinanceFacts(db, facts.companyId).bankMatch([facts.id, facts.matchedBankId]).then(s => s.run())
    };
}
