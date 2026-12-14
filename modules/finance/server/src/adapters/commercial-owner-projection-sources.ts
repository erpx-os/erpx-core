import "server-only";
import { FINANCE_ACCOUNTS_PROJECTION_SQL, FINANCE_INVOICES_PROJECTION_SQL, FINANCE_PARTIES_PROJECTION_SQL } from "./finance-tail-dedupe-sql";
import { FINANCE_CHARTS_PROJECTION_SQL } from "./finance-charts-projection-dedupe-sql";
import { FINANCE_JOURNAL_LINES_PROJECTION_SQL } from "./finance-journal-lines-projection-dedupe-sql";
import { FINANCE_JOURNALS_PROJECTION_SQL } from "./finance-journals-projection-dedupe-sql";
import { REFUND_OBLIGATION_PROJECTION_SQL, ALLOCATION_PROJECTION_SQL } from "./finance-read-tail-r18-sql";
/** Closed native projections for commercial owner joins. Callers retain their original scope/authority filters and execute the composed statement in their supplied transaction. No SQL or relation name is accepted from a caller. Each fragment is planned by its native zero-bind kind. */
export async function commercialOwnerProjectionSources() {
  const [finance_accounts, finance_allocations, finance_charts, finance_invoices, finance_journal_lines, finance_journals, finance_parties, finance_refund_obligations] = await Promise.all([
    FINANCE_ACCOUNTS_PROJECTION_SQL(), ALLOCATION_PROJECTION_SQL(), FINANCE_CHARTS_PROJECTION_SQL(), FINANCE_INVOICES_PROJECTION_SQL(),
    FINANCE_JOURNAL_LINES_PROJECTION_SQL(), FINANCE_JOURNALS_PROJECTION_SQL(), FINANCE_PARTIES_PROJECTION_SQL(), REFUND_OBLIGATION_PROJECTION_SQL(),
  ]);
  return { finance_accounts, finance_allocations, finance_charts, finance_invoices, finance_journal_lines, finance_journals, finance_parties, finance_refund_obligations } as const;
}
