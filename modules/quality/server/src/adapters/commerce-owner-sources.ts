import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeQualityLock} from "./native-quality-read";
import {QUALITY_LOCK_COMMERCE_HOLDS,QUALITY_LOCK_COMMERCE_SPECS} from "./native-quality-lock";
/** Basic protective receipt/return quarantine is an original Commerce effect,
 * including without advanced Quality purchase. Specifications stay read-only. */
export async function commerceOwnerQualitySourceReadLocks(database:SqlDatabase){return [
 ...await nativeQualityLock(QUALITY_LOCK_COMMERCE_HOLDS,database),
 ...await nativeQualityLock(QUALITY_LOCK_COMMERCE_SPECS,database)
];}
