import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {LK_PORTAL_ACTIONS_SOURCE,nativeC360SyncLock} from './native-customer-360-lock';
/** Original public action receipts are local writer sources, never a staff
 * role or purchase decision for an external account. The fixed lease is a
 * native Customer 360 lock kind prepared on the caller's open unit. */
export function customerPortalActionSourceReadLocks(database:SqlDatabase){return [nativeC360SyncLock(database,LK_PORTAL_ACTIONS_SOURCE)];}
