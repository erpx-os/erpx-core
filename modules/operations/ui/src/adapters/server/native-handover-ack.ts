import 'server-only';
import type { HandoverAcknowledgement } from '@erpx/operations-server/public/handover';
import {
  nativeOperationsConfiguration,
  type NativeOperationsConfiguration,
} from './native-operations';

/** Strict owner transport for the native handover acknowledgement POST. */
export type NativeHandoverAckInput = Readonly<{
  holdingSlug: string;
  postId: string;
  companyId: string;
  userId: string;
  key: string;
  version?: string | undefined;
}>;

/** Owner-adapter call: authority comes from the trusted work context holding,
 *  never from browser headers. The browser client below stays CSRF-strict. */
export type NativeHandoverAckServerInput = NativeHandoverAckInput &
  Readonly<{ holdingId: string }>;

/** A fresh six-field view or the retained three-field replay receipt. */
export type NativeHandoverAckView =
  | HandoverAcknowledgement
  | Pick<HandoverAcknowledgement, 'postId' | 'postVersion' | 'acknowledged'>;

export class NativeHandoverAckError extends Error {
  readonly code: string;
  readonly status?: number;
  constructor(code: string, status?: number, message?: string) {
    super(message ?? 'The native handover acknowledgement could not be completed.');
    this.name = 'NativeHandoverAckError';
    this.code = code;
    this.status = status;
  }
}

const fail = (code: string, status?: number, message?: string): never => {
  throw new NativeHandoverAckError(code, status, message);
};
const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 4096): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown, max = 200): value is string =>
  text(value, max) && value.length > 0 && !/[\s'"<>]/.test(value);
const safeInteger = (value: unknown, min = 0): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= min;

function configuration(raw: string | undefined) {
  if (raw === undefined) return fail('NATIVE_OPERATIONS_UNAVAILABLE', 503);
  let value: NativeOperationsConfiguration;
  try {
    value = nativeOperationsConfiguration(raw);
  } catch {
    return fail('NATIVE_OPERATIONS_CONFIGURATION_INVALID', 503);
  }
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return fail('NATIVE_OPERATIONS_CONFIGURATION_INVALID', 503);
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    reserved.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    value.privateBaseUrl !== base.origin ||
    !safeInteger(value.timeoutMs, 250) ||
    value.timeoutMs > 30_000 ||
    !Array.isArray(value.holdings) ||
    value.holdings.length < 1 ||
    value.holdings.length > 64
  )
    return fail('NATIVE_OPERATIONS_CONFIGURATION_INVALID', 503);
  const holdings = new Map<
    string,
    { origin: string; host: string; holdingSlug: string; holdingId: string }
  >();
  for (const holding of value.holdings) {
    if (!record(holding)) return fail('NATIVE_OPERATIONS_CONFIGURATION_INVALID', 503);
    let origin: URL;
    try {
      origin = new URL(holding.origin as string);
    } catch {
      return fail('NATIVE_OPERATIONS_CONFIGURATION_INVALID', 503);
    }
    if (
      origin.protocol !== 'https:' ||
      holding.origin !== origin.origin ||
      origin.username ||
      origin.password ||
      !identifier(holding.holdingSlug, 128) ||
      !/^[a-z0-9_-]+$/.test(holding.holdingSlug as string) ||
      !identifier(holding.holdingId, 200) ||
      holdings.has(origin.host)
    )
      return fail('NATIVE_OPERATIONS_CONFIGURATION_INVALID', 503);
    holdings.set(origin.host, {
      origin: holding.origin as string,
      host: origin.host,
      holdingSlug: holding.holdingSlug as string,
      holdingId: holding.holdingId as string,
    });
  }
  return { base, holdings, timeoutMs: value.timeoutMs };
}

function validate(input: NativeHandoverAckInput) {
  if (!identifier(input.holdingSlug, 128) || !/^[a-z0-9_-]+$/.test(input.holdingSlug))
    return fail('NATIVE_HANDOVER_ACK_REQUEST_INVALID');
  if (!identifier(input.postId) || !identifier(input.companyId) || !identifier(input.userId))
    return fail('NATIVE_HANDOVER_ACK_REQUEST_INVALID');
  if (typeof input.key !== 'string' || !/^[a-f0-9-]{36}$/i.test(input.key))
    return fail('COMMAND_KEY_REQUIRED', 422, 'Provide a valid confirmation key.');
  if (
    input.version !== undefined &&
    (typeof input.version !== 'string' ||
      !/^[1-9][0-9]{0,15}$/.test(input.version) ||
      !Number.isSafeInteger(Number(input.version)))
  )
    return fail('HANDOVER_VERSION_INVALID', 422, 'Provide the handover version shown on this page.');
}

function view(value: unknown, input: NativeHandoverAckInput): NativeHandoverAckView {
  if (!record(value)) return fail('NATIVE_HANDOVER_ACK_RESPONSE_INVALID');
  const keys = Object.keys(value).sort();
  const full = ['acknowledged', 'acknowledgedCount', 'canAcknowledge', 'postId', 'postVersion', 'recipientCount'];
  const replay = ['acknowledged', 'postId', 'postVersion'];
  const shape = JSON.stringify(keys) === JSON.stringify([...full].sort())
    ? 'full'
    : JSON.stringify(keys) === JSON.stringify([...replay].sort())
      ? 'replay'
      : null;
  if (shape === null) return fail('NATIVE_HANDOVER_ACK_RESPONSE_INVALID');
  if (
    value.postId !== input.postId ||
    !safeInteger(value.postVersion, 1) ||
    typeof value.acknowledged !== 'boolean'
  )
    return fail('NATIVE_HANDOVER_ACK_RESPONSE_INVALID');
  if (shape === 'full') {
    if (
      typeof value.canAcknowledge !== 'boolean' ||
      !safeInteger(value.recipientCount, 0) ||
      value.recipientCount > 10_000 ||
      !safeInteger(value.acknowledgedCount, 0) ||
      value.acknowledgedCount > value.recipientCount
    )
      return fail('NATIVE_HANDOVER_ACK_RESPONSE_INVALID');
  }
  return value as unknown as NativeHandoverAckView;
}

async function errorFrom(response: Response): Promise<never> {
  const raw = await response.text().catch(() => '');
  let code = 'NATIVE_HANDOVER_ACK_FAILED';
  let message = 'The handover acknowledgement failed.';
  if (raw.length <= 64 * 1024) {
    try {
      const payload: unknown = JSON.parse(raw);
      if (record(payload) && record(payload.error)) {
        if (text(payload.error.code, 200)) code = payload.error.code;
        if (text(payload.error.message, 2000)) message = payload.error.message;
      }
    } catch {
      // A malformed owner error keeps the bounded transport failure.
    }
  }
  return fail(code, response.status, message);
}

function acknowledgementUrl(base: URL, input: NativeHandoverAckInput): URL {
  return new URL(
    `/api/v1/holdings/${encodeURIComponent(input.holdingSlug)}/handover/${encodeURIComponent(input.postId)}/acknowledgement`,
    base,
  );
}

/** POST through the private owner router. No TypeScript SQL, no silent
 *  fallback: an invalid owner reply throws instead of merging. */
async function post(
  timeoutMs: number,
  url: URL,
  headers: Headers,
  input: NativeHandoverAckInput,
): Promise<NativeHandoverAckView> {
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST',
      headers,
      redirect: 'error',
      cache: 'no-store',
      signal: AbortSignal.timeout(timeoutMs),
    });
  } catch {
    return fail('NATIVE_OPERATIONS_UNAVAILABLE', 503);
  }
  if (!response.ok) return errorFrom(response);
  let payload: unknown;
  try {
    payload = await response.json();
  } catch {
    return fail('NATIVE_HANDOVER_ACK_RESPONSE_INVALID');
  }
  if (!record(payload) || !Object.hasOwn(payload, 'data'))
    return fail('NATIVE_HANDOVER_ACK_RESPONSE_INVALID');
  return view(payload.data, input);
}

/** Server-to-server acknowledgement for owner adapters. The Holding authority
 *  is resolved from the trusted work context (`holdingId` + `holdingSlug`)
 *  against the same registered config; Origin and Host are taken from that
 *  entry. */
export async function nativeAcknowledgeHandoverServer(
  input: NativeHandoverAckServerInput,
): Promise<NativeHandoverAckView> {
  validate(input);
  if (!identifier(input.holdingId)) return fail('NATIVE_HANDOVER_ACK_REQUEST_INVALID');
  const config = configuration(process.env.ERPX_NATIVE_OPERATIONS_CONFIG);
  const matches = [...config.holdings.values()].filter(
    (holding) =>
      holding.holdingSlug === input.holdingSlug && holding.holdingId === input.holdingId,
  );
  if (matches.length !== 1) return fail('NATIVE_OPERATIONS_AUTHORITY_INVALID', 403);
  const holding = matches[0]!;
  const headers = new Headers({
    host: holding.host,
    origin: holding.origin,
    accept: 'application/json',
    'content-type': 'application/json',
    'cache-control': 'no-cache',
    'x-erpx-context-company': input.companyId,
    'x-erpx-context-user': input.userId,
    'idempotency-key': input.key,
  });
  if (input.version !== undefined) headers.set('x-erpx-handover-version', input.version);
  return post(config.timeoutMs, acknowledgementUrl(config.base, input), headers, input);
}
