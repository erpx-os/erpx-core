import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {CA_LOCK_PORTAL_SUPPORT_SOURCES,nativeCustomerAuthorityLock} from './native-lock-plan';
/** No query before these leases. Native response/ack writers must enter a fresh
 * owned transaction and retain this same closed source chain until commit. */
export function portalSupportSourceReadLocks(database:SqlDatabase){return [nativeCustomerAuthorityLock(database,CA_LOCK_PORTAL_SUPPORT_SOURCES)];}
