import "server-only";
import { FINANCE_INVOICES_PROJECTION_SQL, FINANCE_PARTIES_PROJECTION_SQL } from "./finance-tail-dedupe-sql";
import { FINANCE_JOURNALS_PROJECTION_SQL } from "./finance-journals-projection-dedupe-sql";
import { PAYMENT_PROJECTION_SQL, REFUND_OBLIGATION_PROJECTION_SQL } from "./finance-read-tail-r18-sql";
import { nativeFinanceReadStatement } from "./native-finance-read";
const cache = new Map<string, Promise<string>>();
function plan(kind: string): Promise<string> {
  let sql = cache.get(kind);
  if (!sql) { sql = nativeFinanceReadStatement(kind, []).then(s => s.sql); sql.catch(() => cache.delete(kind)); cache.set(kind, sql); }
  return sql;
}
/** Closed native projections for Legal, Asset, Maintenance and Customer joins. Callers retain their original scope/authority filters and execute the composed statement in their supplied transaction. No SQL or relation name is accepted from a caller. Each fragment is planned by its native zero-bind kind. */
export async function finalRootOwnerProjectionSources() {
  const [company_currency_scales, finance_asset_disposals, finance_assets, finance_invoices, finance_journals, finance_parties, finance_payments, finance_refund_obligations] = await Promise.all([
    plan("finance_rd_owner_projection_company_currency_scales"), plan("finance_rd_owner_projection_finance_asset_disposals"), plan("finance_rd_owner_projection_finance_assets"),
    FINANCE_INVOICES_PROJECTION_SQL(), FINANCE_JOURNALS_PROJECTION_SQL(), FINANCE_PARTIES_PROJECTION_SQL(), PAYMENT_PROJECTION_SQL(), REFUND_OBLIGATION_PROJECTION_SQL(),
  ]);
  return { company_currency_scales, finance_asset_disposals, finance_assets, finance_invoices, finance_journals, finance_parties, finance_payments, finance_refund_obligations } as const;
}
