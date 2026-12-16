import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOperationsLock,OPERATIONS_LOCK_PROJECT_SETTLEMENT_SOURCES} from './native-operations-plan';
/** Raw included Project task/routine facts, independent of any user's queue.
 * The lock references the canonical native settlement sources; no duplicate
 * TypeScript SQL remains in this adapter. */
export function lockProjectTaskSettlementSources(database:SqlDatabase){return nativeOperationsLock(OPERATIONS_LOCK_PROJECT_SETTLEMENT_SOURCES,database).run();}
