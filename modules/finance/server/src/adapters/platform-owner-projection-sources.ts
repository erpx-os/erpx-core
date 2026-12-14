import "server-only";
import { FINANCE_ACCOUNTS_PROJECTION_SQL, FINANCE_INVOICES_PROJECTION_SQL, FINANCE_PARTIES_PROJECTION_SQL } from "./finance-tail-dedupe-sql";
import { FINANCE_JOURNALS_PROJECTION_SQL } from "./finance-journals-projection-dedupe-sql";
import { FINANCE_CHARTS_PROJECTION_SQL } from "./finance-charts-projection-dedupe-sql";
import { FINANCE_JOURNAL_LINES_PROJECTION_SQL } from "./finance-journal-lines-projection-dedupe-sql";
import { nativeFinanceReadStatement } from "./native-finance-read";
const cache = new Map<string, Promise<string>>();
function plan(kind: string): Promise<string> {
  let sql = cache.get(kind);
  if (!sql) { sql = nativeFinanceReadStatement(kind, []).then(s => s.sql); sql.catch(() => cache.delete(kind)); cache.set(kind, sql); }
  return sql;
}
/** Closed owner projections for Platform, Organization and Procurement joins. Original filters, bindings and supplied transactions remain with the caller. Each fragment is planned by its native zero-bind kind. */
export async function platformOwnerProjectionSources() {
  const [finance_accounts, finance_charts, finance_invoices, finance_journal_lines, finance_journals, finance_parties, finance_supplier_batches, finance_supplier_instructions] = await Promise.all([
    FINANCE_ACCOUNTS_PROJECTION_SQL(), FINANCE_CHARTS_PROJECTION_SQL(), FINANCE_INVOICES_PROJECTION_SQL(), FINANCE_JOURNAL_LINES_PROJECTION_SQL(),
    FINANCE_JOURNALS_PROJECTION_SQL(), FINANCE_PARTIES_PROJECTION_SQL(), plan("finance_rd_owner_projection_finance_supplier_batches"), plan("finance_rd_owner_projection_finance_supplier_instructions"),
  ]);
  return Object.freeze({ finance_accounts, finance_charts, finance_invoices, finance_journal_lines, finance_journals, finance_parties, finance_supplier_batches, finance_supplier_instructions } as const);
}
