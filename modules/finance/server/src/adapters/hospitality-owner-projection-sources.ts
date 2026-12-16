import "server-only";
import { FINANCE_ACCOUNTS_PROJECTION_SQL, FINANCE_INVOICES_PROJECTION_SQL, FINANCE_PARTIES_PROJECTION_SQL } from "./finance-tail-dedupe-sql";
import { FINANCE_JOURNAL_LINES_PROJECTION_SQL } from "./finance-journal-lines-projection-dedupe-sql";
import { FINANCE_JOURNALS_PROJECTION_SQL } from "./finance-journals-projection-dedupe-sql";
import { PAYMENT_PROJECTION_SQL, ALLOCATION_PROJECTION_SQL } from "./finance-read-tail-r18-sql";
import { nativeFinanceReadStatement } from "./native-finance-read";
const cache = new Map<string, Promise<string>>();
function plan(kind: string): Promise<string> {
  let sql = cache.get(kind);
  if (!sql) { sql = nativeFinanceReadStatement(kind, []).then(s => s.sql); sql.catch(() => cache.delete(kind)); cache.set(kind, sql); }
  return sql;
}
/** Closed owner projections for hospitality, Files and Runtime native joins. Callers retain original guards, filters and binds in one supplied statement/transaction. No SQL or table input is accepted. Each fragment is planned by its native zero-bind kind. */
export async function hospitalityOwnerProjectionSources() {
  const [finance_accounts, finance_ai_policies, finance_ai_usage, finance_allocations, finance_invoices, finance_journal_lines, finance_journals, finance_parties, finance_payments, finance_periods] = await Promise.all([
    FINANCE_ACCOUNTS_PROJECTION_SQL(), plan("finance_rd_owner_projection_finance_ai_policies"), plan("finance_rd_owner_projection_finance_ai_usage"), ALLOCATION_PROJECTION_SQL(),
    FINANCE_INVOICES_PROJECTION_SQL(), FINANCE_JOURNAL_LINES_PROJECTION_SQL(), FINANCE_JOURNALS_PROJECTION_SQL(), FINANCE_PARTIES_PROJECTION_SQL(), PAYMENT_PROJECTION_SQL(), plan("finance_rd_owner_projection_finance_periods"),
  ]);
  return { finance_accounts, finance_ai_policies, finance_ai_usage, finance_allocations, finance_invoices, finance_journal_lines, finance_journals, finance_parties, finance_payments, finance_periods } as const;
}
