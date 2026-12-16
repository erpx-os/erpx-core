import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {recordsCallerUnitStatement,RECORDS_PLAN_COMMERCE_OWNER_SOURCE_LOCK} from "./native-caller-unit";
/** The approved employee purchase request is read and linked by the complete
 * PO handoff. Acquire its eventual writer mode before the first source read. */
export function commerceOwnerRequestSourceReadLocks(database:SqlDatabase){return [
 recordsCallerUnitStatement(database,RECORDS_PLAN_COMMERCE_OWNER_SOURCE_LOCK)
];}
