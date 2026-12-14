import { nativeFinanceReadStatement } from "./native-finance-read";
/** Native-planned invoice, party and account projection fragments shared by
 * owner projections and posting prerequisites. Zero-bind kinds; each
 * planned once and cached. Call sites keep their own binds and filters. */
const cache = new Map<string, Promise<string>>();
function plan(kind: string): Promise<string> {
  let sql = cache.get(kind);
  if (!sql) { sql = nativeFinanceReadStatement(kind, []).then(s => s.sql); sql.catch(() => cache.delete(kind)); cache.set(kind, sql); }
  return sql;
}
export function FINANCE_INVOICES_PROJECTION_SQL(): Promise<string> { return plan("finance_rd_owner_projection_finance_invoices"); }
export function FINANCE_PARTIES_PROJECTION_SQL(): Promise<string> { return plan("finance_rd_owner_projection_finance_parties"); }
export function FINANCE_ACCOUNTS_PROJECTION_SQL(): Promise<string> { return plan("finance_rd_owner_projection_finance_accounts"); }
