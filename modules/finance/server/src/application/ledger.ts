import type { LedgerRow, LedgerQuery, LedgerPage } from "@erpx/finance-server/domain/ledger";
import type { FinanceError } from "@erpx/finance-server/domain/invoice-line-revision";
export interface LedgerPorts {
    error: FinanceError;
    charts(): Promise<LedgerRow[]>;
    profiles(): Promise<LedgerRow[]>;
    accounts(chartId: string | number | null): Promise<LedgerRow[]>;
    periods(): Promise<LedgerRow[]>;
    journals(chartId: string | number | null, query: LedgerQuery | undefined, paginated: boolean): Promise<{
        results: LedgerRow[];
        page: LedgerPage | null;
    }>;
    dimensions(): Promise<LedgerRow[]>;
    dimensionValues(): Promise<LedgerRow[]>;
    workJournals(): Promise<LedgerRow[]>;
    journal(id: string): Promise<LedgerRow | null>;
    journalLines(id: string): Promise<LedgerRow[]>;
    draftHistory(id: string): Promise<LedgerRow[]>;
}
export function createLedgerService(ports: LedgerPorts) {
    async function workJournalRows() { await ports.charts(); return ports.workJournals(); }
    async function journalDetail(id: string) { await ports.charts(); const journal = await ports.journal(id); if (!journal)
        throw ports.error(404, "JOURNAL_NOT_FOUND", "Journal not found."); const lines = await ports.journalLines(id), history = await ports.draftHistory(id); return { journal, lines, history }; }
    return { workJournalRows, journalDetail };
}
