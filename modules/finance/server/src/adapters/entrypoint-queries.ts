import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { FinanceRow } from "@erpx/finance-server/domain/finance";
import { nativeFinanceReadAll } from "./native-finance-read";

/** Read projections use the entrypoint's existing connection and Company selection.
 *  Both statements are fixed owner read plans; no TypeScript SQL remains. */
export function financeEntrypointQueries(db: SqlDatabase) {
  return {
    periodEndDates: (companyId: string) =>
      nativeFinanceReadAll<{ id: string; end_date: string }>('finance_rd_period_end_dates', [companyId], db),
    allPeriods: async (companyId: string) =>
      (await nativeFinanceReadAll<FinanceRow>('finance_rd_all_periods', [companyId], db)).results,
  };
}
