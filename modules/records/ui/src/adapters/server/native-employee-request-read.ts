import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict server-side client for the native employee-request LIST/DETAIL reads.
 * No SQL and no TypeScript reader fallback: missing transport, an invalid
 * configuration or an unrecognised reply fails closed.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

export type NativeRequestRow = Readonly<{ id: string; version: number; state: string }>;
export type NativeRequestDetail = Readonly<{
  request: NativeRequestRow;
  [field: string]: unknown;
}>;

const unavailable = (): never => {
  throw new ApiError(
    503,
    'RECORDS_NATIVE_REQUEST_UNAVAILABLE',
    'The native employee-request service is unavailable.',
  );
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const identifier = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 200;
const reservedPorts = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): Settings {
  const raw = process.env.ERPX_NATIVE_RECORDS_CONFIG;
  if (!raw) return unavailable();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return unavailable();
  }
  if (!record(value) || typeof value.privateBaseUrl !== 'string' || !Array.isArray(value.holdings))
    return unavailable();
  const timeoutMs = value.timeoutMs;
  if (typeof timeoutMs !== 'number' || !Number.isSafeInteger(timeoutMs) || timeoutMs < 250 || timeoutMs > 30000)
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
    reservedPorts.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    value.privateBaseUrl !== base.origin
  )
    return unavailable();
  const holdings = value.holdings.map((item: unknown) => {
    if (!record(item) || typeof item.origin !== 'string' || typeof item.holdingSlug !== 'string' || typeof item.holdingId !== 'string' || typeof item.companyId !== 'string')
      return unavailable();
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      return unavailable();
    }
    if (origin.protocol !== 'https:' || item.origin !== origin.origin || origin.username || origin.password || !identifier(item.companyId) || !/^[a-z0-9_-]+$/.test(item.holdingSlug))
      return unavailable();
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId, companyId: item.companyId };
  });
  if (holdings.length < 1 || holdings.length > 64) return unavailable();
  return { privateBaseUrl: value.privateBaseUrl, holdings, timeoutMs };
}

function requestHeaders(actor: WorkContext, holding: Holding, cookie: string | null): Record<string, string> {
  const headers: Record<string, string> = {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    accept: 'application/json',
    'cache-control': 'no-cache',
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-revision': String(actor.authority!.revision),
    'x-erpx-context-assignment-version': String(actor.authority!.assignmentVersion),
  };
  if (cookie) headers.cookie = cookie;
  if (actor.scope.kind === 'branch') headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
  if (actor.scope.kind === 'department') {
    if (actor.scope.branchSlug) headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
    headers['x-erpx-workspace-department'] = actor.scope.departmentSlug;
  }
  return headers;
}

function selected(actor: WorkContext): Holding {
  const config = configuration();
  const holding = config.holdings.find(item => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId);
  if (!holding || !actor.authority || !actor.iam) return unavailable();
  return holding;
}

function row(value: unknown): value is NativeRequestRow {
  return record(value)
    && identifier(value.id)
    && typeof value.version === 'number'
    && Number.isSafeInteger(value.version)
    && value.version >= 1
    && typeof value.state === 'string';
}

async function get(url: URL, headers: Record<string, string>, timeoutMs: number): Promise<unknown> {
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'GET',
      headers,
      redirect: 'error',
      cache: 'no-store',
      signal: AbortSignal.timeout(timeoutMs),
    });
  } catch {
    return unavailable();
  }
  if (response.status !== 200 || response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    if (response.status >= 400 && response.status < 500) {
      const payload: unknown = await response.json().catch(() => null);
      const error = record(payload) && record(payload.error) ? payload.error : undefined;
      throw new ApiError(
        response.status,
        typeof error?.code === 'string' ? error.code : 'REQUEST_INVALID',
        typeof error?.message === 'string' ? error.message : 'The request was rejected.',
      );
    }
    return unavailable();
  }
  const body: unknown = await response.json().catch(() => null);
  if (!record(body) || !('data' in body)) return unavailable();
  return body.data;
}

/** Read one employee-request detail from its owner Axum route. */
export async function nativeEmployeeRequestDetail(
  actor: WorkContext,
  id: string,
  cookie: string | null,
): Promise<NativeRequestDetail> {
  if (!identifier(id)) return unavailable();
  const config = configuration();
  const holding = selected(actor);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/requests/${encodeURIComponent(id)}`,
    config.privateBaseUrl,
  );
  const data = await get(url, requestHeaders(actor, holding, cookie), config.timeoutMs);
  if (!record(data) || !row(data.request)) return unavailable();
  return data as NativeRequestDetail;
}

/** Read the employee-request list from its owner Axum route. */
export async function nativeEmployeeRequestList(
  actor: WorkContext,
  cookie: string | null,
): Promise<readonly NativeRequestRow[]> {
  const config = configuration();
  const holding = selected(actor);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/requests`,
    config.privateBaseUrl,
  );
  const data = await get(url, requestHeaders(actor, holding, cookie), config.timeoutMs);
  if (!Array.isArray(data) || !data.every(row)) return unavailable();
  return data;
}
