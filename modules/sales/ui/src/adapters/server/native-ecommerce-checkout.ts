import 'server-only';
import { currentSession } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';

/**
 * Native Ecommerce checkout-detail GET client (`native_checkout_detail`
 * Rust router: `GET /api/v1/holdings/{slug}/ecommerce/checkouts/{id}`).
 *
 * `ERPX_NATIVE_ECOMMERCE_CHECKOUT_CONFIG` selects the private service as
 * `{privateBaseUrl, timeoutMs}` with an optional registered
 * `holdings: [{origin, holdingSlug, holdingId}]` list. An absent or
 * malformed configuration, an unregistered Holding, an unreachable
 * service, or a drifted reply fails closed with 503; this transport
 * never falls back to the TypeScript detail read. Cookie and
 * work-context headers are forwarded verbatim and the Rust `{error}`
 * payload is mapped to `ApiError`, copying the
 * `nativeCollaborationWorkspace` precedent. The Rust router keys its
 * targets by `(host, holding_slug)`, so the registered origin host is
 * pinned when holdings are configured and the incoming `Host` is
 * forwarded otherwise.
 *
 * The native slice owns only the checkout row, so the validated reply
 * is exactly `{checkout}` (the retired `RD_CHECKOUT_DETAIL` row). The
 * Commerce order, fulfillment/return links and purchase controls of
 * the retired TypeScript detail view are separate owner reads and are
 * not part of this reply; the ecommerce API route merges them from a
 * separate TS fetch under the native checkout core.
 */
export type NativeEcommerceCheckoutDetail = Readonly<{
  checkout: Record<string, string | number | null>;
}>;

type CheckoutConfig = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings?: readonly Readonly<{ origin: string; holdingSlug: string; holdingId: string }>[];
}>;

const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const unavailable = (): never => {
  throw new ApiError(503, 'NATIVE_ECOMMERCE_CHECKOUT_UNAVAILABLE', 'The native Ecommerce checkout detail service is unavailable.');
};
const configurationInvalid = (): never => {
  throw new ApiError(503, 'NATIVE_ECOMMERCE_CHECKOUT_CONFIGURATION_INVALID', 'Ecommerce checkout transport is misconfigured.');
};
const responseInvalid = (): never => {
  throw new ApiError(503, 'NATIVE_ECOMMERCE_CHECKOUT_RESPONSE_INVALID', 'The native Ecommerce checkout detail returned an invalid row.');
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const validId = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && value.length <= 200 && /^[A-Za-z0-9._:-]+$/.test(value);
const exactKeys = (value: Record<string, unknown>, keys: readonly string[]): boolean =>
  Object.keys(value).length === keys.length && keys.every((key) => Object.hasOwn(value, key));

function configuration(): CheckoutConfig {
  const raw = process.env.ERPX_NATIVE_ECOMMERCE_CHECKOUT_CONFIG;
  if (raw === undefined) return unavailable();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return configurationInvalid();
  }
  if (
    !record(value) ||
    typeof value.privateBaseUrl !== 'string' ||
    !Number.isSafeInteger(value.timeoutMs) ||
    (value.timeoutMs as number) < 250 ||
    (value.timeoutMs as number) > 30_000
  ) {
    return configurationInvalid();
  }
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return configurationInvalid();
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    reservedPorts.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    value.privateBaseUrl !== base.origin
  ) {
    return configurationInvalid();
  }
  if (value.holdings === undefined) return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs as number };
  if (!Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64) {
    return configurationInvalid();
  }
  const holdings = value.holdings.map((item: unknown) => {
    if (
      !record(item) ||
      typeof item.origin !== 'string' ||
      !validId(item.holdingId) ||
      typeof item.holdingSlug !== 'string' ||
      !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug)
    ) {
      return configurationInvalid();
    }
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      return configurationInvalid();
    }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password) {
      return configurationInvalid();
    }
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId };
  });
  if (
    new Set(holdings.map((holding) => holding.origin)).size !== holdings.length ||
    new Set(holdings.map((holding) => holding.holdingSlug)).size !== holdings.length
  ) {
    return configurationInvalid();
  }
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs as number, holdings };
}

function detail(payload: unknown, checkoutId: string): NativeEcommerceCheckoutDetail {
  if (!record(payload) || !exactKeys(payload, ['checkout'])) return responseInvalid();
  const checkout = payload.checkout;
  if (!record(checkout)) return responseInvalid();
  const keys = Object.keys(checkout);
  if (
    keys.length < 1 ||
    keys.length > 64 ||
    keys.some((key) => key.length > 64) ||
    checkout.id !== checkoutId ||
    !validId(checkout.cart_id) ||
    !validId(checkout.sales_order_id) ||
    typeof checkout.status !== 'string' ||
    checkout.status.length === 0 ||
    checkout.status.length > 200 ||
    !Number.isSafeInteger(checkout.version) ||
    (checkout.version as number) < 1 ||
    Object.values(checkout).some(
      (item) => !(typeof item === 'string' || item === null || (typeof item === 'number' && Number.isFinite(item))),
    ) ||
    new TextEncoder().encode(JSON.stringify(checkout)).length > 64 * 1024
  ) {
    return responseInvalid();
  }
  return { checkout: checkout as Record<string, string | number | null> };
}

/** Native `{checkout}` detail read. Fails closed 503 without a registered target. */
export async function nativeEcommerceCheckoutDetail(
  request: Request,
  holdingSlug: string,
  checkoutId: string,
): Promise<NativeEcommerceCheckoutDetail> {
  return nativeEcommerceCheckoutDetailFromHeaders(request.headers, holdingSlug, checkoutId);
}

/** Page (RSC) variant: reads the incoming headers via `next/headers`. */
export async function nativeEcommerceCheckoutDetailForPage(
  holdingSlug: string,
  checkoutId: string,
): Promise<NativeEcommerceCheckoutDetail> {
  return nativeEcommerceCheckoutDetailFromHeaders((await currentSession()).requestHeaders, holdingSlug, checkoutId);
}

async function nativeEcommerceCheckoutDetailFromHeaders(
  source: Pick<Headers, 'get'>,
  holdingSlug: string,
  checkoutId: string,
): Promise<NativeEcommerceCheckoutDetail> {
  if (!validId(checkoutId)) {
    throw new ApiError(422, 'ECOMMERCE_CHECKOUT_DETAIL_REQUEST_INVALID', 'Use one bounded Ecommerce checkout scope.');
  }
  const config = configuration();
  let host: string;
  if (config.holdings) {
    const target = config.holdings.find((holding) => holding.holdingSlug === holdingSlug);
    if (!target) return unavailable();
    host = new URL(target.origin).host;
    if (source.get('host') !== host) {
      throw new ApiError(409, 'WORK_CONTEXT_CHANGED', 'The work context changed.');
    }
  } else {
    const incoming = source.get('host');
    if (!incoming) return unavailable();
    host = incoming;
  }
  const headers = new Headers({ host, accept: 'application/json' });
  const cookie = source.get('cookie');
  if (cookie) headers.set('cookie', cookie);
  for (const name of [
    'x-erpx-context-company',
    'x-erpx-context-assignment',
    'x-erpx-context-revision',
    'x-erpx-context-assignment-version',
    'x-erpx-workspace-branch',
    'x-erpx-workspace-department',
  ]) {
    const value = source.get(name);
    if (value) headers.set(name, value);
  }
  let response: Response;
  try {
    response = await fetch(
      `${config.privateBaseUrl}/api/v1/holdings/${encodeURIComponent(holdingSlug)}/ecommerce/checkouts/${encodeURIComponent(checkoutId)}`,
      { method: 'GET', headers, cache: 'no-store', redirect: 'error', signal: AbortSignal.timeout(config.timeoutMs) },
    );
  } catch {
    return unavailable();
  }
  if (response.redirected) return unavailable();
  const bytes = response.body ? new Uint8Array(await response.arrayBuffer()) : new Uint8Array();
  let payload: unknown = null;
  if (bytes.byteLength <= 256 * 1024) {
    try {
      payload = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
    } catch {
      payload = null;
    }
  }
  if (!response.ok) {
    const error = record(payload) && record(payload.error) ? payload.error : null;
    throw new ApiError(
      response.status,
      typeof error?.code === 'string' && error.code.length > 0 && error.code.length <= 200
        ? error.code
        : 'NATIVE_ECOMMERCE_CHECKOUT_FAILED',
      typeof error?.message === 'string' && error.message.length > 0 && error.message.length <= 2000
        ? error.message
        : 'The Ecommerce checkout detail request failed.',
    );
  }
  return detail(payload, checkoutId);
}
