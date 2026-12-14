import "server-only";
import { nativeFinanceReadStatement } from "./native-finance-read";
const cache = new Map<string, Promise<string>>();
function plan(kind: string): Promise<string> {
  let sql = cache.get(kind);
  if (!sql) { sql = nativeFinanceReadStatement(kind, []).then(s => s.sql); sql.catch(() => cache.delete(kind)); cache.set(kind, sql); }
  return sql;
}
/** Closed owner read projections; consumers retain original filters, aliases and binds in their supplied statement/transaction. Each fragment is planned by its native zero-bind kind. */
export async function lastAuditOwnerProjectionSources() {
  const [company_fx_rates, money_transaction_snapshots] = await Promise.all([
    plan("finance_rd_owner_projection_company_fx_rates"), plan("finance_rd_owner_projection_money_transaction_snapshots"),
  ]);
  return { company_fx_rates, money_transaction_snapshots } as const;
}
