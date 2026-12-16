import 'server-only';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import {
  nativeEcommerceCheckoutDetailForPage,
  type NativeEcommerceCheckoutDetail,
} from '../adapters/server/native-ecommerce-checkout';

export type { NativeEcommerceCheckoutDetail } from '../adapters/server/native-ecommerce-checkout';

/**
 * Native `{checkout}` detail for the platform presenter page. Fails
 * closed (ApiError 503) when the native transport is unset; there is
 * no TypeScript checkout fallback. The presenter merges the separate
 * TS order/links/purchase parts under this native checkout core.
 */
export async function nativeEcommerceCheckoutDetailPage(
  actor: WorkContext,
  checkoutId: string,
): Promise<NativeEcommerceCheckoutDetail> {
  return nativeEcommerceCheckoutDetailForPage(actor.holdingSlug, checkoutId);
}
