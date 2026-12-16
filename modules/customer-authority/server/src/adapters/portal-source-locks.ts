import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {customerPortalActionSourceReadLocks} from '@erpx/customer-360-server/public/portal-source-locks';
import {CA_LOCK_PORTAL_SOURCES,nativeCustomerAuthorityLock} from './native-lock-plan';
/** Source declarations contain no application, Files service, IAM or query. */
export function customerPortalSourceReadLocks(database:SqlDatabase){return [nativeCustomerAuthorityLock(database,CA_LOCK_PORTAL_SOURCES),...customerPortalActionSourceReadLocks(database)];}
