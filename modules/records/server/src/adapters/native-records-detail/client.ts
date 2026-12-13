import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

/**
 * Strict private transport for the guarded Rust Records detail and
 * reference-search reads. The axum owners resolve the session cookie to a
 * device proof and recheck the current authority, Company scope and module
 * admission server-side; this bridge emits no SQL and accepts no SQL from a
 * caller. It forwards the caller's session cookie plus the context-company
 * and workspace-slug headers the identity boundary requires, validates the
 * bounded reply strictly, passes a structured `{error:{code,message}}`
 * refusal through as an `ApiError`, and otherwise fails closed with a 503.
 * There is no TypeScript fallback. A missing cookie, authority snapshot or
 * configuration fails closed before any request is sent.
 */
type Holding = Readonly<{
  origin: string;
  holdingSlug: string;
  holdingId: string;
  companyId: string;
}>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

/** One admitted reference-search hit, mirroring the Rust wire shapes. */
export type NativeRecordSearchHit =
  | Readonly<{ kind: 'record'; module_id: string; id: string; title: string; status: string; version: number }>
  | Readonly<{ kind: 'person'; target_id: string; label: string }>;

const ENV = 'ERPX_NATIVE_RECORDS_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const MAX_SEARCH_HITS = 12;
const MAX_COOKIE_BYTES = 8192;
const MAX_ERROR_BYTES = 64 * 1024;
const MAX_DETAIL_BYTES = 1024 * 1024;

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const identifier = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 200;

const unavailable = (): never => {
  throw new ApiError(
    503,
    'NATIVE_RECORDS_DETAIL_UNAVAILABLE',
    'The native Records detail service is unavailable.',
  );
};

function configuration(): Settings {
  const raw = process.env[ENV];
  if (!raw) return unavailable();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return unavailable();
  }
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
    RESERVED_PORTS.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    base.origin !== value.privateBaseUrl
  )
    return unavailable();
  const holdings: Holding[] = [];
  const companies = new Set<string>();
  for (const item of value.holdings) {
    if (
      !record(item) ||
      typeof item.origin !== 'string' ||
      typeof item.holdingSlug !== 'string' ||
      !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug) ||
      !identifier(item.holdingId) ||
      !identifier(item.companyId)
    )
      return unavailable();
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      return unavailable();
    }
    if (
      origin.protocol !== 'https:' ||
      origin.origin !== item.origin ||
      origin.username ||
      origin.password ||
      origin.port
    )
      return unavailable();
    if (companies.has(item.companyId)) return unavailable();
    companies.add(item.companyId);
    holdings.push({
      origin: origin.origin,
      holdingSlug: item.holdingSlug,
      holdingId: item.holdingId,
      companyId: item.companyId,
    });
  }
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}

/** Select the exact registered Holding for the actor Company, mirroring the
 * native Records read resolution. An unresolved Holding fails closed. */
function selected(config: Settings, actor: WorkContext, cookie: string | null): Holding {
  if (
    !cookie ||
    !cookie.trim() ||
    /[\u0000-\u001f\u007f]/.test(cookie) ||
    new TextEncoder().encode(cookie).byteLength > MAX_COOKIE_BYTES ||
    !actor.authority ||
    !identifier(actor.companyId) ||
    !identifier(actor.assignmentId)
  )
    return unavailable();
  const holding = config.holdings.find((item) => item.companyId === actor.companyId);
  if (!holding || holding.holdingId !== actor.holdingId) return unavailable();
  return holding;
}

function requestHeaders(actor: WorkContext, holding: Holding, cookie: string): Record<string, string> {
  const headers: Record<string, string> = {
    host: new URL(holding.origin).host,
    origin: holding.origin,
    accept: 'application/json',
    'cache-control': 'no-cache',
    cookie,
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-revision': String(actor.authority!.revision),
    'x-erpx-context-assignment-version': String(actor.authority!.assignmentVersion),
  };
  if (actor.scope.kind === 'branch') headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
  if (actor.scope.kind === 'department') {
    if (actor.scope.branchSlug) headers['x-erpx-workspace-branch'] = actor.scope.branchSlug;
    headers['x-erpx-workspace-department'] = actor.scope.departmentSlug;
  }
  return headers;
}

async function send(
  config: Settings,
  holding: Holding,
  actor: WorkContext,
  cookie: string,
  path: string,
  query?: string,
): Promise<Response> {
  const url = new URL(path, config.privateBaseUrl);
  if (query !== undefined) url.search = query;
  let headers: Record<string, string>;
  try {
    headers = requestHeaders(actor, holding, cookie);
  } catch {
    return unavailable();
  }
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'GET',
      headers,
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch {
    return unavailable();
  }
  if (response.redirected) return unavailable();
  return response;
}

/** Pass a structured owner refusal through; anything else fails closed. */
async function throwForError(response: Response): Promise<never> {
  const contentType = response.headers.get('content-type')?.split(';')[0]?.trim();
  if (contentType === 'application/json') {
    try {
      const bytes = new Uint8Array(await response.arrayBuffer());
      if (bytes.byteLength <= MAX_ERROR_BYTES) {
        const payload: unknown = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
        if (record(payload) && record(payload.error)) {
          const { code, message } = payload.error;
          if (
            typeof code === 'string' &&
            code.length > 0 &&
            code.length <= 200 &&
            typeof message === 'string' &&
            message.length > 0 &&
            message.length <= 2000
          )
            throw new ApiError(response.status, code, message);
        }
      }
    } catch (error) {
      if (error instanceof ApiError) throw error;
    }
  } else {
    void response.body?.cancel().catch(() => undefined);
  }
  return unavailable();
}

async function boundedData(response: Response): Promise<unknown> {
  const contentType = response.headers.get('content-type')?.split(';')[0]?.trim();
  if (response.status !== 200 || contentType !== 'application/json') return throwForError(response);
  const bytes = new Uint8Array(await response.arrayBuffer());
  if (bytes.byteLength > MAX_DETAIL_BYTES) return unavailable();
  let payload: unknown;
  try {
    payload = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
  } catch {
    return unavailable();
  }
  if (!record(payload) || !('data' in payload)) return unavailable();
  return payload.data;
}

export async function getRecordTitle(
  actor: WorkContext,
  moduleId: string,
  id: string,
  cookie: string | null,
): Promise<string>;
export async function getRecordTitle(
  actor: WorkContext,
  holdingSlug: string,
  moduleId: string,
  id: string,
  cookie: string | null,
): Promise<string>;
export async function getRecordTitle(
  actor: WorkContext,
  slugOrModule: string,
  moduleOrId: string,
  idOrCookie: string | null,
  maybeCookie?: string | null,
): Promise<string> {
  const withSlug = maybeCookie !== undefined;
  const holdingSlug = withSlug ? slugOrModule : undefined;
  const moduleId = withSlug ? moduleOrId : slugOrModule;
  const id = withSlug ? idOrCookie : moduleOrId;
  const cookie = withSlug ? (maybeCookie ?? null) : idOrCookie;
  if (
    typeof id !== 'string' ||
    !/^[a-z0-9_-]{1,64}$/.test(moduleId) ||
    !identifier(id) ||
    id.length > 180 ||
    id.includes('/') ||
    id.includes('\\')
  )
    return unavailable();
  const config = configuration();
  const holding = selected(config, actor, cookie);
  if (holdingSlug !== undefined && holdingSlug !== holding.holdingSlug) return unavailable();
  const path = `/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/records/${encodeURIComponent(moduleId)}/${encodeURIComponent(id)}/detail`;
  const response = await send(config, holding, actor, cookie!, path);
  const data = await boundedData(response);
  if (!record(data) || !record(data.row)) return unavailable();
  const row = data.row;
  if (
    row.moduleId !== moduleId ||
    row.id !== id ||
    typeof row.title !== 'string' ||
    row.title.length < 1 ||
    row.title.length > 500 ||
    row.title.includes('\u0000')
  )
    return unavailable();
  return row.title;
}

function searchHit(value: unknown): NativeRecordSearchHit {
  if (!record(value)) return unavailable();
  if (value.kind === 'record') {
    if (
      !identifier(value.module_id) ||
      !identifier(value.id) ||
      typeof value.title !== 'string' ||
      value.title.length > 500 ||
      typeof value.status !== 'string' ||
      value.status.length > 64 ||
      typeof value.version !== 'number' ||
      !Number.isSafeInteger(value.version)
    )
      return unavailable();
    return {
      kind: 'record',
      module_id: value.module_id,
      id: value.id,
      title: value.title,
      status: value.status,
      version: value.version,
    };
  }
  if (value.kind === 'person') {
    if (!identifier(value.target_id) || typeof value.label !== 'string' || value.label.length > 500)
      return unavailable();
    return { kind: 'person', target_id: value.target_id, label: value.label };
  }
  return unavailable();
}

/** Search Records references through the guarded native search route. The
 * reply is capped at twelve hits by the owner; this bridge revalidates the
 * cap and every hit shape before returning it. */
export async function searchReferences(
  actor: WorkContext,
  query: string,
  cookie: string | null,
): Promise<NativeRecordSearchHit[]> {
  if (typeof query !== 'string' || query.length === 0) return [];
  if (
    query.length > 200 ||
    new TextEncoder().encode(query).byteLength > 800 ||
    /[\u0000-\u001f\u007f]/.test(query)
  )
    return unavailable();
  const config = configuration();
  const holding = selected(config, actor, cookie);
  const path = `/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/records/native-search`;
  const response = await send(config, holding, actor, cookie!, path, `q=${encodeURIComponent(query)}`);
  const data = await boundedData(response);
  if (!Array.isArray(data) || data.length > MAX_SEARCH_HITS) return unavailable();
  return data.map(searchHit);
}
