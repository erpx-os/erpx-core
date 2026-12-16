import {
  financeAgingBalancesNative,
  financeInvoicesPageNative,
  financeOverviewCountsNative,
} from './native-lane-2/client';
import {nativeFinanceReadStatement,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';

import { financeInvoiceListNative } from './native-lane-7/client';


import { requireFinanceDocumentHistory } from "@erpx/finance-server/adapters/document-purchases";
import { salesInvoiceLines } from "@erpx/finance-server/adapters/sales-lines";

import { createFinanceResourcePolicy } from '@erpx/finance-server/application/access';

import { createFinanceReads } from '@erpx/finance-server/application/finance-reads';
import { financeChartListNative } from './native-lane-6/client';

import { type FinanceRow } from '@erpx/finance-server/domain/finance';
import { readListPage } from "@erpx/work-projection-server/public/list-page";

import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { ApiError } from "@erpx/platform-runtime-server/public/http";

export async function resources(actor:WorkContext,readOnly=false){createFinanceResourcePolicy({error:(...args)=>new ApiError(...args),hasPermission})(actor,readOnly);return holdingResources(actor.holdingId);}
export async function getInvoice(actor: WorkContext, invoiceId: string, provided?:SqlDatabase) { const db=provided??(await holdingResources(actor.holdingId)).write;await requireFinanceDocumentHistory(db,actor,"invoice",invoiceId);return financeReadService(db).getInvoice(actor,invoiceId); }
export function financeReadService(provided?:SqlDatabase,historyOnly=false) {
    let pending: Promise<SqlDatabase> | undefined;
    let currentActor: WorkContext | undefined;
    const db = (actor: WorkContext) => pending ??= provided ? (createFinanceResourcePolicy({error:(...args)=>new ApiError(...args),hasPermission})(actor,true),Promise.resolve(provided)) : resources(actor, true).then(r => r.write);
    return createFinanceReads({ financeChartListNative, error: (...args) => new ApiError(...args), authorize: requirePermission, ready: async (actor) => { currentActor = actor; await db(actor); }, currentLines: async (companyId, id, revision) => salesInvoiceLines(await pending!, currentActor!, companyId, id, revision), reportCharts: async (actor) => (await nativeFinanceReadAll<{
            id: string;
        }>('finance_rd_invoice_report_charts', [actor.companyId], await db(actor))).results, reportChart: async (actor, id) => !!await nativeFinanceReadFirst('finance_rd_invoice_chart_exists', [id, actor.companyId], await db(actor)), reportPeriod: async (actor, id) => !!await nativeFinanceReadFirst('finance_rd_invoice_period_exists', [id, actor.companyId], await db(actor)), reportPeriodDates: async (actor, id) => nativeFinanceReadFirst<{
            start_date: string;
            end_date: string;
        }>('finance_rd_invoice_period_dates', [id, actor.companyId], await db(actor)), trialRows: async ({ actor, periodId, chartId, dates, options }) => {
            const write = await db(actor);
            const period = periodId || null, chart = chartId || null, from = dates.startDate || null, to = dates.endDate || null;
            return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_trial_balance',[actor.companyId, period, period, Boolean(options.excludeYearClose), chart, chart, from, from, to, to], write)).results;        },
        invoices: async (facts) => financeInvoiceListNative(facts.actor, facts.limit),
        workInvoices: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_work_rows',[actor.companyId],write)).results; },
        invoice: async (facts) => {
            const { invoiceId, actor } = facts;
            const write = await db(actor);
            return nativeFinanceReadFirst<FinanceRow>('finance_rd_invoice2_invoice_snapshot', [invoiceId, actor.companyId], await db(actor));
        },
        invoiceAllocations: async (facts) => {
            const { invoiceId, actor } = facts;
            const write = await db(actor);
            return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice2_invoice_allocations', [invoiceId, actor.companyId], await db(actor))).results;
        },
        lineHistory: async (facts) => { const { invoiceId, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_line_history', [invoiceId, actor.companyId], await db(actor))).results; },
        thaiDocuments: async (facts) => { const { invoiceId, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_thai_documents', [invoiceId, actor.companyId], await db(actor))).results; },
        payment: async (facts) => {
            const { paymentId, actor } = facts;
            const write = await db(actor);
            return nativeFinanceReadFirst<FinanceRow>('finance_rd_invoice_payment_point',[paymentId,actor.companyId],write);
        },
        paymentAllocations: async (facts) => {
            const { paymentId, actor } = facts;
            const write = await db(actor);
            return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice2_payment_allocations', [paymentId, actor.companyId], await db(actor))).results;
        },
        paymentReversal: async (facts) => { const { paymentId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_invoice_payment_reversal', [paymentId], await db(actor)); },
        openPeriods: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_open_period_list', [actor.companyId], write)).results; },
        confirmInvoices: async (facts) => { if(historyOnly)return [];
            const { actor, payment } = facts;
            const write = await db(actor);
            return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_open_invoices', [actor.companyId, payment.party_id, payment.currency, payment.kind === "receipt" ? "receivable" : "payable", payment.settlement_invoice_id ?? null, payment.settlement_invoice_id ?? null], await db(actor))).results;
        },
        matchingBankRows: async (facts) => { if(historyOnly)return [];
            const { actor, payment } = facts;
            const write = await db(actor);
            return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice2_bank_candidates', [actor.companyId, payment.bank_account, payment.currency, payment.kind === "receipt" ? payment.amount_minor : -(Number(payment.amount_minor) - Number(payment.withheld_minor ?? 0)), payment.payment_date], await db(actor))).results;
        },
        fxAccounts: async (facts) => { if(historyOnly)return [];
            const { payment, actor } = facts;
            const write = await db(actor);
            return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice2_bank_accounts', [payment.bank_account, actor.companyId], await db(actor))).results;
        },
        workspaceAccounts: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_workspace_accounts',[actor.companyId],write)).results; },
        workspaceParties: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_workspace_parties', [actor.companyId], write)).results; },
        workspacePeriods: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_open_periods', [actor.companyId], await db(actor))).results; },
        statement: async (facts) => { const { id, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_invoice2_bank_statement', [id, actor.companyId], await db(actor)); },
        statementRows: async (facts) => { const { id, actor, page } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_statement_rows', [id, actor.companyId, (page - 1) * 30], write)).results; },
        agingBalances: async (facts) => financeAgingBalancesNative(facts.actor, facts.asOf, facts.kind, facts.chartId),
        financeOverviewCounts: async (actor) => financeOverviewCountsNative(actor),
        invoicesPage: async (actor, query) => financeInvoicesPageNative(actor, query),
        bankWorkspace: async (actor, query) => {
            const write = await db(actor);
            const statementArgs = [actor.companyId, query?.chart ?? '', query?.chart ?? ''];
            const transactionArgs = [...statementArgs, query?.view ?? '', query?.q ?? '', query?.q ?? ''];
            const paged = !!query && query.print !== '1';
            const [accounts, statements, transactions, payments, selectedTransaction] = await Promise.all([
                !query || query.new === '1' ? (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_asset_accounts',[actor.companyId],write)) : { results: [] as FinanceRow[] },
                paged ? (async () => {
                    const plan = await nativeFinanceReadStatement('finance_rd_invoice_bank_statements_paged', statementArgs);
                    return readListPage<FinanceRow & {
                        id: string;
                        page_key: string;
                    }>(write, { sql: plan.sql, args: [...plan.values], cursor: query.statementCursor, descending: true, scope: [actor.companyId, 'bank-statements', query?.chart ?? ''] }).then(page => ({ results: page.items, page }));
                })() : nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_bank_statements', statementArgs, write).then(result => ({ ...result, page: null })),
                paged ? (async () => {
                    const plan = await nativeFinanceReadStatement('finance_rd_invoice_bank_transactions_paged', transactionArgs);
                    return readListPage<FinanceRow & {
                        id: string;
                        page_key: string;
                    }>(write, { sql: plan.sql, args: [...plan.values], cursor: query.transactionCursor, descending: true, scope: [actor.companyId, 'bank-transactions', query?.chart ?? '', query?.view ?? '', query?.q ?? ''] }).then(page => ({ results: page.items, page }));
                })() : nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_bank_transactions', transactionArgs, write).then(result => ({ ...result, page: null })),
                !query || query.match ? nativeFinanceReadAll<FinanceRow>('finance_rd_invoice_released_payments',[actor.companyId],write) : { results: [] as FinanceRow[] },
                query?.match ? nativeFinanceReadFirst<FinanceRow>('finance_rd_bank_transaction_statement',[query.match,actor.companyId],write) : null,
            ]);
            return { accounts: accounts.results, statements: statements.results, statementPage: statements.page, transactions: transactions.results, transactionPage: transactions.page, payments: payments.results, selectedTransaction };
        } });
}
