import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';


import type { JournalPlan } from '@erpx/finance-server/application/journal';
import { financeJournalPlanning } from '@erpx/collaboration-server/public/native/native-finance-journal-planning';
import type { JournalInput } from '@erpx/finance-server/domain/finance';
import { createJournalPreparation } from '@erpx/finance-server/application/journal';
import { createEnsurePeriod } from '@erpx/finance-server/application/period-policy';
import { createFunctionalFx } from '@erpx/finance-server/application/functional-fx';
import { createJournalSchema, type FinanceRow } from '@erpx/finance-server/domain/finance';
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {companyRates} from '@erpx/finance-server/public/company-money-rates';
import { requireFinanceMoneyScale } from "@erpx/finance-server/public/finance-money-policy";
export async function confirmedFunctionalFx(write: SqlDatabase, actor: WorkContext, currency: string, baseCurrency: string, date: string) { return createFunctionalFx({ rates: (companyId) => companyRates(write, companyId), error: (...args) => new ApiError(...args) })(actor, currency, baseCurrency, date); }
async function ensurePeriod(write: SqlDatabase, actor: WorkContext, periodId: string, entryDate: string, allowClosing = false) { return createEnsurePeriod({ error: (...args) => new ApiError(...args), period: (companyId, periodId) => nativeFinanceReadFirst<FinanceRow>('finance_rd_engine_period',[periodId, companyId],write), coveredDate: async (companyId, date) => !!await nativeFinanceReadFirst('finance_rd_journal_closed_period_cover',[companyId,date],write) })(actor, periodId, entryDate, allowClosing); }
export async function prepareJournal(write: SqlDatabase, actor: WorkContext, input: z.infer<typeof createJournalSchema>, key: string, status: "draft" | "posted" = "draft") { const plan = await journalPreparation(write)(actor, input, key, status); return journalStatements(write, actor, input, key, status, plan); }
export function journalPreparation(write: SqlDatabase) {
    return createJournalPreparation({ error: (...args) => new ApiError(...args), now: Date.now, chart: (companyId, chartId) => nativeFinanceReadFirst<{
            id: string;
            base_currency: string;
        }>('finance_rd_active_chart_base_currency',[chartId, companyId],write), period: (actor, periodId, date) => ensurePeriod(write, actor, periodId, date), moneyScale: (companyId, currency) => requireFinanceMoneyScale(write, companyId, currency), functionalFx: (actor, currency, baseCurrency, date) => confirmedFunctionalFx(write, actor, currency, baseCurrency, date), accounts: async (companyId, chartId, accountIds) => (await nativeFinanceReadAll<{ id: string }>('finance_rd_journal_active_account_ids',[companyId, chartId, accountIds.join(',')],write)).results, openingExists: async (companyId, chartId) => !!await nativeFinanceReadFirst('finance_rd_opening_journal_exists',[companyId,chartId],write) });
}
export async function journalStatements(write: SqlDatabase, actor: WorkContext, input: JournalInput, key: string, status: "draft" | "posted", plan: JournalPlan) {
    const { fx, accountIds, journalId, number, now, values, preparedFxEvidence } = plan;
    const guards: SqlStatement[] = [
        nativeFinanceGuard('finance_guard_journal_open_period', key, "posting-period", [input.periodId, actor.companyId, input.entryDate, input.entryDate]),
        nativeFinanceGuard('finance_guard_posting_chart_active', key, "posting-chart", [input.chartId, actor.companyId]),
        ...(input.isOpening ? [nativeFinanceGuard('finance_guard_opening_journal_absent', key, "opening-balance", [actor.companyId, input.chartId])] : []),
        ...accountIds.map((accountId, index) => nativeFinanceGuard('finance_guard_journal_posting_account', key, `posting-account-${index}`, [accountId, actor.companyId, input.chartId])),
    ];
    const steps: SqlStatement[] = [...guards,
        await financeJournalPlanning(write, actor.companyId, actor.userId).journal({ journalId, companyId: actor.companyId, chartId: input.chartId, periodId: input.periodId, number, entryDate: input.entryDate, currency: input.currency, fx, sourceType: input.sourceType, sourceId: input.sourceId ?? null, memo: input.memo, isOpening: input.isOpening, status, now, userId: actor.userId }),
        ...await Promise.all(values.map(async (l, index) => await financeJournalPlanning(write, actor.companyId, actor.userId).line({ journalId, id: `${journalId}-${index}`, accountId: l.accountId, description: l.description ?? "", debit: l.debit, credit: l.credit, baseDebit: l.baseDebit, baseCredit: l.baseCredit, dimensions: l.dimensions ?? {}, ordinal: index }))),
    ];
    // Owner adapters consume these exact retained amounts; public journal results
    // and command receipts keep their existing shape.
    return { steps, guards, preparedLines: values, preparedFxEvidence, result: plan.result };
}
