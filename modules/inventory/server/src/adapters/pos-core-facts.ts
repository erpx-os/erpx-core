import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {
  nativeInventoryReadFirst,
} from './native-inventory-read';
/** Owner-native reads: planned by the Inventory read registry and executed on
 * the caller's unit; this module carries no SQL for them. */
export function posCoreInventoryFacts(db:SqlDatabase){return {
readInventoryActiveReservations1:(facts:{warehouse_id:string | number | boolean | null;productId:string;})=>nativeInventoryReadFirst<Record<string,string|number|boolean|null>>('inventory_rd_active_reservations_total',[facts.warehouse_id,facts.productId],db),
readInventoryLedger1:(facts:{warehouse_id:string | number | boolean | null;productId:string;business_date:string | number | boolean | null;})=>nativeInventoryReadFirst<Record<string,string|number|boolean|null>>('inventory_rd_ledger_movement_after',[facts.warehouse_id,facts.productId,facts.business_date],db)
};}
