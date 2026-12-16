import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {LOCK_ECOMMERCE_SOURCES,ecommerceNativeLock} from './ecommerce-read-tail-r3-sources';
/** Local writer leases contain no query and precede the complete handoff's
 *  first snapshot. SRE also avoids cross-Company SHARE-to-writer upgrades.
 *  r3: the fixed lock is a native lock-plan kind; the platform helper prepares
 *  it on the caller's open unit so bind order and transaction scope stay. */
export function ecommerceCommerceSourceReadLocks(database:SqlDatabase){return [ecommerceNativeLock(database,LOCK_ECOMMERCE_SOURCES)];}
