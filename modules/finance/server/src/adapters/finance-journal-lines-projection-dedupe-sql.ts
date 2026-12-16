import { nativeFinanceReadStatement } from "./native-finance-read";
/** Native-planned finance_journal_lines projection fragment shared by the
 * Finance owner-projection sources. Zero-bind kind; planned once and cached. */
const cache = new Map<string, Promise<string>>();
function plan(kind: string): Promise<string> {
  let sql = cache.get(kind);
  if (!sql) { sql = nativeFinanceReadStatement(kind, []).then(s => s.sql); sql.catch(() => cache.delete(kind)); cache.set(kind, sql); }
  return sql;
}
export function FINANCE_JOURNAL_LINES_PROJECTION_SQL(): Promise<string> { return plan("finance_rd_owner_projection_finance_journal_lines"); }
