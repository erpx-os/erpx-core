import 'server-only';
import { Agent, request } from 'node:http';
import { Readable } from 'node:stream';

/**
 * Minimal Node HTTP transport for private loopback calls that must carry an
 * explicit `Host` header. Node's fetch forbids overriding `Host`, so every
 * native transport that selects a registered Holding uses this helper instead.
 * Callers keep their own validation and fail-closed policy; the shared
 * `nativeConfiguration` parser below owns the common private-base and
 * Holding configuration shape.
 */
export function nativeRequest(
  url: URL,
  init: Readonly<{
    method?: string;
    headers: Record<string, string>;
    body?: string | Uint8Array;
    signal?: AbortSignal;
  }>,
  timeoutMs: number,
): Promise<Response> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({
      keepAlive: false,
      maxSockets: 1,
      maxTotalSockets: 1,
      proxyEnv: {} as import('node:http').ProxyEnv,
    });
    const body = init.body;
    const headers: Record<string, string> = { ...init.headers };
    if (body !== undefined) headers['content-length'] = String(typeof body === 'string' ? new TextEncoder().encode(body).length : body.byteLength);
    const outgoing = request(
      url,
      {
        method: init.method ?? 'GET',
        agent,
        headers,
        signal: init.signal ?? AbortSignal.timeout(timeoutMs),
        maxHeaderSize: 8192,
      },
      incoming => {
        incoming.once('close', () => agent.destroy());
        try {
          const values = new Headers();
          for (let i = 0; i < incoming.rawHeaders.length; i += 2)
            values.append(incoming.rawHeaders[i]!, incoming.rawHeaders[i + 1]!);
          resolve(
            new Response(Readable.toWeb(incoming) as unknown as ReadableStream<Uint8Array>, {
              status: incoming.statusCode ?? 502,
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
    outgoing.once('error', error => {
      agent.destroy();
      reject(error);
    });
    if (body !== undefined) outgoing.write(body);
    outgoing.end();
  });
}

export type NativeHolding = Readonly<{
  origin: string;
  holdingSlug: string;
  holdingId: string;
  companyId: string;
  host: string;
}>;
export type NativeHoldingOptionalCompany = Readonly<{
  origin: string;
  holdingSlug: string;
  holdingId: string;
  companyId: string | undefined;
  host: string;
}>;
export type NativeSettings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: readonly NativeHolding[];
  base: URL;
}>;
export type NativeSettingsOptionalCompany = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: readonly NativeHoldingOptionalCompany[];
  base: URL;
}>;
export type NativeBase = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  base: URL;
}>;

const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const isRecord = (v: unknown): v is Record<string, unknown> =>
  v !== null && typeof v === 'object' && !Array.isArray(v);
const isIdentifier = (v: unknown): v is string =>
  typeof v === 'string' && v.length > 0 && new TextEncoder().encode(v).length <= 200;

/**
 * Parse one strict native transport configuration from its raw JSON text.
 * The private base must be an http loopback origin on a non-reserved port
 * (also outside 3200-3299) written exactly as its canonical origin, the
 * timeout a safe integer in [250, 30000], and 1-64 https Holdings with
 * canonical origins and `^[a-z0-9_-]+$` slugs. Every failure delegates to
 * the caller's `fail` so per-bridge error codes stay unchanged. Options
 * keep the former per-bridge variants: `companyRequired: false` allows an
 * absent companyId, `strictId` additionally bounds holdingId/slug lengths,
 * and `uniqueHost` rejects duplicate Holding hosts.
 */
export function nativeConfiguration(
  raw: string | undefined,
  fail: () => never,
  options?: Readonly<{ companyRequired?: true; strictId?: boolean; uniqueHost?: boolean }>,
): NativeSettings;
export function nativeConfiguration(
  raw: string | undefined,
  fail: () => never,
  options: Readonly<{ companyRequired: false; strictId?: boolean; uniqueHost?: boolean }>,
): NativeSettingsOptionalCompany;
export function nativeConfiguration(
  raw: string | undefined,
  fail: () => never,
  options: Readonly<{ companyRequired?: boolean; strictId?: boolean; uniqueHost?: boolean }> = {},
): NativeSettingsOptionalCompany {
  if (!raw) return fail();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return fail(); }
  if (!isRecord(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings)) return fail();
  if (typeof value.timeoutMs !== 'number' || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000) return fail();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return fail(); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    reservedPorts.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    value.privateBaseUrl !== base.origin
  ) return fail();
  if (value.holdings.length < 1 || value.holdings.length > 64) return fail();
  const companyRequired = options.companyRequired !== false;
  const hosts = new Set<string>();
  const holdings = value.holdings.map((item: unknown) => {
    if (!isRecord(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string' ||
        typeof item.holdingId !== 'string') return fail();
    if (item.companyId !== undefined && typeof item.companyId !== 'string') return fail();
    if (companyRequired && typeof item.companyId !== 'string') return fail();
    let origin: URL;
    try { origin = new URL(item.origin); } catch { return fail(); }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password ||
        !/^[a-z0-9_-]+$/.test(item.holdingSlug)) return fail();
    if (companyRequired ? !isIdentifier(item.companyId) : (item.companyId !== undefined && !isIdentifier(item.companyId))) return fail();
    if (options.strictId && (!isIdentifier(item.holdingId) || new TextEncoder().encode(item.holdingSlug).length > 128)) return fail();
    if (options.uniqueHost) {
      if (hosts.has(origin.host)) return fail();
      hosts.add(origin.host);
    }
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId, companyId: item.companyId as string | undefined, host: origin.host };
  });
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings, base };
}

/**
 * Parse the holdings-free variant of the strict native transport
 * configuration: the same private-base and timeout rules as
 * `nativeConfiguration`, for clients that address one route by slug
 * instead of selecting from a configured holdings list. Every failure
 * delegates to the caller's `fail`.
 */
export function nativeBaseConfiguration(
  raw: string | undefined,
  fail: () => never,
): NativeBase {
  if (!raw) return fail();
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return fail(); }
  if (!isRecord(value) || typeof value.privateBaseUrl !== 'string') return fail();
  if (typeof value.timeoutMs !== 'number' || !Number.isSafeInteger(value.timeoutMs) || value.timeoutMs < 250 || value.timeoutMs > 30_000) return fail();
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return fail(); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    reservedPorts.has(port) || (port >= 3200 && port <= 3299) || base.username || base.password ||
    value.privateBaseUrl !== base.origin
  ) return fail();
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, base };
}
