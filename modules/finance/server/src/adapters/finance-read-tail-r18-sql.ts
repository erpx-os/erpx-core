import { nativeFinanceReadStatement } from "./native-finance-read";
/** Native-planned payment, refund-obligation and allocation projection
 * fragments shared across point reads and owner projections. Zero-bind
 * kinds; each planned once and cached. Lock-taking variants stay inline
 * at their call sites. */
const cache = new Map<string, Promise<string>>();
function plan(kind: string): Promise<string> {
  let sql = cache.get(kind);
  if (!sql) { sql = nativeFinanceReadStatement(kind, []).then(s => s.sql); sql.catch(() => cache.delete(kind)); cache.set(kind, sql); }
  return sql;
}
export function PAYMENT_PROJECTION_SQL(): Promise<string> { return plan("finance_rd_owner_projection_finance_payments"); }
export function REFUND_OBLIGATION_PROJECTION_SQL(): Promise<string> { return plan("finance_rd_owner_projection_finance_refund_obligations"); }
export function ALLOCATION_PROJECTION_SQL(): Promise<string> { return plan("finance_rd_owner_projection_finance_allocations"); }
