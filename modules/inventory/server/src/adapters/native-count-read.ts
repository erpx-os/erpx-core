import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { CountRow } from '@erpx/inventory-server/domain/counts';

/**
 * Native generic stock-count GET reads (`native_count_reads` Rust router:
 * `GET /stock-counts` collection, `GET /stock-counts/page` paginated
 * page and `GET /stock-counts/{id}` detail).
 *
 * `ERPX_NATIVE_INVENTORY_COUNT_CONFIG` selects the private service — the
 * same deployment as the native POST command client — and a request
 * without a registered Holding target fails closed with 503. This
 * transport never falls back to the retained TypeScript reads; the
 * generic list/detail route branches are rewired to it while every
 * operation without a Rust read route (initial-physical, service-owned)
 * stays on TypeScript. Cookie and work-context headers are forwarded
 * verbatim and the Rust `{error}` payload is mapped to `ApiError`,
 * copying the `nativeCollaborationWorkspace` precedent. The `Host`
 * header is pinned to the registered target origin because the Rust
 * router keys targets by `(host, holding_slug)`.
 */
type Target = Readonly<{ origin: string; holdingSlug: string; holdingId: string }>;
type Settings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: readonly Target[];
  production: boolean;
}>;

export type NativeCountRow = Readonly<Record<string, string | number | boolean | null>>;
export type NativeCountOptions = Readonly<{
  warehouses: CountRow[];
  products: CountRow[];
  stock: CountRow[];
  lots: CountRow[];
  currency: string;
}>;
export type NativeCountList = Readonly<{
  counts: NativeCountRow[];
  options: NativeCountOptions;
}>;
export type NativeCountDetail = Readonly<{
  count: NativeCountRow;
  lines: NativeCountRow[];
  lotLines: NativeCountRow[];
  history: NativeCountRow[];
  decisions: NativeCountRow[];
}>;
/** Retained `countsPage` query (`{q?, status?, cursor?}`). */
export type NativeCountPageQuery = Readonly<{
  q?: string;
  status?: string;
  cursor?: string;
}>;
/** Retained `readListPage` payload for `countsPage`. */
export type NativeCountPage = Readonly<{
  items: NativeCountRow[];
  nextCursor: string | null;
  previousCursor: string | null;
  hasMore: boolean;
}>;

const reservedPorts = new Set([3000, 3001, 3100, 3103, 5432, 5433, 5435, 8080]);
const unavailable = (): never => {
  throw new ApiError(503, 'NATIVE_INVENTORY_COUNT_UNAVAILABLE', 'The native Inventory stock-count reader is unavailable.');
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const identity = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && value.length <= 200 && /^[a-z0-9._:-]+$/i.test(value);
const nativeRow = (value: unknown): value is NativeCountRow =>
  record(value) &&
  Object.values(value).every(
    (cell) => cell === null || typeof cell === 'string' || typeof cell === 'number' || typeof cell === 'boolean',
  );
const nativeRows = (value: unknown): value is NativeCountRow[] =>
  Array.isArray(value) && value.every(nativeRow);
const optionRow = (value: unknown): value is CountRow =>
  record(value) &&
  Object.values(value).every(
    (cell) => cell === null || typeof cell === 'string' || typeof cell === 'number',
  );
const optionRows = (value: unknown): value is CountRow[] =>
  Array.isArray(value) && value.every(optionRow);

function settings(raw: string): Settings {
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
    (value.production !== undefined && typeof value.production !== 'boolean') ||
    !Array.isArray(value.holdings) ||
    value.holdings.length < 1 ||
    value.holdings.length > 64
  ) {
    return unavailable();
  }
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return unavailable();
  }
  const port = Number(base.port);
  const production = value.production === true;
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    reservedPorts.has(port) ||
    (port >= 3200 && port <= 3299) ||
    (port === 3101 && !production) ||
    base.username ||
    base.password ||
    base.origin !== value.privateBaseUrl
  ) {
    return unavailable();
  }
  const holdings = value.holdings.map((item: unknown): Target => {
    if (
      !record(item) ||
      typeof item.origin !== 'string' ||
      typeof item.holdingSlug !== 'string' ||
      typeof item.holdingId !== 'string' ||
      !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug) ||
      !identity(item.holdingId)
    ) {
      return unavailable();
    }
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
      !origin.hostname.includes('.')
    ) {
      return unavailable();
    }
    return { origin: item.origin, holdingSlug: item.holdingSlug, holdingId: item.holdingId };
  });
  if (new Set(holdings.map((holding) => holding.origin)).size !== holdings.length) return unavailable();
  if (new Set(holdings.map((holding) => holding.holdingSlug)).size !== holdings.length) return unavailable();
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings, production };
}

function selected(request: Request, holdingSlug: string): { config: Settings; host: string } {
  const raw = process.env.ERPX_NATIVE_INVENTORY_COUNT_CONFIG;
  if (raw === undefined) return unavailable();
  const config = settings(raw);
  const target = config.holdings.find((holding) => holding.holdingSlug === holdingSlug);
  if (!target) return unavailable();
  const host = new URL(target.origin).host;
  if (request.headers.get('host') !== host) {
    throw new ApiError(409, 'WORK_CONTEXT_CHANGED', 'The work context changed.');
  }
  return { config, host };
}

async function read(request: Request, holdingSlug: string, segment?: string, search?: string): Promise<unknown> {
  const { config, host } = selected(request, holdingSlug);
  const headers = new Headers({ host, accept: 'application/json' });
  const cookie = request.headers.get('cookie');
  if (cookie) headers.set('cookie', cookie);
  for (const name of [
    'x-erpx-context-company',
    'x-erpx-context-assignment',
    'x-erpx-context-revision',
    'x-erpx-context-assignment-version',
    'x-erpx-workspace-branch',
    'x-erpx-workspace-department',
  ]) {
    const value = request.headers.get(name);
    if (value) headers.set(name, value);
  }
  const suffix = segment ? `/${encodeURIComponent(segment)}` : '';
  const query = search ? `?${search}` : '';
  let response: Response;
  try {
    response = await fetch(
      `${config.privateBaseUrl}/api/v1/holdings/${encodeURIComponent(holdingSlug)}/stock-counts${suffix}${query}`,
      { method: 'GET', headers, cache: 'no-store', redirect: 'error', signal: AbortSignal.timeout(config.timeoutMs) },
    );
  } catch {
    return unavailable();
  }
  const payload = (await response.json().catch(() => null)) as
    | { data?: unknown; error?: { code?: string; message?: string } }
    | null;
  if (!response.ok) {
    throw new ApiError(
      response.status,
      payload?.error?.code ?? 'NATIVE_INVENTORY_COUNT_FAILED',
      payload?.error?.message ?? 'The stock-count read failed.',
    );
  }
  return payload?.data;
}

/** Native `{counts, options}` collection read. Fails closed 503 without a target. */
export async function nativeCountList(request: Request, holdingSlug: string): Promise<NativeCountList> {
  const data = await read(request, holdingSlug);
  if (!record(data)) return unavailable();
  const counts = data.counts,
    options = data.options;
  if (!nativeRows(counts) || !record(options)) return unavailable();
  const { warehouses, products, stock, lots, currency } = options;
  if (
    !optionRows(warehouses) ||
    !optionRows(products) ||
    !optionRows(stock) ||
    !optionRows(lots) ||
    typeof currency !== 'string'
  ) {
    return unavailable();
  }
  return { counts, options: { warehouses, products, stock, lots, currency } };
}

/**
 * Native `{items, nextCursor, previousCursor, hasMore}` paginated page
 * read (`q`/`status`/`cursor` parity with the retained TS `countsPage`).
 * Fails closed 503 without a target; a malformed cursor surfaces the
 * Rust `INVALID_CURSOR` ApiError unchanged.
 */
export async function nativeCountPage(
  request: Request,
  holdingSlug: string,
  query: NativeCountPageQuery = {},
): Promise<NativeCountPage> {
  const params = new URLSearchParams();
  if (query.q !== undefined) params.set('q', query.q);
  if (query.status !== undefined) params.set('status', query.status);
  if (query.cursor !== undefined) params.set('cursor', query.cursor);
  const data = await read(request, holdingSlug, 'page', params.toString() || undefined);
  if (!record(data)) return unavailable();
  const { items, nextCursor, previousCursor, hasMore } = data;
  if (
    !nativeRows(items) ||
    !(nextCursor === null || typeof nextCursor === 'string') ||
    !(previousCursor === null || typeof previousCursor === 'string') ||
    typeof hasMore !== 'boolean'
  ) {
    return unavailable();
  }
  return { items, nextCursor, previousCursor, hasMore };
}

/** Native `{count, lines, lotLines, history, decisions}` detail read. Fails closed 503 without a target. */
export async function nativeCountDetail(request: Request, holdingSlug: string, id: string): Promise<NativeCountDetail> {
  const data = await read(request, holdingSlug, id);
  if (!record(data)) return unavailable();
  const { count, lines, lotLines, history, decisions } = data;
  if (
    !nativeRow(count) ||
    !nativeRows(lines) ||
    !nativeRows(lotLines) ||
    !nativeRows(history) ||
    !nativeRows(decisions)
  ) {
    return unavailable();
  }
  return { count, lines, lotLines, history, decisions };
}
