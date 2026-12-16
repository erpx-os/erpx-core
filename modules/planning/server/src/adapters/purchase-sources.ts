import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeStatement} from "@erpx/platform-runtime-server/public/native-plan";
import {planningReadTailSources} from "./planning-read-tail-contract";
/** Native-owned table-lock plans: the closed kind selects the exact contract
 * statement; the caller's unit always executes it, never a TS literal. */
export function planningPurchaseSourceReadLocks(database:SqlDatabase,writer=false){
  return [nativeStatement(database,{sql:writer?planningReadTailSources.tableLockShareRowExclusive:planningReadTailSources.tableLockShare,values:[]})];
}
