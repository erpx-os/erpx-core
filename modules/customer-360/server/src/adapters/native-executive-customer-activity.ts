import 'server-only';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { CustomerActivityItem } from '../public/customer-timeline';
import {
  boundedNativeJson,
  incomingHost,
  isInteger,
  isObject,
  isText,
  nativeTransportConfiguration,
  type NativeTransportConfiguration,
} from './native-transport';

type Configuration = NativeTransportConfiguration;

type Incoming = Pick<Headers, 'get'>;
type Send = (url: URL, headers: Headers, signal: AbortSignal) => Promise<Response>;

export class NativeCustomerActivityError extends Error {
  readonly code: string;
  readonly status?: number;
  constructor(code: string, status?: number) {
    super('The native customer activity request could not be completed.');
    this.name = 'NativeCustomerActivityError';
    this.code = code;
    this.status = status;
  }
}

const fail = (code: string, status?: number): never => {
  throw new NativeCustomerActivityError(code, status);
};
const object = isObject;
const text = isText;
const integer = isInteger;
const configuration = (raw: string): Configuration =>
  nativeTransportConfiguration(raw, fail, 'NATIVE_CUSTOMER_ACTIVITY_CONFIGURATION_INVALID');

function target(config: Configuration, incoming: Incoming, actor: WorkContext) {
  const host = incomingHost(incoming);
  const holding = host
    ? config.holdings.find((entry) => new URL(entry.origin).host === host)
    : undefined;
  if (
    !holding ||
    holding.holdingSlug !== actor.holdingSlug ||
    holding.holdingId !== actor.holdingId
  )
    return fail('NATIVE_CUSTOMER_ACTIVITY_AUTHORITY_INVALID');
  return holding;
}

const boundedJson = (response: Response): Promise<unknown> =>
  boundedNativeJson(
    response,
    512 * 1024,
    fail,
    'NATIVE_CUSTOMER_ACTIVITY_RESPONSE_INVALID',
    'NATIVE_CUSTOMER_ACTIVITY_RESPONSE_LIMIT',
  );

function row(value: unknown): CustomerActivityItem {
  if (
    !object(value) ||
    !text(value.id) ||
    !text(value.source_id) ||
    !text(value.source_type) ||
    !text(value.title) ||
    !text(value.status) ||
    !integer(value.version, 1) ||
    !integer(value.at) ||
    !text(value.href) ||
    !value.href.startsWith('/') ||
    !text(value.customer_id) ||
    !text(value.customer_name)
  )
    return fail('NATIVE_CUSTOMER_ACTIVITY_RESPONSE_INVALID');
  return value as unknown as CustomerActivityItem;
}

async function request(
  config: Configuration,
  incoming: Incoming,
  actor: WorkContext,
  params: Record<string, string | number | undefined>,
  send: Send,
) {
  const holding = target(config, incoming, actor);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/customers/activity`,
    config.privateBaseUrl,
  );
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined) url.searchParams.set(key, String(value));
  }
  const headers = new Headers({
    host: new URL(holding.origin).host,
    accept: 'application/json',
    'cache-control': 'no-cache',
    origin: holding.origin,
  });
  const cookie = incoming.get('cookie');
  if (cookie) {
    if (new TextEncoder().encode(cookie).length > 8192)
      return fail('NATIVE_CUSTOMER_ACTIVITY_COOKIE_LIMIT');
    headers.set('cookie', cookie);
  }
  const response = await send(
    url,
    headers,
    AbortSignal.timeout(config.timeoutMs),
  ).catch(() => fail('NATIVE_CUSTOMER_ACTIVITY_UNAVAILABLE'));
  const value = await boundedJson(response);
  if (response.status !== 200) {
    if (object(value) && object(value.error) && text(value.error.code))
      return fail(value.error.code, response.status);
    return fail('NATIVE_CUSTOMER_ACTIVITY_UNAVAILABLE', response.status);
  }
  if (!object(value) || !object(value.data) || !Array.isArray(value.data.rows))
    return fail('NATIVE_CUSTOMER_ACTIVITY_RESPONSE_INVALID');
  return value.data.rows.map(row);
}

const direct: Send = (url, headers, signal) =>
  fetch(url, {
    method: 'GET',
    headers: Object.fromEntries(headers),
    signal,
    cache: 'no-store',
  });

export function createNativeCustomerActivityClient(
  raw: string,
  send: Send = direct,
) {
  const config = configuration(raw);
  return {
    search: (
      incoming: Incoming,
      actor: WorkContext,
      input: {
        from: number;
        to: number;
        query: string;
        limit: number;
        cursorAt?: number;
        cursorId?: string;
      },
    ) =>
      request(
        config,
        incoming,
        actor,
        {
          from: input.from,
          to: input.to,
          query: input.query || undefined,
          limit: input.limit,
          cursorAt: input.cursorAt,
          cursorId: input.cursorId,
        },
        send,
      ),
    read: (
      incoming: Incoming,
      actor: WorkContext,
      recordId: string,
      filters: { from: number; to: number },
    ) =>
      request(
        config,
        incoming,
        actor,
        {
          from: filters.from,
          to: filters.to,
          recordId,
          limit: 1,
        },
        send,
      ).then((rows) => rows[0] ?? null),
  };
}


