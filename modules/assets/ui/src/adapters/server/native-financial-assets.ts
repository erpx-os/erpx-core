import 'server-only';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {directHttp} from './native-assets';
import {validAssetsAccountingView, type AssetsAccountingView} from '../../lib/accounting-command';

/** Rendering input from the retained page authorization, never a grant.
 * Structural subset of the identity WorkContext. */
export type NativeFinancialAssetsContext = {
  companyId: string;
  holdingSlug: string;
  assignmentId: string;
  scope:
    | {kind: 'holding'}
    | {kind: 'branch'; branchSlug: string}
    | {kind: 'department'; branchSlug?: string; departmentSlug: string};
  authority?: {revision: number; assignmentVersion: number};
};
export type NativeFinancialAssetsTransport = (
  method: 'GET',
  url: URL,
  headers: Headers,
  body: string | undefined,
  signal: AbortSignal,
) => Promise<Response>;

type Settings = {
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: {origin: string; holdingSlug: string; holdingId: string}[];
  production?: boolean;
};
const reserved = new Set([3000, 3001, 3100, 3103, 5432, 5433, 5435, 8080]);
const allowed = (port: number, production: boolean) =>
  Number.isInteger(port) && port >= 1 && port <= 65535 && !(port >= 3200 && port <= 3299) && !reserved.has(port) && (production || port !== 3101);
const fail = (code: string, status = 503): never => {
  throw new ApiError(status, code, 'The native Assets financial reader is unavailable.');
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 4096): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown): value is string => text(value, 200) && value.length > 0;
const slugOk = (value: string) => text(value, 128) && /^[a-z0-9_-]+$/.test(value);

/** Same validated loopback shape as the physical Assets reader; the same
 * ERPX_NATIVE_ASSETS_CONFIG selects this mount (dev launcher injects it).
 * An unset config fails closed: no TypeScript fallback remains. */
function configuration(raw: string | undefined): Settings {
  if (raw === undefined) return fail('NATIVE_FINANCIAL_ASSETS_UNAVAILABLE');
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return fail('NATIVE_FINANCIAL_ASSETS_CONFIGURATION_INVALID'); }
  if (!record(value) || (value.production !== undefined && typeof value.production !== 'boolean') ||
    typeof value.privateBaseUrl !== 'string' || !Number.isSafeInteger(value.timeoutMs) ||
    Number(value.timeoutMs) < 250 || Number(value.timeoutMs) > 30000 ||
    !Array.isArray(value.holdings) || !value.holdings.length || value.holdings.length > 64)
    return fail('NATIVE_FINANCIAL_ASSETS_CONFIGURATION_INVALID');
  let base: URL;
  try { base = new URL(value.privateBaseUrl); } catch { return fail('NATIVE_FINANCIAL_ASSETS_CONFIGURATION_INVALID'); }
  const port = Number(base.port);
  if (base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    !allowed(port, value.production === true) || base.origin !== value.privateBaseUrl || base.username || base.password)
    return fail('NATIVE_FINANCIAL_ASSETS_CONFIGURATION_INVALID');
  const hosts = new Set<string>(), slugs = new Set<string>();
  for (const holding of value.holdings) {
    if (!record(holding) || typeof holding.origin !== 'string' || typeof holding.holdingSlug !== 'string' ||
      typeof holding.holdingId !== 'string' || !holding.holdingId || !slugOk(holding.holdingSlug))
      return fail('NATIVE_FINANCIAL_ASSETS_CONFIGURATION_INVALID');
    let origin: URL;
    try { origin = new URL(holding.origin); } catch { return fail('NATIVE_FINANCIAL_ASSETS_CONFIGURATION_INVALID'); }
    if (origin.protocol !== 'https:' || origin.origin !== holding.origin || origin.username || origin.password ||
      hosts.has(origin.host) || slugs.has(holding.holdingSlug))
      return fail('NATIVE_FINANCIAL_ASSETS_CONFIGURATION_INVALID');
    hosts.add(origin.host); slugs.add(holding.holdingSlug);
  }
  return value as Settings;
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
      if (bytes > limit) { await reader.cancel(); return fail('NATIVE_FINANCIAL_ASSETS_RESPONSE_LIMIT'); }
      chunks.push(next.value);
    }
  } finally { reader.releaseLock(); }
  const data = new Uint8Array(bytes);
  let offset = 0;
  for (const chunk of chunks) { data.set(chunk, offset); offset += chunk.length; }
  return data;
}

async function boundedJson(response: Response): Promise<unknown> {
  if (response.redirected) { void response.body?.cancel().catch(() => undefined); return fail('NATIVE_FINANCIAL_ASSETS_UNAVAILABLE', response.status); }
  const contentType = response.headers.get('content-type')?.split(';')[0]?.trim();
  if (response.status !== 200) {
    const body = await boundedBytes(response, 64 * 1024);
    let code: string | undefined, message: string | undefined;
    if (contentType === 'application/json') {
      try {
        const value: unknown = JSON.parse(new TextDecoder('utf-8', {fatal: true}).decode(body));
        if (record(value) && record(value.error)) {
          if (text(value.error.code, 200)) code = value.error.code;
          if (text(value.error.message, 2000)) message = value.error.message;
        }
      } catch { /* Malformed owner error keeps the bounded transport failure. */ }
    }
    throw new ApiError(response.status >= 400 && response.status <= 599 ? response.status : 503,
      code ?? 'NATIVE_FINANCIAL_ASSETS_UNAVAILABLE',
      message ?? 'The native Assets financial reader is unavailable.');
  }
  if (contentType !== 'application/json') { void response.body?.cancel().catch(() => undefined); return fail('NATIVE_FINANCIAL_ASSETS_RESPONSE_INVALID'); }
  const data = await boundedBytes(response, 4 * 1024 * 1024);
  try { return JSON.parse(new TextDecoder('utf-8', {fatal: true}).decode(data)); }
  catch { return fail('NATIVE_FINANCIAL_ASSETS_RESPONSE_INVALID'); }
}

export function createNativeFinancialAssetsReader(raw: string | undefined, transport: NativeFinancialAssetsTransport = directHttp) {
  const settings = configuration(raw);
  async function view(incoming: Pick<Headers, 'get'>, context: NativeFinancialAssetsContext, holdingSlug: string, assetId?: string): Promise<AssetsAccountingView> {
    if (context.holdingSlug !== holdingSlug || !identifier(context.companyId)) return fail('NATIVE_FINANCIAL_ASSETS_CONTEXT_CHANGED');
    if (assetId !== undefined && !identifier(assetId)) return fail('NATIVE_FINANCIAL_ASSETS_REQUEST_INVALID');
    const host = incoming.get('host');
    const holding = host ? settings.holdings.find((entry) => new URL(entry.origin).host === host && entry.holdingSlug === holdingSlug) : undefined;
    if (!holding) return fail('NATIVE_FINANCIAL_ASSETS_AUTHORITY_INVALID');
    const headers = new Headers({host: host!, accept: 'application/json', 'cache-control': 'no-cache'});
    const cookie = incoming.get('cookie');
    if (cookie) {
      if (new TextEncoder().encode(cookie).length > 8192) return fail('NATIVE_FINANCIAL_ASSETS_COOKIE_LIMIT');
      headers.set('cookie', cookie);
    }
    const origin = incoming.get('origin');
    if (origin) headers.set('origin', origin);
    const branchSlug = context.scope.kind === 'branch' ? context.scope.branchSlug : context.scope.kind === 'department' ? context.scope.branchSlug : undefined;
    const departmentSlug = context.scope.kind === 'department' ? context.scope.departmentSlug : undefined;
    for (const [name, slug] of [['x-erpx-workspace-branch', branchSlug], ['x-erpx-workspace-department', departmentSlug]] as const) {
      if (slug !== undefined) {
        if (!slugOk(slug)) return fail('NATIVE_FINANCIAL_ASSETS_REQUEST_INVALID');
        headers.set(name, slug);
      }
    }
    headers.set('x-erpx-context-company', context.companyId);
    if (context.authority) {
      if (!identifier(context.assignmentId) || !Number.isSafeInteger(context.authority.revision) || context.authority.revision < 0 ||
        !Number.isSafeInteger(context.authority.assignmentVersion) || context.authority.assignmentVersion < 1)
        return fail('NATIVE_FINANCIAL_ASSETS_CONTEXT_CHANGED');
      headers.set('x-erpx-context-assignment', context.assignmentId);
      headers.set('x-erpx-context-revision', String(context.authority.revision));
      headers.set('x-erpx-context-assignment-version', String(context.authority.assignmentVersion));
    }
    const url = new URL(`/api/v1/holdings/${encodeURIComponent(holdingSlug)}/assets/financial-assets${assetId === undefined ? '' : `/${encodeURIComponent(assetId)}`}`, settings.privateBaseUrl);
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), settings.timeoutMs);
    try {
      const response = await transport('GET', url, headers, undefined, controller.signal);
      const payload = await boundedJson(response);
      const data = record(payload) ? payload.data : undefined;
      if (!validAssetsAccountingView(data, context.companyId)) return fail('NATIVE_FINANCIAL_ASSETS_RESPONSE_INVALID');
      return data;
    } catch (error) {
      if (error instanceof ApiError) throw error;
      return fail(controller.signal.aborted ? 'NATIVE_FINANCIAL_ASSETS_ABORTED' : 'NATIVE_FINANCIAL_ASSETS_UNAVAILABLE');
    } finally { clearTimeout(timer); }
  }
  return {view};
}

export function nativeFinancialAssetsView(incoming: Pick<Headers, 'get'>, context: NativeFinancialAssetsContext, holdingSlug: string, assetId?: string): Promise<AssetsAccountingView> {
  return createNativeFinancialAssetsReader(process.env.ERPX_NATIVE_ASSETS_CONFIG).view(incoming, context, holdingSlug, assetId);
}
