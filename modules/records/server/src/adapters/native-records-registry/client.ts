import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { WorkspaceRecord } from '../../domain/records';
import type { ListPage } from '@erpx/work-projection-server/public/list-page';

/**
 * Strict private transport for the guarded Rust Records registry page read.
 * Mirrors the native Records detail bridge: the axum owner resolves the
 * session cookie to a device proof and rechecks current authority, Company
 * scope and module admission server-side; this bridge emits no SQL, accepts
 * no SQL from a caller, validates the bounded page reply strictly against
 * the owner contract, passes a structured `{error:{code,message}}` refusal
 * through as an `ApiError`, and otherwise fails closed with a 503. There is
 * no TypeScript fallback. A missing cookie, authority snapshot or
 * configuration fails closed before any request is sent.
 */
type Holding = Readonly<{
  origin: string;
  holdingSlug: string;
  holdingId: string;
  companyId: string;
}>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

const ENV = 'ERPX_NATIVE_RECORDS_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const MAX_COOKIE_BYTES = 8192;
const MAX_ERROR_BYTES = 64 * 1024;
// Owner bounds (domain record_registry/record_context): a page holds at most
// PAGE_SIZE rows and one row's field document is at most 64 KiB.
const MAX_PAGE_ITEMS = 30;
const MAX_PAGE_BYTES = 2 * 1024 * 1024;
const MAX_CURSOR_LENGTH = 4096;
const STATUSES = new Set(['draft', 'in_review', 'approved', 'completed', 'rejected']);

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const identifier = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 200;
// Mirrors the owner `valid_text`: non-empty, bounded, no NUL.
const validText = (value: unknown, maximum: number): value is string =>
  typeof value === 'string' && value.length > 0 && value.length <= maximum && !value.includes('\u0000');

const unavailable = (): never => {
  throw new ApiError(
    503,
    'NATIVE_RECORDS_REGISTRY_UNAVAILABLE',
    'The native Records registry service is unavailable.',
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
  if (bytes.byteLength > MAX_PAGE_BYTES) return unavailable();
  let payload: unknown;
  try {
    payload = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
  } catch {
    return unavailable();
  }
  if (!record(payload) || !('data' in payload)) return unavailable();
  return payload.data;
}

function fieldEntry(value: unknown, seen: Set<string>): WorkspaceRecord['fields'][number] {
  if (!record(value)) return unavailable();
  const { key, label, type, value: fieldValue, options } = value;
  if (
    !validText(key, 80) ||
    key.trim() !== key ||
    seen.has(key) ||
    !validText(label, 120) ||
    !validText(type, 30) ||
    (typeof fieldValue !== 'string' && typeof fieldValue !== 'number' && typeof fieldValue !== 'boolean')
  )
    return unavailable();
  seen.add(key);
  if (options === undefined) return { key, label, type, value: fieldValue };
  if (!Array.isArray(options) || options.length > 50) return unavailable();
  const validated: string[] = [];
  for (const option of options) {
    if (!validText(option, 120)) return unavailable();
    validated.push(option);
  }
  return { key, label, type, value: fieldValue, options: validated };
}

function pageItem(value: unknown, moduleId: string, sectionId: string): WorkspaceRecord {
  if (!record(value)) return unavailable();
  const row = value;
  if (
    row.moduleId !== moduleId ||
    row.sectionId !== sectionId ||
    !identifier(row.id) ||
    row.id.length > 180 ||
    row.id.includes('/') ||
    row.id.includes('\\') ||
    /[\u0000-\u001f\u007f]/.test(row.id) ||
    !validText(row.title, 160) ||
    typeof row.description !== 'string' ||
    row.description.length > 2000 ||
    row.description.includes('\u0000') ||
    typeof row.status !== 'string' ||
    !STATUSES.has(row.status) ||
    !Array.isArray(row.fields) ||
    row.fields.length < 1 ||
    row.fields.length > 64 ||
    typeof row.version !== 'number' ||
    !Number.isSafeInteger(row.version) ||
    row.version <= 0 ||
    !validText(row.createdBy, 200) ||
    typeof row.updatedAt !== 'number' ||
    !Number.isSafeInteger(row.updatedAt) ||
    row.updatedAt < 0
  )
    return unavailable();
  const seen = new Set<string>();
  return {
    moduleId,
    id: row.id,
    sectionId,
    title: row.title,
    description: row.description,
    status: row.status as WorkspaceRecord['status'],
    fields: row.fields.map((entry) => fieldEntry(entry, seen)),
    version: row.version,
    createdBy: row.createdBy,
    updatedAt: row.updatedAt,
  };
}

function cursor(value: unknown): string | null {
  if (value === null) return null;
  if (typeof value !== 'string' || value.length === 0 || value.length > MAX_CURSOR_LENGTH) return unavailable();
  return value;
}

function page(data: unknown, moduleId: string, sectionId: string): ListPage<WorkspaceRecord> {
  if (!record(data) || !Array.isArray(data.items) || data.items.length > MAX_PAGE_ITEMS) return unavailable();
  if (typeof data.hasMore !== 'boolean') return unavailable();
  const nextCursor = cursor(data.nextCursor);
  if (data.hasMore !== (nextCursor !== null)) return unavailable();
  return {
    items: data.items.map((item) => pageItem(item, moduleId, sectionId)),
    nextCursor,
    previousCursor: cursor(data.previousCursor),
    hasMore: data.hasMore,
  };
}

/** Read one bounded Records registry page through the guarded native
 * registry route. The section maps to the owner `section` query and the
 * optional search/cursor map to `q`/`cursor` on the paged read; every
 * bound mirrors the owner contract, and an out-of-bound input fails
 * closed before any request is sent. */
export async function recordsPage(
  actor: WorkContext,
  moduleId: string,
  sectionId: string,
  query: Readonly<{ q?: string; cursor?: string }>,
  cookie: string | null,
): Promise<ListPage<WorkspaceRecord>> {
  if (
    typeof moduleId !== 'string' ||
    !/^[a-z0-9_-]{1,64}$/.test(moduleId) ||
    typeof sectionId !== 'string' ||
    sectionId.length === 0 ||
    new TextEncoder().encode(sectionId).length > 128 ||
    sectionId.trim() !== sectionId ||
    /[\u0000-\u001f\u007f]/.test(sectionId) ||
    !record(query)
  )
    return unavailable();
  const pairs = [`paged=1`, `section=${encodeURIComponent(sectionId)}`];
  if (query.q !== undefined) {
    if (
      typeof query.q !== 'string' ||
      query.q.length > 200 ||
      new TextEncoder().encode(query.q).byteLength > 800 ||
      /[\u0000-\u001f\u007f]/.test(query.q)
    )
      return unavailable();
    if (query.q.length > 0) pairs.push(`q=${encodeURIComponent(query.q)}`);
  }
  if (query.cursor !== undefined) {
    if (typeof query.cursor !== 'string' || query.cursor.length === 0 || query.cursor.length > MAX_CURSOR_LENGTH)
      return unavailable();
    pairs.push(`cursor=${encodeURIComponent(query.cursor)}`);
  }
  const config = configuration();
  const holding = selected(config, actor, cookie);
  const path = `/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/records/${encodeURIComponent(moduleId)}`;
  const response = await send(config, holding, actor, cookie!, path, pairs.join('&'));
  return page(await boundedData(response), moduleId, sectionId);
}

