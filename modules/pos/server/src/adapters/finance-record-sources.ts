import "server-only";
import {nativePosLock} from "./native-pos-lock";
/** Query-free source leases for retained Finance document identities. The
 * POS record source fragments moved to Finance zero-bind kinds in
 * retire.pos.next-read-family-8 (G2), so this port carries only the lease;
 * no statement token remains in TypeScript. */
export function posFinanceRecordSourceReadLocks(database:import("@erpx/platform-runtime-server/public/runtime/types").SqlDatabase){return nativePosLock("pos_lock_finance_record_sources",database);}
