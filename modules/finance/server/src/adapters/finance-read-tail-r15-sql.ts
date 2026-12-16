import { nativeFinanceReadStatement } from "./native-finance-read";
/** Native-planned finance_journals JOIN projection fragment shared across
 * point reads and owner projections. Zero-bind kind; planned once and cached. */
const cache = new Map<string, Promise<string>>();
function plan(kind: string): Promise<string> {
  let sql = cache.get(kind);
  if (!sql) { sql = nativeFinanceReadStatement(kind, []).then(s => s.sql); sql.catch(() => cache.delete(kind)); cache.set(kind, sql); }
  return sql;
}
export function FINANCE_JOURNALS_JOIN_SQL(): Promise<string> { return plan("finance_rd_owner_projection_finance_journals_join"); }
