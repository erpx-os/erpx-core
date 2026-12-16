import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import {
  nativeManufacturingLane28StockHistory,
  type Lane28WorkContext,
} from './native-lane-28/client';
import { manufacturingLockStatement } from './native-manufacturing-read';

/** Named relation leases precede the first source snapshot. These locks are
 *  unchanged: the migrated read is a fact witness, not an authority writer. */
export function manufacturingInitialPhysicalStockSourceLocks(database: SqlDatabase) {
  return [manufacturingLockStatement('manufacturing_lock_initial_physical_stock', [], database)];
}

/** Native owner read: material-reservation and inventory-move history for one
 *  Company/warehouse/product. The retired inline EXISTS guard is executed by
 *  the Rust axum owner with sqlx (lane 28); this adapter emits no SQL and
 *  fails closed. The caller's unit stays in the signature for compatibility. */
export async function manufacturingInitialPhysicalStockHistory(
  _database: SqlDatabase,
  companyId: string,
  warehouseId: string,
  productId: string,
  actor?: Lane28WorkContext,
) {
  return nativeManufacturingLane28StockHistory(companyId, warehouseId, productId, actor);
}
