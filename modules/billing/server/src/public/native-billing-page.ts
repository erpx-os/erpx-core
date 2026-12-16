import 'server-only';
import type { BillingView } from '@erpx/billing-ui/lib/billing';
import type { BillingInput } from '@erpx/billing-server/domain/billing';
import type { HoldingTargetBillingPeriodView } from '@erpx/billing-server/domain/target';
import { headers } from 'next/headers';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import {
  createNativeBillingClient,
  nativeBillingAvailable,
  nativeBillingCommandRequest,
  nativeBillingConfiguration,
  nativeBillingFailure,
  type NativeBillingPageContext,
} from '../adapters/native-billing';
import { createNextNativeBillingReader } from '../adapters/server/next-native-billing';

export { nativeBillingAvailable };

function client() {
  const raw = process.env.ERPX_NATIVE_BILLING_CONFIG;
  if (raw === undefined) return undefined;
  return createNativeBillingClient(nativeBillingConfiguration(raw));
}

function ownedFailure(error: unknown): never {
  const failure = nativeBillingFailure(error);
  if (failure) throw new ApiError(failure.status, failure.code, failure.message);
  throw error;
}

/**
 * Native SSR read cutover. When the exact private configuration is present,
 * the retained Billing view is fetched from the owner router and a missing or
 * malformed native response fails closed. There is no silent TypeScript view
 * fallback once the native configuration exists.
 */
export async function nativeBillingWorkspace(
  actor: Omit<NativeBillingPageContext, 'holdingSlug'>,
): Promise<BillingView | undefined> {
  const instance = client();
  if (!instance) return undefined;
  const holding = instance.holding(actor.holdingId);
  if (!holding)
    throw new ApiError(
      503,
      'NATIVE_BILLING_UNAVAILABLE',
      'The native Billing Holding target is not configured.',
    );
  const pageContext: NativeBillingPageContext = {
    ...actor,
    holdingSlug: holding.holdingSlug,
  };
  try {
    const data = await createNextNativeBillingReader((incoming, context, input, signal) =>
      instance.billing(incoming, context, input, signal),
    )(pageContext, { holdingId: holding.holdingId, holdingSlug: holding.holdingSlug });
    if (!data)
      throw new ApiError(
        503,
        'NATIVE_BILLING_UNAVAILABLE',
        'The native Billing projection is temporarily unavailable.',
      );
    return data;
  } catch (error) {
    ownedFailure(error);
  }
}

/**
 * Native Holding-owner target read (`GET .../billing/target`). The Rust
 * owner returns the deliberately narrowed Holding projection, validated
 * exactly by the client. When the exact private configuration is absent the
 * caller receives `undefined` and the route projects its retained read to
 * the same narrowed shape; a configured-but-malformed native response
 * fails closed through `ownedFailure`.
 */
export async function nativeBillingHoldingTarget(
  actor: Omit<NativeBillingPageContext, 'holdingSlug'>,
  holdingId: string,
  month: string,
): Promise<HoldingTargetBillingPeriodView | undefined> {
  const instance = client();
  if (!instance) return undefined;
  const holding = instance.holding(holdingId);
  if (!holding)
    throw new ApiError(
      503,
      'NATIVE_BILLING_UNAVAILABLE',
      'The native Billing Holding target is not configured.',
    );
  try {
    return await instance.target(
      await headers(),
      { ...actor, holdingSlug: holding.holdingSlug },
      { holdingId: holding.holdingId, holdingSlug: holding.holdingSlug, month },
    );
  } catch (error) {
    ownedFailure(error);
  }
}

/**
 * Native cost-review commands (`cost`, `delete-cost`, `complete-costs`). These
 * are native-authoritative: when the exact private configuration is absent the
 * caller receives `undefined` and the route fails closed with a typed 503
 * instead of running the retained TypeScript writer.
 *
 * `retry`, `approve-target-rollout`, `verify-statement`, `verify-provider-cost`,
 * `record-operating-cost`, `review-target-capacity`, `approve-target-extra` and
 * `rate-target` are also native-authoritative: the Holding-host navigation
 * default sends a Platform reviewer to the target Holding host, where the
 * owner's `require_target_command` gate sees the Holding owner.
 * `approve-target` and `enroll` are native-authoritative as well:
 * composition mounts both routers behind the platform-admin
 * `require_cost_command` gate and the Holding-owner
 * `require_target_command` gate respectively, with real Stripe customer
 * and legacy-subscription ports. `change-plan`, `cancel-hosted`,
 * `withdraw`, `revise-plan` and `assign-target` are native-authoritative
 * on the same gates through the mounted enrollment and admin routers.
 * The Stripe payment actions (`portal`, `setup`, `resolve-legacy`,
 * `payment-mode`) dispatch on the same terms to the native payment
 * router behind the `require_payment_command` gate; their receipts may
 * carry the validated Stripe session `url`.
 */
export async function nativeBillingCostCommand(
  actor: Omit<NativeBillingPageContext, 'holdingSlug'>,
  holdingId: string,
  input: BillingInput,
  key: string,
): Promise<{ ok: boolean; url?: string } | undefined> {
  const instance = client();
  if (!instance) return undefined;
  const holding = instance.holding(holdingId);
  if (!holding)
    throw new ApiError(
      503,
      'NATIVE_BILLING_UNAVAILABLE',
      'The native Billing Holding target is not configured.',
    );
  const request = nativeBillingCommandRequest(input);
  if (!request) return undefined;
  try {
    return await instance.command(
      await headers(),
      { ...actor, holdingSlug: holding.holdingSlug },
      {
        holdingId: holding.holdingId,
        holdingSlug: holding.holdingSlug,
        action: request.action,
        key,
        body: request.body,
      },
    );
  } catch (error) {
    ownedFailure(error);
  }
}


export async function nativeBillingInvoiceCommand(
  actor: Omit<NativeBillingPageContext, 'holdingSlug'>,
  holdingId: string,
  route: string,
  body: unknown,
  key: string,
): Promise<{ ok: boolean } | undefined> {
  const instance = client();
  if (!instance) return undefined;
  const holding = instance.holding(holdingId);
  if (!holding)
    throw new ApiError(
      503,
      'NATIVE_BILLING_UNAVAILABLE',
      'The native Billing Holding target is not configured.',
    );
  if (!/^(\/[a-zA-Z0-9_-]{1,80}\/void)?$/.test(route))
    throw new ApiError(503, 'NATIVE_BILLING_REQUEST_INVALID', 'Invalid invoice route.');
  try {
    return await instance.invoice(
      await headers(),
      { ...actor, holdingSlug: holding.holdingSlug },
      { holdingId: holding.holdingId, holdingSlug: holding.holdingSlug, route, body, key },
    );
  } catch (error) {
    ownedFailure(error);
  }
}


