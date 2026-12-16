import 'server-only';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { CountRow } from "@erpx/inventory-server/domain/counts";
import {
  nativeInventoryReadAll,
  nativeInventoryReadFirst,
} from './native-inventory-read';

export function documentPostingPreviewFacts(db: SqlDatabase) {
  return {
    /** Owner-native read: planned by `inventory_rd_stock_count_row` and executed on the
     * caller's unit; this module carries no SQL for it. */
    stockCount: (companyId: string, id: string) =>
      nativeInventoryReadFirst<CountRow>('inventory_rd_stock_count_row', [companyId, id], db),
    /** Owner-native read: planned by `inventory_rd_stock_count_deltas` and executed on the
     * caller's unit; this module carries no SQL for it. */
    stockDeltas: async (id: string) =>
      (await nativeInventoryReadAll<{ delta: number }>('inventory_rd_stock_count_deltas', [id], db)).results,
  };
}
