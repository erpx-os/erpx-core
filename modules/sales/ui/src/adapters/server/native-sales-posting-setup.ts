import 'server-only';
import {Agent, request as httpRequest} from 'node:http';
import {Readable} from 'node:stream';
import {currentSession, type WorkContext} from '@erpx/identity-access-server/public/authorization';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {SalesPostingSetupView} from '@erpx/finance-server/public/sales-posting-setup';

const MESSAGE = 'The native Finance sales posting setup service is unavailable.';
const unavailable = () => new ApiError(503, 'NATIVE_FINANCE_UNAVAILABLE', MESSAGE);
const badGateway = () => new ApiError(502, 'NATIVE_FINANCE_UNAVAILABLE', MESSAGE);
type Target = {origin: string; holdingSlug: string; holdingId: string};
type Settings = {privateBaseUrl: string; timeoutMs: number; holdings: Target[]};
const object = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value);
const exact = (value: unknown, keys: readonly string[]): value is Record<string, unknown> =>
  object(value) && Object.keys(value).length === keys.length && keys.every((key) => Object.hasOwn(value, key));
const text = (value: unknown): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= 512;
const id = (value: unknown): value is string => text(value) && value.length > 0;
const integer = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
const contextKey = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);

/** Mirror of the commerce route's native prerequisites settings (W379):
 * strict ERPX_NATIVE_FINANCE_SETUP_CONFIG, localhost private base, exact
 * registered Holding targets. Any doubt fails closed with 503. */
function settings(raw: string | undefined): Settings {
  if (raw === undefined) throw unavailable();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw unavailable();
  }
  if (!object(value)) throw unavailable();
  const record = value as Record<string, unknown>;
  if (
    typeof record.privateBaseUrl !== 'string' ||
    typeof record.timeoutMs !== 'number' ||
    !Number.isSafeInteger(record.timeoutMs) ||
    record.timeoutMs < 250 ||
    record.timeoutMs > 30000 ||
    !Array.isArray(record.holdings) ||
    !record.holdings.length ||
    record.holdings.length > 64
  ) {
    throw unavailable();
  }
  let base: URL;
  try {
    base = new URL(record.privateBaseUrl);
  } catch {
    throw unavailable();
  }
  const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    reserved.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    base.origin !== record.privateBaseUrl
  ) {
    throw unavailable();
  }
  const hosts = new Set<string>();
  const slugs = new Set<string>();
  for (const entry of record.holdings) {
    if (!object(entry)) throw unavailable();
    const holding = entry as Record<string, unknown>;
    if (
      typeof holding.origin !== 'string' ||
      typeof holding.holdingSlug !== 'string' ||
      typeof holding.holdingId !== 'string' ||
      !/^[a-z0-9_-]{1,128}$/.test(holding.holdingSlug) ||
      !holding.holdingId ||
      new TextEncoder().encode(holding.holdingId).length > 200
    ) {
      throw unavailable();
    }
    let origin: URL;
    try {
      origin = new URL(holding.origin);
    } catch {
      throw unavailable();
    }
    if (
      origin.protocol !== 'https:' ||
      origin.origin !== holding.origin ||
      origin.username ||
      origin.password ||
      !origin.hostname.includes('.') ||
      hosts.has(origin.host) ||
      slugs.has(holding.holdingSlug)
    ) {
      throw unavailable();
    }
    hosts.add(origin.host);
    slugs.add(holding.holdingSlug);
  }
  return record as unknown as Settings;
}

const chartRow = (row: unknown): row is {id: string; name: string; baseCurrency: string} =>
  exact(row, ['id', 'name', 'baseCurrency']) && id(row.id) && text(row.name) && text(row.baseCurrency);
const accountRow = (row: unknown): row is {id: string; chartId: string; code: string; name: string; category: string; currency: string; controlKind: string} =>
  exact(row, ['id', 'chartId', 'code', 'name', 'category', 'currency', 'controlKind']) &&
  id(row.id) && id(row.chartId) && text(row.code) && text(row.name) && text(row.category) && text(row.currency) && text(row.controlKind);
const periodRow = (row: unknown): row is {id: string; name: string; startDate: string; endDate: string; state: string; version: number} =>
  exact(row, ['id', 'name', 'startDate', 'endDate', 'state', 'version']) &&
  id(row.id) && text(row.name) && text(row.startDate) && text(row.endDate) && text(row.state) && integer(row.version);
const rateRow = (row: unknown): row is {id: string; currency: string; effectiveDate: string; currencyPerUsd: string; confirmedAt: number} =>
  exact(row, ['id', 'currency', 'effectiveDate', 'currencyPerUsd', 'confirmedAt']) &&
  id(row.id) && text(row.currency) && text(row.effectiveDate) && text(row.currencyPerUsd) && integer(row.confirmedAt);
const rows = (value: unknown, guard: (row: unknown) => boolean): boolean =>
  Array.isArray(value) && value.length <= 10000 && value.every(guard);
const defaultRow = (row: unknown): boolean =>
  exact(row, ['id', 'chartId', 'currency', 'receivableAccountId', 'revenueAccountId', 'taxAccountId', 'status', 'version', 'reason', 'reviewReason', 'canReview', 'canApprove', 'canReject', 'usable']) &&
  id(row.id) && id(row.chartId) && text(row.currency) && id(row.receivableAccountId) && id(row.revenueAccountId) &&
  (row.taxAccountId === null || id(row.taxAccountId)) &&
  (row.status === 'draft' || row.status === 'approved' || row.status === 'rejected' || row.status === 'superseded') &&
  integer(row.version) && text(row.reason) && (row.reviewReason === null || text(row.reviewReason)) &&
  typeof row.canReview === 'boolean' && typeof row.canApprove === 'boolean' && typeof row.canReject === 'boolean' && typeof row.usable === 'boolean';

/** Exact retained sales view shape (domain SalesPostingSetupView):
 * no extra or missing fields, Company bound to the page actor. */
function validView(value: unknown, actor: WorkContext): value is SalesPostingSetupView {
  if (
    !exact(value, ['companyId', 'available', 'contextKey', 'unavailableReason', 'canCreateChart', 'canCreateAccount', 'canCreatePeriod', 'canConfirmRate', 'canPrepareDefaults', 'charts', 'accounts', 'periods', 'rates', 'defaults']) ||
    value.companyId !== actor.companyId ||
    typeof value.available !== 'boolean' ||
    !(value.contextKey === null || contextKey(value.contextKey)) ||
    typeof value.canCreateChart !== 'boolean' ||
    typeof value.canCreateAccount !== 'boolean' ||
    typeof value.canCreatePeriod !== 'boolean' ||
    typeof value.canConfirmRate !== 'boolean' ||
    typeof value.canPrepareDefaults !== 'boolean' ||
    !(value.unavailableReason === null || value.unavailableReason === 'authority-required' || value.unavailableReason === 'purchase-required') ||
    !rows(value.charts, chartRow) ||
    !rows(value.accounts, accountRow) ||
    !rows(value.periods, periodRow) ||
    !rows(value.rates, rateRow) ||
    !rows(value.defaults, defaultRow)
  ) {
    return false;
  }
  if (value.available) return value.contextKey !== null;
  return (
    value.contextKey === null &&
    !value.canCreateChart &&
    !value.canCreateAccount &&
    !value.canCreatePeriod &&
    !value.canConfirmRate &&
    !value.canPrepareDefaults &&
    (value.charts as unknown[]).length === 0 &&
    (value.accounts as unknown[]).length === 0 &&
    (value.periods as unknown[]).length === 0 &&
    (value.rates as unknown[]).length === 0 &&
    (value.defaults as unknown[]).length === 0
  );
}

function pageHeaders(actor: WorkContext, incoming: Headers): Headers {
  const authority = actor.authority;
  if (!authority || !integer(authority.revision) || !integer(authority.assignmentVersion)) throw unavailable();
  const out = new Headers({accept: 'application/json'});
  const cookie = incoming.get('cookie');
  if (cookie !== null) {
    if (new TextEncoder().encode(cookie).length > 8192) {
      throw new ApiError(413, 'NATIVE_FINANCE_UNAVAILABLE', MESSAGE);
    }
    out.set('cookie', cookie);
  }
  const origin = incoming.get('origin');
  if (origin !== null) out.set('origin', origin);
  out.set('x-erpx-context-company', actor.companyId);
  out.set('x-erpx-context-assignment', actor.assignmentId);
  out.set('x-erpx-context-revision', String(authority.revision));
  out.set('x-erpx-context-assignment-version', String(authority.assignmentVersion));
  if (actor.scope.kind === 'branch') out.set('x-erpx-workspace-branch', actor.scope.branchSlug);
  if (actor.scope.kind === 'department') {
    if (actor.scope.branchSlug) out.set('x-erpx-workspace-branch', actor.scope.branchSlug);
    out.set('x-erpx-workspace-department', actor.scope.departmentSlug);
  }
  return out;
}

function directGet(url: URL, out: Headers, signal: AbortSignal): Promise<Response> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import('node:http').ProxyEnv});
    const outgoing = httpRequest(url, {method: 'GET', agent, maxHeaderSize: 8192, headers: Object.fromEntries(out), signal}, (incoming) => {
      incoming.once('close', () => agent.destroy());
      try {
        const replyHeaders = new Headers();
        for (let i = 0; i < incoming.rawHeaders.length; i += 2) replyHeaders.append(incoming.rawHeaders[i]!, incoming.rawHeaders[i + 1]!);
        resolve(new Response(Readable.toWeb(incoming) as unknown as ReadableStream<Uint8Array>, {status: incoming.statusCode ?? 502, headers: replyHeaders}));
      } catch (error) {
        incoming.destroy();
        agent.destroy();
        reject(error);
      }
    });
    outgoing.once('error', (error) => {
      agent.destroy();
      reject(error);
    });
    outgoing.end();
  });
}

async function readBody(response: Response): Promise<Uint8Array> {
  const reader = response.body!.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  try {
    for (;;) {
      const part = await reader.read();
      if (part.done) break;
      size += part.value.length;
      if (size > 2 * 1024 * 1024) {
        await reader.cancel();
        throw badGateway();
      }
      chunks.push(part.value);
    }
  } finally {
    reader.releaseLock();
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.length;
  }
  return bytes;
}

/** Page bridge to the mounted native sales posting setup GET (W379 route
 * mirror): the page actor comes from requireWorkContext as before; cookie
 * and origin forward from the page request and the x-erpx-context facts are
 * bound to that verified actor. Absent config or any native failure fails
 * closed; no TypeScript reader is selected. */
export async function nativeSalesPostingSetup(actor: WorkContext, holdingSlug: string): Promise<SalesPostingSetupView> {
  const config = settings(process.env.ERPX_NATIVE_FINANCE_SETUP_CONFIG);
  if (actor.holdingSlug !== holdingSlug) throw unavailable();
  const incoming = (await currentSession()).requestHeaders;
  const host = incoming.get('host');
  const target = host
    ? config.holdings.find((holding) => holding.holdingSlug === holdingSlug && new URL(holding.origin).host === host && holding.holdingId === actor.holdingId)
    : undefined;
  if (!target) throw new ApiError(404, 'NOT_FOUND', 'Not found.');
  const origin = incoming.get('origin');
  if (origin !== null && origin !== target.origin) throw new ApiError(403, 'ORIGIN_FORBIDDEN', 'Use the application origin.');
  const out = pageHeaders(actor, incoming);
  out.set('host', host!);
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holdingSlug)}/commerce/sales-posting-setup`, config.privateBaseUrl);
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), config.timeoutMs);
  try {
    const response = await directGet(url, out, controller.signal);
    if (response.status >= 300 && response.status < 400) {
      void response.body?.cancel();
      throw badGateway();
    }
    if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
      void response.body?.cancel();
      throw badGateway();
    }
    let value: unknown;
    try {
      value = JSON.parse(new TextDecoder('utf-8', {fatal: true}).decode(await readBody(response)));
    } catch (error) {
      if (error instanceof ApiError) throw error;
      throw badGateway();
    }
    if ((response.status === 200 || response.status === 201) && object(value) && validView(value.data, actor)) return value.data;
    const error = object(value) && object(value.error) ? value.error : undefined;
    if (response.status < 400 || response.status > 599 || !error || typeof error.code !== 'string' || typeof error.message !== 'string') throw badGateway();
    throw new ApiError(response.status, error.code, error.message);
  } catch (error) {
    if (error instanceof ApiError) throw error;
    throw unavailable();
  } finally {
    clearTimeout(timer);
  }
}

