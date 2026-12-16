import { financePayrollOwner } from '@erpx/collaboration-server/public/native/native-finance-payroll-owner';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFinanceReadAll,nativeFinanceReadFirst,nativeFinanceGuard} from './native-finance-read';
export function payrollFinanceFacts(database: SqlDatabase) {
    return { readPayrollPostingOptionsChartsperiodsmappingsgroups(companyId: string) { return nativeFinanceReadAll<Record<string, unknown>>('finance_rd_book_active_charts',[companyId],database); },
        readPayrollPostingOptionsChartsperiodsmappingsgroups2(companyId: string) { return nativeFinanceReadAll<Record<string, unknown>>('finance_rd_payroll_open_period_list',[companyId],database); },
        readPayrollPostingOptionsAccounts(companyId: string, chartIds: string[]) { return nativeFinanceReadAll<Record<string, unknown>>('finance_rd_payroll_accounts_by_charts',[companyId,JSON.stringify(chartIds)],database); },
        readResolvePayrollPostPeriods(companyId: string, dateHint: string, dateHint2: string) {
            return nativeFinanceReadAll<{
                id: string;
                start_date: string;
            }>('finance_rd_payroll_post_periods',[companyId,dateHint,dateHint2],database);
        },
        readResolvePayrollPostNext(companyId: string, period_end: string) {
            return nativeFinanceReadAll<{
                id: string;
                start_date: string;
            }>('finance_rd_payroll_post_next',[companyId,period_end],database);
        },
        readResolvePayrollPostEffect(companyId: string, entryDate: string, entryDate2: string) {
            return nativeFinanceReadAll<{
                id: string;
                start_date: string;
            }>('finance_rd_payroll_post_effect',[companyId,entryDate,entryDate2],database);
        },
        readSavePayrollAccountMappingChart(chartId: string, companyId: string) {
            return nativeFinanceReadFirst<{
                id: string;
                base_currency: string;
            }>('finance_rd_payroll_chart_base_currency',[chartId,companyId],database);
        },
        readSavePayrollAccountMappingAccounts(companyId: string, chartId: string, ids: string[]) {
            return nativeFinanceReadAll<{
                id: string;
                currency: string;
                category: string;
            }>('finance_rd_payroll_mapping_accounts',[companyId,chartId,JSON.stringify(ids)],database);
        },
        readPreparePayrollAccrualValid(companyId: string, chartId: string, ids: string[]) {
            return nativeFinanceReadAll<{
                id: string;
                category: string;
                currency: string;
            }>('finance_rd_payroll_accrual_accounts',[companyId,chartId,JSON.stringify(ids)],database);
        },
        readCreatePaymentBatchInvoice(sourceId: string, companyId: string) {
            return nativeFinanceReadFirst<{
                id: string;
                status: string;
                currency: string;
                total_minor: number;
                legal_name: string;
            }>('finance_rd_payroll_payment_batch_invoice',[sourceId, companyId], database);
        },
        readCreatePaymentBatchBank(bankAccountId: string, companyId: string, currency: string) { return nativeFinanceReadFirst<Record<string, unknown>>('finance_rd_payroll_batch_bank_account',[bankAccountId,companyId,currency],database); },
        guard185(commandId: string, value: "supplier-payment-reservation", sourceId: string) { return nativeFinanceGuard('finance_guard_payroll_supplier_instruction', commandId, value, [sourceId]); },
        stageCreatePaymentBatchEffect(now: number, sourceId: string, companyId: string) { return financePayrollOwner(database, companyId).invoiceVersion({ now, sourceId, companyId }); },
        readConfirmPaymentBatchPosting(source_id: string, companyId: string) {
            return nativeFinanceReadFirst<{
                journal_id: string;
                chart_id: string;
                pay_date: string;
            }>('finance_rd_payroll_batch_posting',[source_id,companyId],database);
        },
        readConfirmPaymentBatchPayables(journal_id: string) {
            return nativeFinanceReadAll<{
                account_id: string;
            }>('finance_rd_payroll_payables',[journal_id], database);
        },
        readConfirmPaymentBatchBankAccount(bank_account_id: string | null, companyId: string, chart_id: string, currency: string) { return nativeFinanceReadFirst<Record<string, unknown>>('finance_rd_payroll_confirm_bank_account',[bank_account_id,companyId,chart_id,currency],database); },
        readConfirmPaymentBatchTransaction(bankTransactionId: string, companyId: string) {
            return nativeFinanceReadFirst<{
                id: string;
                version: number;
                amount_minor: number;
                currency: string;
                match_status: string;
                transaction_date: string;
                external_id: string;
                bank_account: string;
            }>('finance_rd_payroll_payment_batch_transaction',[bankTransactionId, companyId], database);
        },
        readConfirmPaymentBatchPeriods(companyId: string, transaction_date: string, transaction_date2: string) {
            return nativeFinanceReadAll<{
                id: string;
            }>('finance_rd_payroll_confirm_periods',[companyId,transaction_date,transaction_date2],database);
        },
        guard216(commandId: string, value: string, id: string, companyId: string, bankVersion: number, bank_account_id: string, currency: string, value2: number, confirmationRef: string) { return nativeFinanceGuard('finance_guard_payroll_other_bank_statement_version', commandId, value, [id, companyId, bankVersion, bank_account_id, currency, value2, confirmationRef]); },
        stageConfirmPaymentBatchEffect2(id: string, id2: string, bankVersion: number, companyId: string) { return financePayrollOwner(database, companyId).bankMatch({ id, id2, bankVersion }); } };
}
