import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeInventoryReadFirst} from './native-inventory-read';
import {INVENTORY_LOCK_POSTING_STOCK_SOURCES,nativeInventoryLockContract} from './native-inventory-lock';
/** The complete Commerce chain already holds Stock/lot/reservation leases.
 * Its initial-setup proof also reads the native ledger: lease it explicitly
 * after those original writers' Stock leases and before the first snapshot. */
export function manufacturingPostingInventorySourceLocks(database:SqlDatabase){return nativeInventoryLockContract(INVENTORY_LOCK_POSTING_STOCK_SOURCES,database);}
/** A posted zero-variance Count still owns its original posting decision. An
 * absent Company mapping cannot silently adopt that retained economic source.
 * Unposted Count intent is kept byte-exact without being called prior Stock. */
export async function manufacturingPostingInventoryState(database:SqlDatabase,companyId:string){
 const row=await nativeInventoryReadFirst<{economics:boolean;image:string}>('inventory_rd_pos_startup_inventory_state',[companyId,companyId],database);
 if(!row)throw Error('Original Inventory posting state unavailable');return row;
}
