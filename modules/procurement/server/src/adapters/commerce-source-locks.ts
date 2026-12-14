import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeProcurementLock} from './native-procurement-read';
/** This owner-local segment follows Commerce's native source leases and
 * precedes all shared references and the first Company advisory lock. */
export async function procurementCommerceSourceReadLocks(database:SqlDatabase){return [await nativeProcurementLock('procurement_lock_commerce_source_read',[],database)];}
