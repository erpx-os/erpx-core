import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {commerceCompleteOwnerSourceReadLocks} from '@erpx/commerce-server/public/owner-source-locks';
import {customerPortalSourceReadLocks} from '@erpx/customer-authority-server/adapters/portal-source-locks';
import {CA_LOCK_COMPANY_PACKAGE_GRANTS,nativeCustomerAuthorityLock} from './native-lock-plan';

/** Same canonical source order as the original complete Portal owner unit.
 * This declaration performs no query before the fresh request snapshot. */
export async function portalAttachmentRequestSourceLocks(database:SqlDatabase){
 return [nativeCustomerAuthorityLock(database,CA_LOCK_COMPANY_PACKAGE_GRANTS),...(await commerceCompleteOwnerSourceReadLocks(database)),...customerPortalSourceReadLocks(database)];
}
