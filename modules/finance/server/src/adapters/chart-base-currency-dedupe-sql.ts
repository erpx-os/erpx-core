import { nativeFinanceReadStatement } from "./native-finance-read";
/** Active-chart base-currency fragment, planned by the native refund
 * active-chart kind (registry-resident bytes). The former string constant
 * is retained as an async accessor for the pending dead-import removal in
 * finance-planning.ts (held for lead). */
export async function ACTIVE_CHART_BASE_CURRENCY_SQL(id: string, companyId: string): Promise<string> {
  return (await nativeFinanceReadStatement("finance_rd_refund_active_chart_currency", [id, companyId])).sql;
}
