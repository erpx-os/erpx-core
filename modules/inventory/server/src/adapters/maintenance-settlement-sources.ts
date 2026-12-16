import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES,nativeInventoryLockContract} from './native-inventory-lock';
export function maintenanceSettlementInventoryReadLocks(database:SqlDatabase){return nativeInventoryLockContract(INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES,database);}
