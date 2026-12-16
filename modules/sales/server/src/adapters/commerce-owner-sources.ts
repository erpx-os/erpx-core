import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeSalesLockContract} from "./native-sales-read";
/** Commerce consumes independently approved pricing; it never edits or
 * purchases a new shared customer/product identity through this port. The sync
 * lock contract is owner-bound and prepared on the caller's open unit. */
export function commerceOwnerPricingSourceReadLocks(database:SqlDatabase){return nativeSalesLockContract('sales_lock_price_list_sources',database);}
