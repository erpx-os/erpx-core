import 'server-only';
import { Agent, request as httpRequest } from 'node:http';
import { Readable } from 'node:stream';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import {
  nativeOperationsConfiguration,
  type NativeOperationsConfiguration,
} from './native-operations';

/**
 * Strict private-loopback transport for the native Operations staff-settings
 * writes. The retained Next route forwards the caller's Host, Origin, session
 * cookie and selected Work context; no TypeScript SQL or writer fallback is
 * attempted when this client is used.
 */
export type NativeStaffSettingsOperation =
  | 'staff.level.create'
  | 'staff.level.update'
  | 'staff.level.assign'
  | 'staff.department.head';

export type NativeStaffSettingsInput = Readonly<{
  operation: NativeStaffSettingsOperation;
  /** Existing level, engagement or department id; absent on level create. */
  id?: string;
  key: string;
  /** Already schema-validated camel-case owner input. */
  body: unknown;
}>;

export type NativeStaffSettingsReceipt = Readonly<{
  id: string;
  operation: NativeStaffSettingsOperation;
  version: number;
}>;

type Row = Record<string, unknown>;
type Holding = Readonly<{ holdingSlug: string; origin: string }>;
type Configuration = Readonly<{
  base: URL;
  holdings: Map<string, Holding>;
  timeoutMs: number;
}>;

const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const contextHeaders = [
  'x-erpx-context-company',
  'x-erpx-context-assignment',
  'x-erpx-context-revision',
  'x-erpx-context-assignment-version',
] as const;
const operations = new Set<NativeStaffSettingsOperation>([
  'staff.level.create',
  'staff.level.update',
  'staff.level.assign',
  'staff.department.head',
]);

const record = (value: unknown): value is Row =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 4096): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown, max = 180): value is string =>
  text(value, max) && value.length > 0 && !value.includes('/') && !value.includes('\\');
const integer = (value: unknown, min = 0): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= min;

function unavailable(): never {
  throw new ApiError(503, 'NATIVE_STAFF_SETTINGS_UNAVAILABLE', 'The native staff settings write is unavailable.');
}
function invalid(): never {
  throw new ApiError(422, 'NATIVE_STAFF_SETTINGS_REQUEST_INVALID', 'Review the staff settings request.');
}

function configuration(raw: string | undefined): Configuration {
  if (raw === undefined) return unavailable();
  let value: NativeOperationsConfiguration;
  try {
    value = nativeOperationsConfiguration(raw);
  } catch {
    return unavailable();
  }
  if (!value.privateBaseUrl || !integer(value.timeoutMs, 250) || value.timeoutMs > 30_000)
    return unavailable();
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return unavailable();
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
    value.privateBaseUrl !== base.origin
  )
    return unavailable();
  const holdings = new Map<string, Holding>();
  for (const holding of value.holdings) {
    let origin: URL;
    try {
      origin = new URL(holding.origin);
    } catch {
      return unavailable();
    }
    if (
      origin.protocol !== 'https:' ||
      holding.origin !== origin.origin ||
      origin.username ||
      origin.password ||
      !identifier(holding.holdingSlug, 128) ||
      !/^[a-z0-9_-]+$/.test(holding.holdingSlug) ||
      !identifier(holding.holdingId, 200) ||
      holdings.has(origin.host)
    )
      return unavailable();
    holdings.set(origin.host, { holdingSlug: holding.holdingSlug, origin: holding.origin });
  }
  return { base, holdings, timeoutMs: value.timeoutMs };
}

function path(input: NativeStaffSettingsInput): string | undefined {
  const slug = '{slug}';
  if (input.operation === 'staff.level.create')
    return input.id === undefined
      ? `/api/v1/holdings/${slug}/staff-settings/levels`
      : undefined;
  if (input.operation === 'staff.level.update')
    return input.id === undefined
      ? undefined
      : `/api/v1/holdings/${slug}/staff-settings/levels/${encodeURIComponent(input.id)}`;
  if (input.operation === 'staff.level.assign')
    return input.id === undefined
      ? undefined
      : `/api/v1/holdings/${slug}/staff-settings/engagements/${encodeURIComponent(input.id)}/level`;
  return input.id === undefined
    ? undefined
    : `/api/v1/holdings/${slug}/staff-settings/departments/${encodeURIComponent(input.id)}/head`;
}

function receipt(value: unknown, input: NativeStaffSettingsInput): NativeStaffSettingsReceipt {
  if (
    !record(value) ||
    Object.keys(value).length !== 3 ||
    !identifier(value.id) ||
    value.operation !== input.operation ||
    !integer(value.version, 1)
  )
    return unavailable();
  if (input.id !== undefined && value.id !== input.id) return unavailable();
  if (input.operation === 'staff.level.create' && !String(value.id).startsWith('level-'))
    return unavailable();
  return value as unknown as NativeStaffSettingsReceipt;
}

async function boundedBytes(response: Response, limit: number): Promise<Uint8Array> {
  if (!response.body) return new Uint8Array();
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let bytes = 0;
  try {
    for (;;) {
      const next = await reader.read();
      if (next.done) break;
      bytes += next.value.byteLength;
      if (bytes > limit) {
        await reader.cancel();
        return invalid();
      }
      chunks.push(next.value);
    }
  } finally {
    reader.releaseLock();
  }
  const data = new Uint8Array(bytes);
  let offset = 0;
  for (const chunk of chunks) {
    data.set(chunk, offset);
    offset += chunk.length;
  }
  return data;
}

async function reply(response: Response): Promise<unknown> {
  const contentType = response.headers.get('content-type')?.split(';')[0]?.trim();
  if (response.status !== 200) {
    const body = await boundedBytes(response, 64 * 1024);
    let code: string | undefined;
    let message: string | undefined;
    if (contentType === 'application/json') {
      try {
        const value: unknown = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(body));
        if (record(value) && record(value.error)) {
          if (text(value.error.code, 200)) code = value.error.code;
          if (text(value.error.message, 2000)) message = value.error.message;
        }
      } catch {
        // A malformed owner error keeps the bounded transport failure.
      }
    }
    throw new ApiError(
      response.status >= 400 && response.status <= 599 ? response.status : 503,
      code ?? 'NATIVE_STAFF_SETTINGS_UNAVAILABLE',
      message ?? 'The native staff settings write is unavailable.',
    );
  }
  if (contentType !== 'application/json') return unavailable();
  const body = await boundedBytes(response, 64 * 1024);
  try {
    const value: unknown = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(body));
    if (!record(value) || !Object.hasOwn(value, 'data') || Object.keys(value).length !== 1)
      return unavailable();
    return value.data;
  } catch {
    return unavailable();
  }
}

/** Fresh bounded socket; bypasses patched fetch, HMR and ambient proxies. */
function direct(url: URL, headers: Headers, body: Uint8Array, signal: AbortSignal): Promise<Response> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({
      keepAlive: false,
      maxSockets: 1,
      maxTotalSockets: 1,
      proxyEnv: {} as import('node:http').ProxyEnv,
    });
    const outgoing = httpRequest(
      url,
      {
        method: 'POST',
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
          for (let i = 0; i < incoming.rawHeaders.length; i += 2)
            values.append(incoming.rawHeaders[i]!, incoming.rawHeaders[i + 1]!);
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

export async function nativeStaffSettingsCommand(
  request: Request,
  holdingSlug: string,
  input: NativeStaffSettingsInput,
): Promise<NativeStaffSettingsReceipt> {
  const config = configuration(process.env.ERPX_NATIVE_OPERATIONS_CONFIG);
  if (!operations.has(input.operation)) return invalid();
  if (!identifier(holdingSlug, 128) || !/^[a-z0-9_-]+$/.test(holdingSlug)) return invalid();
  if (input.id !== undefined && !identifier(input.id)) return invalid();
  if (typeof input.key !== 'string' || !/^[A-Za-z0-9:_.-]{8,180}$/.test(input.key)) return invalid();
  const suffix = path(input);
  if (!suffix) return invalid();
  const host = request.headers.get('host');
  const holding = host ? config.holdings.get(host) : undefined;
  if (!holding || holding.holdingSlug !== holdingSlug)
    throw new ApiError(404, 'NOT_FOUND', 'Staff resource not found.');
  const origin = request.headers.get('origin');
  if (origin !== holding.origin)
    throw new ApiError(403, 'ORIGIN_FORBIDDEN', 'Use the application origin.');
  for (const name of contextHeaders) {
    const value = request.headers.get(name);
    if (value === null || !text(value, 200))
      throw new ApiError(
        409,
        'WORK_CONTEXT_CHANGED',
        'Your work role changed. Reload and review before retrying.',
      );
  }
  const body = new TextEncoder().encode(JSON.stringify(input.body));
  if (body.byteLength === 0 || body.byteLength > 64 * 1024) return invalid();
  const headers = new Headers({
    host: host!,
    origin,
    accept: 'application/json',
    'cache-control': 'no-cache',
    'content-type': 'application/json',
    'idempotency-key': input.key,
  });
  for (const name of contextHeaders) {
    const value = request.headers.get(name);
    if (value !== null) headers.set(name, value);
  }
  const cookie = request.headers.get('cookie');
  if (cookie) {
    if (new TextEncoder().encode(cookie).length > 8192)
      throw new ApiError(431, 'NATIVE_STAFF_SETTINGS_COOKIE_LIMIT', 'Use a smaller session cookie.');
    headers.set('cookie', cookie);
  }
  const url = new URL(suffix.replace('{slug}', encodeURIComponent(holdingSlug)), config.base);
  const controller = new AbortController();
  const cancel = () => controller.abort();
  request.signal.addEventListener('abort', cancel, { once: true });
  if (request.signal.aborted) controller.abort();
  const timer = setTimeout(cancel, config.timeoutMs);
  try {
    let response: Response;
    try {
      response = await direct(url, headers, body, controller.signal);
    } catch {
      return unavailable();
    }
    return receipt(await reply(response), input);
  } finally {
    clearTimeout(timer);
    request.signal.removeEventListener('abort', cancel);
  }
}

export function nativeStaffSettingsAvailable(): boolean {
  return process.env.ERPX_NATIVE_OPERATIONS_CONFIG !== undefined;
}
