import 'server-only';
import { Agent, request } from 'node:http';
import { Readable } from 'node:stream';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { CustomerNotesView } from '../public/customer-notes';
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

class NativeCustomerNotesError extends Error {
  readonly code: string;
  readonly status?: number;
  constructor(code: string, status?: number) {
    super('The native customer notes request could not be completed.');
    this.name = 'NativeCustomerNotesError';
    this.code = code;
    this.status = status;
  }
}

const fail = (code: string, status?: number): never => {
  throw new NativeCustomerNotesError(code, status);
};
const object = isObject;
const text = isText;
const integer = isInteger;
const nullable = (value: unknown) => value === null || text(value);

const configuration = (raw: string): Configuration =>
  nativeTransportConfiguration(raw, fail, 'NATIVE_CUSTOMER_NOTES_CONFIGURATION_INVALID');

function targetOf(config: Configuration, incoming: Incoming, actor: WorkContext) {
  const host = incomingHost(incoming);
  const found = host
    ? config.holdings.find((holding) => new URL(holding.origin).host === host)
    : undefined;
  if (!found || found.holdingSlug !== actor.holdingSlug || found.holdingId !== actor.holdingId)
    return fail('NATIVE_CUSTOMER_NOTES_AUTHORITY_INVALID');
  return found;
}

function directHttp(
  method: 'GET' | 'POST',
  url: URL,
  headers: Headers,
  body: string | undefined,
  signal: AbortSignal,
): Promise<Response> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({
      keepAlive: false,
      maxSockets: 1,
      maxTotalSockets: 1,
      proxyEnv: {} as import('node:http').ProxyEnv,
    });
    const outgoing = request(
      url,
      {
        method,
        agent,
        headers: { ...Object.fromEntries(headers) },
        signal,
        maxHeaderSize: 8192,
      },
      (incoming) => {
        incoming.once('close', () => agent.destroy());
        try {
          const status = incoming.statusCode ?? 502;
          const values = new Headers();
          for (let index = 0; index < incoming.rawHeaders.length; index += 2)
            values.append(incoming.rawHeaders[index]!, incoming.rawHeaders[index + 1]!);
          resolve(
            new Response(Readable.toWeb(incoming) as unknown as ReadableStream<Uint8Array>, {
              status: status >= 200 && status <= 599 ? status : 502,
              headers: values,
            }),
          );
        } catch (error) {
          incoming.destroy();
          agent.destroy();
          reject(error);
        }
      },
    );
    outgoing.once('error', (error) => {
      agent.destroy();
      reject(error);
    });
    outgoing.end(body);
  });
}

const boundedJson = (response: Response): Promise<unknown> =>
  boundedNativeJson(
    response,
    256 * 1024,
    fail,
    'NATIVE_CUSTOMER_NOTES_RESPONSE_INVALID',
    'NATIVE_CUSTOMER_NOTES_RESPONSE_LIMIT',
  );

function page(value: unknown): CustomerNotesView {
  if (!object(value)) return fail('NATIVE_CUSTOMER_NOTES_RESPONSE_INVALID');
  const customer = value.customer;
  if (
    !object(customer) ||
    !text(customer.id) ||
    !text(customer.name) ||
    !text(customer.code) ||
    !integer(customer.version, 1) ||
    typeof value.canCreate !== 'boolean' ||
    !Array.isArray(value.notes) ||
    !Array.isArray(value.history)
  )
    return fail('NATIVE_CUSTOMER_NOTES_RESPONSE_INVALID');
  const order = value.order;
  if (
    order !== undefined &&
    (!object(order) ||
      !text(order.id) ||
      !text(order.party_id) ||
      !text(order.party_name) ||
      !text(order.number) ||
      !integer(order.version, 1))
  )
    return fail('NATIVE_CUSTOMER_NOTES_RESPONSE_INVALID');
  for (const note of value.notes) {
    if (
      !object(note) ||
      !text(note.id) ||
      !text(note.company_id) ||
      !text(note.customer_id) ||
      !nullable(note.order_id) ||
      !text(note.channel) ||
      !integer(note.occurred_at) ||
      !text(note.body) ||
      !text(note.status) ||
      !integer(note.version, 1) ||
      !text(note.created_by) ||
      !integer(note.created_at) ||
      !integer(note.updated_at) ||
      typeof note.canChange !== 'boolean'
    )
      return fail('NATIVE_CUSTOMER_NOTES_RESPONSE_INVALID');
  }
  for (const row of value.history) {
    if (
      !object(row) ||
      !text(row.id) ||
      !text(row.note_id) ||
      !integer(row.version, 1) ||
      !text(row.action) ||
      !text(row.body) ||
      !text(row.reason) ||
      !text(row.actor_id) ||
      !integer(row.created_at)
    )
      return fail('NATIVE_CUSTOMER_NOTES_RESPONSE_INVALID');
  }
  return value as unknown as CustomerNotesView;
}

export function createNativeCustomerNotesClient(
  raw: string,
  send: typeof directHttp = directHttp,
) {
  const config = configuration(raw);
  return async (
    incoming: Incoming,
    actor: WorkContext,
    input: { customerId?: string; orderId?: string },
  ): Promise<CustomerNotesView> => {
    const target = targetOf(config, incoming, actor);
    if ((input.customerId === undefined) === (input.orderId === undefined))
      return fail('NATIVE_CUSTOMER_NOTES_AUTHORITY_INVALID');
    const url = new URL(
      `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/customer-notes`,
      config.privateBaseUrl,
    );
    if (input.customerId) url.searchParams.set('customerId', input.customerId);
    if (input.orderId) url.searchParams.set('orderId', input.orderId);
    const headers = new Headers({
      host: new URL(target.origin).host,
      accept: 'application/json',
      'cache-control': 'no-cache',
      origin: target.origin,
    });
    const cookie = incoming.get('cookie');
    if (cookie) {
      if (new TextEncoder().encode(cookie).length > 8192)
        return fail('NATIVE_CUSTOMER_NOTES_COOKIE_LIMIT');
      headers.set('cookie', cookie);
    }
    const response = await send(
      'GET',
      url,
      headers,
      undefined,
      AbortSignal.timeout(config.timeoutMs),
    ).catch(() => fail('NATIVE_CUSTOMER_NOTES_UNAVAILABLE'));
    const value = await boundedJson(response);
    if (response.status !== 200) {
      if (object(value) && object(value.error) && text(value.error.code))
        return fail(value.error.code, response.status);
      return fail('NATIVE_CUSTOMER_NOTES_UNAVAILABLE', response.status);
    }
    if (!object(value) || !('data' in value))
      return fail('NATIVE_CUSTOMER_NOTES_RESPONSE_INVALID');
    return page(value.data);
  };
}

