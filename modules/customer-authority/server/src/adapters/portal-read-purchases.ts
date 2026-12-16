import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {portalReleaseAllowed} from './portal-release-gate';
import {nativePortalReadFirst} from './native-owner-read';

/**
 * Fixed portal purchase port. Callers no longer construct or interpolate a
 * purchase predicate: they call this function on their already-open unit with
 * the Company that owns the binding/order row and the required purpose.
 *
 * Contract:
 * - `disabled` enforcement allows every read without a query.
 * - `shadow` enforcement keeps the scheduled release gate only.
 * - `enforced` requires the release gate AND the owner-planned
 *   `sales.portal` capability read for `history`, `settle-existing` or
 *   `new-work`.
 * - The capability statement is a fixed Rust owner read; the caller only binds
 *   `[companyId]`. Missing native configuration fails closed with no SQL
 *   fallback. Use the same unit as the surrounding command/read so the result
 *   observes uncommitted rows.
 */
export async function customerPortalPurchaseAllowed(database:SqlDatabase,companyId:string,purpose:CapabilityPurpose='history'){
  const mode=await commercePackageEnforcementMode();
  if(mode==='disabled')return true;
  if(!await portalReleaseAllowed(database,companyId))return false;
  if(mode==='shadow')return true;
  const kind=purpose==='new-work'?'customer_authority_rd_portal_purchase_new_work':purpose==='settle-existing'?'customer_authority_rd_portal_purchase_settle_existing':'customer_authority_rd_portal_purchase_history';
  return !!(await nativePortalReadFirst<boolean>(kind,[companyId],database,'allowed'));
}

