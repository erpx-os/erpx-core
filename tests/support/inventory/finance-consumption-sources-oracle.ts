/**
 * TEST ORACLE — lane 308 retired the finance `inventory-consumption-sources`
 * adapter (Rust successor in the inventory consumption crate). The
 * consumption-writer fixture still seeds real finance rows through it; this
 * copy is the adapter body verbatim (relative import path adjusted).
 */
import {nativeFinanceReadAll, nativeFinanceReadFirst, nativeFinanceGuard} from "../../../modules/finance/server/src/adapters/native-finance-read";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

export function inventoryConsumptionSources(db: SqlDatabase) {
  return {
    async servicePostingConfig(companyId: string) { return nativeFinanceReadFirst<{ chart_id: string; currency: string; inventory_account_id: string; cogs_account_id: string; base_currency: string }>('finance_rd_inventory_consumption_posting_config', [companyId], db); },
    async postingPeriods(companyId: string, entryDate: string, entryDate2: string) { return (await nativeFinanceReadAll<{ id: string }>('finance_rd_open_period_ids', [companyId, entryDate, entryDate2], db)).results; },
    guardFinanceMapping(key: string, value: "part-finance-mapping", companyId: string, inventory_account_id: string, cogs_account_id: string) { return nativeFinanceGuard('finance_guard_inventory_consumption_mapping', key, value, [companyId, inventory_account_id, cogs_account_id]); },
  };
}
