import {nativeFinanceReadStatement,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import {withManufacturingInitialStockJournalRead} from '@erpx/finance-server/adapters/manufacturing-initial-stock-journal-read';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {requireFinanceDocumentHistory} from "@erpx/finance-server/adapters/document-purchases";
import { requireFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import {workflowReferenceRows} from "@erpx/finance-server/adapters/workflow-document-sources";
import { readListPage } from "@erpx/work-projection-server/public/list-page";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { accountingProfiles } from "@erpx/finance-server/public/accounting-profiles";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {financeChartListNative} from '@erpx/finance-server/public/finance';
import { createLedgerService } from '@erpx/finance-server/application/ledger';
import type { LedgerRow } from '@erpx/finance-server/domain/ledger';
export type { LedgerRow } from '@erpx/finance-server/domain/ledger';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
export async function workJournalRows(actor: WorkContext, provided?:SqlDatabase) { try { return await ledgerService(actor,provided).workJournalRows(); } catch (error) { if (error instanceof ApiError && error.code === "PACKAGE_REQUIRED") return []; throw error; } }
export async function journalDetail(actor: WorkContext, id: string, provided?:SqlDatabase) { return withManufacturingInitialStockJournalRead(actor,id,database=>ledgerService(actor,database,id).journalDetail(id),provided); }
function ledgerService(actor: WorkContext,provided?:SqlDatabase,documentId?:string) {
    let store: Promise<SqlDatabase> | undefined;
    const db = () => store ??= (provided ? Promise.resolve(provided) : holdingResources(actor.holdingId).then(resources => resources.write)).then(async write => { if(documentId)await requireFinanceDocumentHistory(write,actor,"journal",documentId);else await requireFinancePurchasedRead(write,actor); return write; });
    return createLedgerService({ error: (...args) => new ApiError(...args), charts: async () => await financeChartListNative(actor) as unknown as LedgerRow[], profiles: () => accountingProfiles(actor), accounts: async (chartId) => (await nativeFinanceReadAll<LedgerRow>('finance_rd_ledger_account_references',[chartId, actor.companyId],await db())).results, periods: async () => (await nativeFinanceReadAll<LedgerRow>('finance_rd_ledger_period_references',[actor.companyId],await db())).results, journals: async (chartId, query, paginated) => {
            const write = await db();
            let initialReader=true;try{await requireQueuedCommandAuthority(write,actor,'finance.read');}catch(error){if(error instanceof ApiError&&(error.status===401||error.status===403))initialReader=false;else throw error;}
            const status = query?.status ?? '';
            if (paginated) {
                const statement = await nativeFinanceReadStatement('finance_rd_ledger_journals_paged', [chartId, actor.companyId, status, status, initialReader]);
                return readListPage<LedgerRow & {
                    id: string;
                    page_key: string;
                }>(write, { sql: statement.sql, args: [...statement.values], cursor: query?.cursor, descending: true, scope: [actor.companyId, chartId, status] }).then(page => ({ results: page.items, page }));
            }
            return nativeFinanceReadAll<LedgerRow>('finance_rd_ledger_journals',[chartId, actor.companyId, initialReader],write).then(result => ({ ...result, page: null }));
        }, dimensions: async () => (await nativeFinanceReadAll<LedgerRow>('finance_rd_ledger_dimensions',[actor.companyId],await db())).results, dimensionValues: async () => (await nativeFinanceReadAll<LedgerRow>('finance_rd_ledger_dimension_values',[actor.companyId],await db())).results, workJournals: async () => (await workflowReferenceRows(await db(),"journal",actor.companyId)).results, journal: async (id) => nativeFinanceReadFirst<LedgerRow>('finance_rd_ledger_journal',[id, actor.companyId],await db()), journalLines: async (id) => (await nativeFinanceReadAll<LedgerRow>('finance_rd_ledger_journal_lines',[id],await db())).results, draftHistory: async (id) => (await nativeFinanceReadAll<LedgerRow>('finance_rd_ledger_draft_history',[id, actor.companyId],await db())).results });
}
