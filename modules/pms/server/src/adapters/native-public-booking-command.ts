import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { REFUND_CONTEXT_CONFIG_KEY } from '@erpx/pms-server/adapters/native-refund-command';

/**
 * Fail-closed native transport for the anonymous public-booking
 * producers (`POST …/pms/public-booking/quote|offers|reservations|change-quote|cancel-quote|change-confirm|cancel-confirm|cancel|manage|document|recover|reconcile`,
 * `GET …/pms/public-booking/payment-status|catalog`, plus
 * `POST …/reconcile {paymentId}` for the POS Stripe drain caller and
 * `POST …/drain {}` for the Holding jobs sweep). The
 * Rust owner owns pricing, reservation creation, Stripe
 * settlement/allocation (reconcile and the bounded drain turn
 * included), the guest change/cancel proposal flow and the money
 * capture. Composition binds the real Stripe
 * reader/creator, booking-mail cipher and Finance capture above, so
 * every mounted action runs native-only. No SQL and no
 * TypeScript fallback: missing/invalid configuration (the same
 * slug-keyed holding configuration the refund transport reads), an
 * unknown Holding or any unexpected payload throws, never a success
 * path. The public route lane decides when to call these clients; every
 * guest booking action (catalog, offers, quote, reservation create/poll,
 * change quote/confirm, cancel, document, recover) dispatches here unconditionally.
 */
type NativePublicQuoteResult = Readonly<{
  quote: Readonly<Record<string, unknown>>;
  token: string;
}>;
type NativePublicOffersResult = readonly Readonly<{
  hotel: Readonly<Record<string, unknown>>;
  offers: readonly unknown[];
}>[];
type NativePublicCatalogResult = readonly Readonly<Record<string, unknown>>[];
type NativePublicDocumentResult = Readonly<Record<string, unknown>>;
type NativePublicRecoverResult = Readonly<{ message: string }>;
type NativePublicChangeQuoteResult = Readonly<{
  proposal: Readonly<Record<string, unknown>>;
  token: string;
}>;
/** Native `reconcile_booking_payment` outcome (`{status, paid}`). */
type NativePublicReconcileResult = Readonly<{
  status: string;
  paid: boolean;
}>;
/** Native `drain_pending_booking_payments` report for one drain turn. */
type NativePublicDrainResult = Readonly<{
  reconciled: number;
  reconcileFailed: number;
  refundsProcessed: number;
  refundsFailed: number;
}>;
type NativePublicBookingCommandTransport = (
  url: URL,
  init: Readonly<{ method: string; headers: Record<string, string>; body?: string }>,
  timeoutMs: number,
) => Promise<Response>;

const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const unavailable = (code = 'NATIVE_PMS_PUBLIC_BOOKING_UNAVAILABLE'): never => {
  throw new ApiError(503, code, 'The native public booking service is unavailable.');
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 200): value is string =>
  typeof value === 'string' && value.length > 0 && value.length <= max;
const identifier = (value: unknown): value is string =>
  text(value) && !/[\u0000-\u001f/?#\\]/.test(value as string);
const slug = (value: unknown): value is string =>
  text(value, 128) && /^[a-z0-9_-]+$/.test(value as string);
/**
 * The presented management token exactly as the public route presents
 * it: an empty string stays empty (the owner refuses it as an expired
 * link); a non-empty value must fit the native 200-char cap with no
 * whitespace or control characters (the route collapses anything else
 * to empty before dispatch, so this guard only fires for direct
 * callers).
 */
const presentedToken = (value: unknown): value is string =>
  typeof value === 'string' &&
  value.length <= 200 &&
  !/[\s\u0000-\u001f\u007f]/.test(value);

type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

function parseSettings(value: unknown): Settings {
  if (
    !record(value) ||
    typeof value.privateBaseUrl !== 'string' ||
    typeof value.timeoutMs !== 'number' ||
    !Number.isSafeInteger(value.timeoutMs) ||
    value.timeoutMs < 250 ||
    value.timeoutMs > 30_000 ||
    !Array.isArray(value.holdings) ||
    value.holdings.length < 1 ||
    value.holdings.length > 64
  )
    return unavailable('NATIVE_PMS_PUBLIC_BOOKING_CONFIGURATION_INVALID');
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return unavailable('NATIVE_PMS_PUBLIC_BOOKING_CONFIGURATION_INVALID');
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    RESERVED_PORTS.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    value.privateBaseUrl !== base.origin
  )
    return unavailable('NATIVE_PMS_PUBLIC_BOOKING_CONFIGURATION_INVALID');
  const holdings: Holding[] = [];
  for (const entry of value.holdings as unknown[]) {
    if (!record(entry) || !slug(entry.holdingSlug) || !identifier(entry.holdingId) || !text(entry.origin, 512))
      return unavailable('NATIVE_PMS_PUBLIC_BOOKING_CONFIGURATION_INVALID');
    let origin: URL;
    try {
      origin = new URL(entry.origin);
    } catch {
      return unavailable('NATIVE_PMS_PUBLIC_BOOKING_CONFIGURATION_INVALID');
    }
    if (origin.protocol !== 'https:' || origin.origin !== entry.origin || origin.username || origin.password)
      return unavailable('NATIVE_PMS_PUBLIC_BOOKING_CONFIGURATION_INVALID');
    holdings.push({ origin: entry.origin, holdingSlug: entry.holdingSlug, holdingId: entry.holdingId });
  }
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}

/** Client factory bound by the env entries below; injectable transport is test-only wiring. */
function createNativePublicBookingCommandClient(
  config: unknown,
  transport: NativePublicBookingCommandTransport = (url, init, timeoutMs) => nativeRequest(url, init, timeoutMs),
) {
  const settings = parseSettings(config);
  async function callHolding(
    incoming: Pick<Headers, 'get'>,
    holding: Holding,
    path: string,
    init: Readonly<{ method: string; body?: unknown; extraHeaders?: Record<string, string> }>,
  ): Promise<unknown> {
    const url = new URL(
      `/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/pms/public-booking/${path}`,
      settings.privateBaseUrl,
    );
    const cookie = incoming.get('cookie');
    let response: Response;
    try {
      const headers: Record<string, string> = {
        host: new URL(holding.origin).host,
        accept: 'application/json',
        'cache-control': 'no-cache',
        ...(init.method === 'POST' ? { origin: holding.origin, 'content-type': 'application/json' } : {}),
        ...(init.extraHeaders ?? {}),
        ...(cookie ? { cookie } : {}),
      };
      response = await transport(
        url,
        {
          method: init.method,
          headers,
          ...(init.body !== undefined ? { body: JSON.stringify(init.body) } : {}),
        },
        settings.timeoutMs,
      );
    } catch {
      return unavailable();
    }
    if (response.status === 200) {
      const payload = await response.json().catch((): unknown => null);
      return record(payload) ? payload.data : undefined;
    }
    const payload = await response.json().catch((): unknown => null);
    const error = record(payload) && record(payload.error) ? payload.error : undefined;
    if (response.status >= 400 && response.status < 500)
      throw new ApiError(
        response.status,
        text(error?.code, 100) ? String(error!.code) : 'PMS_PUBLIC_BOOKING_FAILED',
        text(error?.message, 300) ? String(error!.message) : 'The native public booking was rejected.',
      );
    return unavailable();
  }
  async function call(
    incoming: Pick<Headers, 'get'>,
    holdingSlug: string,
    path: string,
    init: Readonly<{ method: string; body?: unknown; extraHeaders?: Record<string, string> }>,
  ): Promise<unknown> {
    const holding = settings.holdings.find((item) => item.holdingSlug === holdingSlug);
    if (!holding) return unavailable('NATIVE_PMS_PUBLIC_BOOKING_TARGET_UNAVAILABLE');
    return callHolding(incoming, holding, path, init);
  }
  const invalid = (message: string): never => {
    throw new ApiError(422, 'PMS_PUBLIC_BOOKING_REQUEST_INVALID', message);
  };
  return {
    async quote(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
      propertyId: string,
      rooms: unknown,
    ): Promise<NativePublicQuoteResult> {
      if (!slug(holdingSlug) || !identifier(propertyId) || (propertyId as string).length > 128)
        invalid('Use one bounded public quote request.');
      if (!Array.isArray(rooms) || rooms.length < 1 || rooms.length > 10)
        invalid('Use one bounded public quote request.');
      const data = await call(incoming, holdingSlug, 'quote', {
        method: 'POST',
        body: { propertyId, rooms },
      });
      if (!record(data) || !record(data.quote) || !text(data.token, 100_000))
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return { quote: data.quote, token: data.token as string };
    },
    async offers(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
      search: unknown,
      propertyId?: string,
    ): Promise<NativePublicOffersResult> {
      if (!slug(holdingSlug) || !record(search)) invalid('Use one bounded public offers request.');
      if (propertyId !== undefined && (!identifier(propertyId) || propertyId.length > 128))
        invalid('Use one bounded public offers request.');
      const data = await call(incoming, holdingSlug, 'offers', {
        method: 'POST',
        body: propertyId === undefined ? { search } : { search, propertyId },
      });
      if (!Array.isArray(data) || data.length > 200)
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return data.map((entry) => {
        if (!record(entry) || !record(entry.hotel) || !Array.isArray(entry.offers))
          return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
        return { hotel: entry.hotel, offers: entry.offers as unknown[] };
      });
    },
    async paymentStatus(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
      attempt: string,
    ): Promise<Readonly<Record<string, unknown>>> {
      if (
        !slug(holdingSlug) ||
        !text(attempt) ||
        /[\s\u0000-\u001f\u007f]/.test(attempt)
      )
        invalid('Use one bounded booking payment-status poll.');
      const data = await call(
        incoming,
        holdingSlug,
        `payment-status?attempt=${encodeURIComponent(attempt)}`,
        { method: 'GET' },
      );
      if (!record(data) || !text(data.state, 100))
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return data;
    },
    async catalog(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
    ): Promise<NativePublicCatalogResult> {
      if (!slug(holdingSlug)) invalid('Use one bounded public catalog request.');
      const data = await call(incoming, holdingSlug, 'catalog', { method: 'GET' });
      if (!Array.isArray(data) || data.length > 200)
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return data.map((entry) => {
        if (!record(entry)) return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
        return entry;
      });
    },
    async bookingRateLimit(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
      key: string,
      limit: number,
    ): Promise<Readonly<Record<string, unknown>>> {
      if (
        !slug(holdingSlug) ||
        !text(key, 512) ||
        !Number.isInteger(limit) ||
        limit < 1 ||
        limit > 100_000
      )
        invalid('Use one bounded public booking rate-limit request.');
      const data = await call(incoming, holdingSlug, 'rate-limit', {
        method: 'POST',
        body: { key, limit },
      });
      if (!record(data)) return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return data;
    },
    /**
     * Settle one booking payment attempt by payment id (POS Stripe drain
     * caller, which holds the Holding id, not the slug: the slug/origin
     * resolve from the same holdings config, mirroring the refund settle
     * client).
     */
    async reconcileBooking(
      incoming: Pick<Headers, 'get'>,
      holdingId: string,
      paymentId: string,
    ): Promise<NativePublicReconcileResult> {
      if (
        !identifier(holdingId) ||
        !identifier(paymentId) ||
        (paymentId as string).length > 128 ||
        /[\s\u0000-\u001f\u007f]/.test(paymentId)
      )
        invalid('Use one bounded booking payment reconcile request.');
      const holding = settings.holdings.find((item) => item.holdingId === holdingId);
      if (!holding) return unavailable('NATIVE_PMS_PUBLIC_BOOKING_TARGET_UNAVAILABLE');
      const data = await callHolding(incoming, holding, 'reconcile', {
        method: 'POST',
        body: { paymentId },
      });
      if (!record(data) || !text(data.status, 100) || typeof data.paid !== 'boolean')
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return { status: data.status as string, paid: data.paid };
    },
    /**
     * Drain one bounded booking-payment turn (Holding jobs sweep, which
     * holds the Holding id, not the slug: the slug/origin resolve from
     * the same holdings config, mirroring the reconcile client above).
     */
    async drainBookingPayments(
      incoming: Pick<Headers, 'get'>,
      holdingId: string,
    ): Promise<NativePublicDrainResult> {
      if (!identifier(holdingId))
        invalid('Use one bounded booking payment drain request.');
      const holding = settings.holdings.find((item) => item.holdingId === holdingId);
      if (!holding) return unavailable('NATIVE_PMS_PUBLIC_BOOKING_TARGET_UNAVAILABLE');
      const data = await callHolding(incoming, holding, 'drain', {
        method: 'POST',
        body: {},
      });
      const count = (value: unknown): value is number =>
        typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
      if (
        !record(data) ||
        !count(data.reconciled) ||
        !count(data.reconcileFailed) ||
        !count(data.refundsProcessed) ||
        !count(data.refundsFailed)
      )
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return {
        reconciled: data.reconciled as number,
        reconcileFailed: data.reconcileFailed as number,
        refundsProcessed: data.refundsProcessed as number,
        refundsFailed: data.refundsFailed as number,
      };
    },
    async createReservation(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
      raw: unknown,
      idempotencyKey: string,
    ): Promise<Readonly<Record<string, unknown>>> {
      if (!slug(holdingSlug) || !record(raw) || !text(idempotencyKey))
        invalid('Use one bounded public reservation request.');
      const data = await call(incoming, holdingSlug, 'reservations', {
        method: 'POST',
        body: raw,
        extraHeaders: { 'idempotency-key': idempotencyKey },
      });
      if (!record(data) || !text(data.id) || !text(data.state, 100))
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return data;
    },
    async changeQuote(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
      token: string,
      kind: 'change' | 'cancel',
      raw: unknown,
    ): Promise<NativePublicChangeQuoteResult> {
      if (!slug(holdingSlug) || !presentedToken(token) || !record(raw))
        invalid('Use one bounded public booking change quote request.');
      const data = await call(incoming, holdingSlug, kind === 'change' ? 'change-quote' : 'cancel-quote', {
        method: 'POST',
        body: raw,
        extraHeaders: { authorization: `Bearer ${token}` },
      });
      if (!record(data) || !record(data.proposal) || !text(data.token, 100_000))
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return { proposal: data.proposal, token: data.token as string };
    },
    async changeConfirm(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
      token: string,
      proposalToken: string,
      idempotencyKey: string,
      kind: 'change' | 'cancel',
    ): Promise<Readonly<Record<string, unknown>>> {
      if (
        !slug(holdingSlug) ||
        !presentedToken(token) ||
        !text(proposalToken, 100_000) ||
        !text(idempotencyKey) ||
        (kind !== 'change' && kind !== 'cancel')
      )
        invalid('Use one bounded public booking change confirm request.');
      const data = await call(
        incoming,
        holdingSlug,
        kind === 'change' ? 'change-confirm' : 'cancel-confirm',
        {
          method: 'POST',
          body: { proposalToken },
          extraHeaders: {
            authorization: `Bearer ${token}`,
            'idempotency-key': idempotencyKey,
          },
        },
      );
      if (!record(data) || !text(data.id) || !text(data.state, 100))
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return data;
    },
    async cancelReservation(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
      token: string,
    ): Promise<Readonly<Record<string, unknown>>> {
      if (!slug(holdingSlug) || !presentedToken(token))
        invalid('Use one bounded public booking cancel request.');
      const data = await call(incoming, holdingSlug, 'cancel', {
        method: 'POST',
        body: {},
        extraHeaders: { authorization: `Bearer ${token}` },
      });
      if (!record(data) || !text(data.id) || !text(data.state, 100))
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return data;
    },
    async manage(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
      token: string,
    ): Promise<Readonly<Record<string, unknown>>> {
      if (!slug(holdingSlug) || !presentedToken(token))
        invalid('Use one bounded public booking manage request.');
      const data = await call(incoming, holdingSlug, 'manage', {
        method: 'POST',
        body: {},
        extraHeaders: { authorization: `Bearer ${token}` },
      });
      if (
        !record(data) ||
        !text(data.id) ||
        !text(data.state, 100) ||
        !record(data.purchases) ||
        typeof data.purchases.newWork !== 'boolean' ||
        typeof data.purchases.settleExisting !== 'boolean' ||
        typeof data.purchases.history !== 'boolean' ||
        !Array.isArray(data.refunds) ||
        data.refunds.length > 1000 ||
        !Array.isArray(data.documents) ||
        data.documents.length > 100 ||
        !Array.isArray(data.editableRates)
      )
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return data;
    },
    async document(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
      token: string,
      raw: unknown,
    ): Promise<NativePublicDocumentResult> {
      if (
        !slug(holdingSlug) ||
        !presentedToken(token) ||
        !record(raw) ||
        !text(raw.id, 128) ||
        Object.keys(raw).length !== 1
      )
        invalid('Use one bounded public booking document request.');
      const data = await call(incoming, holdingSlug, 'document', {
        method: 'POST',
        body: raw,
        extraHeaders: { authorization: `Bearer ${token}` },
      });
      if (
        !record(data) ||
        !text(data.number) ||
        !text(data.kind) ||
        typeof data.issuedAt !== 'number' ||
        !Number.isSafeInteger(data.issuedAt) ||
        !Array.isArray(data.entries)
      )
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return data;
    },
    async recover(
      incoming: Pick<Headers, 'get'>,
      holdingSlug: string,
      raw: unknown,
    ): Promise<NativePublicRecoverResult> {
      if (
        !slug(holdingSlug) ||
        !record(raw) ||
        !text(raw.number, 100) ||
        !text(raw.email, 254)
      )
        invalid('Use one bounded public booking recover request.');
      const data = await call(incoming, holdingSlug, 'recover', {
        method: 'POST',
        body: raw,
      });
      if (!record(data) || !text(data.message, 300))
        return unavailable('NATIVE_PMS_PUBLIC_BOOKING_RESPONSE_INVALID');
      return { message: data.message as string };
    },
  };
}

function envClient(): ReturnType<typeof createNativePublicBookingCommandClient> {
  const raw = process.env[REFUND_CONTEXT_CONFIG_KEY];
  if (raw === undefined) return unavailable('NATIVE_PMS_PUBLIC_BOOKING_CONFIGURATION_REQUIRED');
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return unavailable('NATIVE_PMS_PUBLIC_BOOKING_CONFIGURATION_INVALID');
  }
  return createNativePublicBookingCommandClient(parsed);
}

/** Env-bound quote entry: native-only; absent configuration fails closed. */
export async function nativePublicQuoteCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  propertyId: string,
  rooms: unknown,
): Promise<NativePublicQuoteResult> {
  return envClient().quote(incoming, holdingSlug, propertyId, rooms);
}

/** Env-bound offers entry: native-only; absent configuration fails closed. */
export async function nativePublicOffersCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  search: unknown,
  propertyId?: string,
): Promise<NativePublicOffersResult> {
  return envClient().offers(incoming, holdingSlug, search, propertyId);
}

/** Env-bound payment-status poll entry: native-only settlement read. */
export async function nativeBookingPaymentStatusCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  attempt: string,
): Promise<Readonly<Record<string, unknown>>> {
  return envClient().paymentStatus(incoming, holdingSlug, attempt);
}

/** Env-bound public catalog entry: native-only; no TS fallback. */
export async function nativePublicCatalogCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
): Promise<NativePublicCatalogResult> {
  return envClient().catalog(incoming, holdingSlug);
}

/** Env-bound booking-payment reconcile entry: native-only; no TS fallback. */
/** Env-bound rate-limit entry: native-only; no TS fallback. */
export async function nativeBookingRateLimitCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  key: string,
  limit: number,
): Promise<Readonly<Record<string, unknown>>> {
  return envClient().bookingRateLimit(incoming, holdingSlug, key, limit);
}

export async function nativeReconcileBookingCommand(
  incoming: Pick<Headers, 'get'>,
  holdingId: string,
  paymentId: string,
): Promise<NativePublicReconcileResult> {
  return envClient().reconcileBooking(incoming, holdingId, paymentId);
}

/** Env-bound booking-payment drain entry: native-only; no TS fallback. */
export async function nativeDrainBookingPaymentsCommand(
  incoming: Pick<Headers, 'get'>,
  holdingId: string,
): Promise<NativePublicDrainResult> {
  return envClient().drainBookingPayments(incoming, holdingId);
}

/** Env-bound reservation creation entry: native-only; no TS fallback. */
export async function nativeCreateReservationCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  raw: unknown,
  idempotencyKey: string,
): Promise<Readonly<Record<string, unknown>>> {
  return envClient().createReservation(incoming, holdingSlug, raw, idempotencyKey);
}

/** Env-bound guest change/cancel quote entry: native-only; no TS fallback. */
export async function nativePublicChangeQuoteCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  token: string,
  kind: 'change' | 'cancel',
  raw: unknown,
): Promise<NativePublicChangeQuoteResult> {
  return envClient().changeQuote(incoming, holdingSlug, token, kind, raw);
}

/** Env-bound guest change/cancel confirm entry: native-only; no TS fallback. */
export async function nativePublicChangeConfirmCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  token: string,
  proposalToken: string,
  idempotencyKey: string,
  kind: 'change' | 'cancel',
): Promise<Readonly<Record<string, unknown>>> {
  return envClient().changeConfirm(incoming, holdingSlug, token, proposalToken, idempotencyKey, kind);
}

/** Env-bound guest whole-booking cancel entry: native-only; no TS fallback. */
export async function nativeCancelReservationCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  token: string,
): Promise<Readonly<Record<string, unknown>>> {
  return envClient().cancelReservation(incoming, holdingSlug, token);
}

/** Env-bound guest booking manage entry: native-only; no TS fallback. */
export async function nativeManageBookingCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  token: string,
): Promise<Readonly<Record<string, unknown>>> {
  return envClient().manage(incoming, holdingSlug, token);
}

/** Env-bound guest booking document entry: native-only; no TS fallback. */
export async function nativeGuestBookingDocumentCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  token: string,
  raw: unknown,
): Promise<NativePublicDocumentResult> {
  return envClient().document(incoming, holdingSlug, token, raw);
}

/** Env-bound public booking recover entry: native-only; no TS fallback. */
export async function nativeRecoverBookingCommand(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  raw: unknown,
): Promise<NativePublicRecoverResult> {
  return envClient().recover(incoming, holdingSlug, raw);
}
