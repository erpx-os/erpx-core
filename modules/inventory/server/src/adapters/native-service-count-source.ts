import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeInventoryReadFirst} from './native-inventory-read';

/** Owner-native service physical-count source probe. The read is planned by
 * Rust and executed on the caller's already-open unit; no SQL lives here. */
export async function serviceInitialCountExists(database:SqlDatabase,countId:string,companyId:string):Promise<boolean>{
  return !!(await nativeInventoryReadFirst<Record<string,unknown>>('inventory_rd_service_initial_count_row',[countId,companyId],database));
}

/** Marker detection deliberately ignores Company so corrupt or foreign markers
 * cannot be mistaken for ordinary legacy-owned counts. The read is planned by
 * Rust and runs on the caller's unit; no SQL lives in this bridge. */
export async function nativeServiceCountPersistedMarker(database:SqlDatabase,id:string):Promise<boolean>{
  const found=await nativeInventoryReadFirst<{marked:boolean}>('inventory_rd_service_count_persisted',[id,id],database);
  return found?.marked===true;
}
