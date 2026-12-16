import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {INVENTORY_LOCK_COMMERCE_OWNER_MOVEMENT_SOURCES,INVENTORY_LOCK_COMMERCE_OWNER_STOCK_SOURCES,nativeInventoryLockContract} from './native-inventory-lock';
/** Original reservation/lot writes share Commerce's complete owner unit.
 * Movement history also constrains backdated receipts and returns. */
export function commerceOwnerInventorySourceReadLocks(database:SqlDatabase){return [
 ...nativeInventoryLockContract(INVENTORY_LOCK_COMMERCE_OWNER_STOCK_SOURCES,database),
 ...nativeInventoryLockContract(INVENTORY_LOCK_COMMERCE_OWNER_MOVEMENT_SOURCES,database)
];}
