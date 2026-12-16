import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict server-side client for the native employee-request AI queue/status
 * routes. No SQL and no TypeScript request-AI fallback: a missing transport,
 * an invalid configuration or an unrecognised reply fails closed.
 */
type Holding = Readonly<{ origin: string; holdingSlug: string; holdingId: string; companyId: string }>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

export type NativeRequestAiResult = Readonly<{
  title: string | null;
  description: string | null;
  category: string | null;
  summary: string;
  sources: readonly string[];
}>;
export type NativeRequestAiStatus = Readonly<{
  allowed: boolean;
  unavailable: string | null;
  state: string;
  proposalId: string | null;
  sourceVersion: number;
  error: string | null;
  result: NativeRequestAiResult | null;
}>;
export type NativeRequestAiQueue = Readonly<{ id: string; proposalId: string; state: string }>;

const unavailable = (): never => {
  throw new ApiError(
    503,
    'RECORDS_NATIVE_REQUEST_AI_UNAVAILABLE',
    'The native request-AI service is unavailable.',
  );
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const identifier = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 200;
const nullableString = (value: unknown): value is string | null =>
  value === null || typeof value === 'string';
const safeVersion = (value: unknown): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= 1;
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

function selected(actor: WorkContext): Holding {
  const config = configuration();
  const holding = config.holdings.find(item => item.holdingSlug === actor.holdingSlug && item.holdingId === actor.holdingId);
  if (!holding || !actor.authority || !actor.iam) return unavailable();
  return holding;
}

function requestHeaders(actor: WorkContext, holding: Holding, cookie: string | null, write: boolean, key?: string): Record<string, string> {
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
  if (write) {
    headers['content-type'] = 'application/json';
    if (key) headers['idempotency-key'] = key;
  }
  if (cookie) headers.cookie = cookie;
  if (actor.scope.kind === 'branch') headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
  if (actor.scope.kind === 'department') {
    if (actor.scope.branchSlug) headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
    headers['x-erpx-workspace-department'] = actor.scope.departmentSlug;
  }
  return headers;
}

function result(value: unknown): value is NativeRequestAiResult {
  return record(value)
    && nullableString(value.title)
    && nullableString(value.description)
    && nullableString(value.category)
    && typeof value.summary === 'string'
    && Array.isArray(value.sources)
    && value.sources.length > 0
    && value.sources.every(source => source === 'request');
}

function status(value: unknown): value is NativeRequestAiStatus {
  return record(value)
    && typeof value.allowed === 'boolean'
    && nullableString(value.unavailable)
    && typeof value.state === 'string'
    && (value.proposalId === null || identifier(value.proposalId))
    && safeVersion(value.sourceVersion)
    && nullableString(value.error)
    && (value.result === null || result(value.result));
}

function queue(value: unknown): value is NativeRequestAiQueue {
  return record(value)
    && identifier(value.id)
    && identifier(value.proposalId)
    && typeof value.state === 'string';
}

async function envelope(url: URL, headers: Record<string, string>, timeoutMs: number, body?: string): Promise<unknown> {
  let response: Response;
  try {
    response = await fetch(url, {
      method: body === undefined ? 'GET' : 'POST',
      headers,
      ...(body === undefined ? {} : { body }),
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
        typeof error?.code === 'string' ? error.code : 'REQUEST_AI_INVALID',
        typeof error?.message === 'string' ? error.message : 'The request-AI action was rejected.',
      );
    }
    return unavailable();
  }
  const payload: unknown = await response.json().catch(() => null);
  if (!record(payload) || !('data' in payload)) return unavailable();
  return payload.data;
}

/** Read the retained request-AI status projection from its owner Axum route. */
export async function nativeRequestAiStatus(
  actor: WorkContext,
  id: string,
  cookie: string | null,
): Promise<NativeRequestAiStatus> {
  if (!identifier(id)) return unavailable();
  const config = configuration();
  const holding = selected(actor);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/requests/${encodeURIComponent(id)}/ai`,
    config.privateBaseUrl,
  );
  const data = await envelope(url, requestHeaders(actor, holding, cookie, false), config.timeoutMs);
  if (!status(data)) return unavailable();
  return data;
}

/** Queue one request-AI preparation in its owner Axum route. */
export async function nativeQueueRequestAi(
  actor: WorkContext,
  id: string,
  input: unknown,
  key: string,
  cookie: string | null,
): Promise<NativeRequestAiQueue> {
  const config = configuration();
  const holding = selected(actor);
  if (!identifier(id)) return unavailable();
  if (!/^[A-Za-z0-9:_.-]{8,180}$/.test(key)) return unavailable();
  if (!record(input) || !safeVersion(input.expectedVersion) || (input.retry !== undefined && typeof input.retry !== 'boolean'))
    return unavailable();
  const body = JSON.stringify({ expectedVersion: input.expectedVersion, retry: input.retry ?? false });
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/requests/${encodeURIComponent(id)}/ai`,
    config.privateBaseUrl,
  );
  const data = await envelope(
    url,
    requestHeaders(actor, holding, cookie, true, key),
    config.timeoutMs,
    body,
  );
  if (!queue(data)) return unavailable();
  return data;
}
