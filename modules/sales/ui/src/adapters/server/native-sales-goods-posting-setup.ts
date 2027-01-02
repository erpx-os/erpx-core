import 'server-only';
import {Agent, request as httpRequest} from 'node:http';
import {Readable} from 'node:stream';
import {currentSession, type WorkContext} from '@erpx/identity-access-server/public/authorization';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {SalesGoodsPostingSetupView} from '@erpx/commerce-server/public/sales-goods-posting-setup';

const MESSAGE = 'The native Commerce sales goods posting setup service is unavailable.';
const unavailable = () => new ApiError(503, 'COMMERCE_SALES_GOODS_POSTING_SETUP_UNAVAILABLE', MESSAGE);
const badGateway = () => new ApiError(502, 'COMMERCE_SALES_GOODS_POSTING_SETUP_UNAVAILABLE', MESSAGE);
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

/** Mirror of the native sales-service-products settings (commerce PDA
 * config): strict ERPX_NATIVE_COMMERCE_ORDER_CONFIG, localhost private
 * base, exact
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

const rows = (value: unknown, guard: (row: unknown) => boolean): boolean =>
  Array.isArray(value) && value.length <= 10000 && value.every(guard);
const chartRow = (row: unknown): row is {id: string; name: string; baseCurrency: string} =>
  exact(row, ['id', 'name', 'baseCurrency']) && id(row.id) && text(row.name) && text(row.baseCurrency);
const accountRow = (row: unknown): row is {id: string; chartId: string; code: string; name: string; category: string; currency: string; controlKind: string} =>
  exact(row, ['id', 'chartId', 'code', 'name', 'category', 'currency', 'controlKind']) &&
  id(row.id) && id(row.chartId) && text(row.code) && text(row.name) && text(row.category) && text(row.currency) && text(row.controlKind);
const configurationRow = (row: unknown): boolean =>
  exact(row, ['chartId', 'currency', 'receivableAccountId', 'payableAccountId', 'revenueAccountId', 'inventoryAccountId', 'clearingAccountId', 'cogsAccountId', 'inputTaxAccountId', 'outputTaxAccountId', 'cashAccountId']) &&
  id(row.chartId) && text(row.currency) && id(row.receivableAccountId) && id(row.payableAccountId) &&
  id(row.revenueAccountId) && id(row.inventoryAccountId) && id(row.clearingAccountId) && id(row.cogsAccountId) &&
  id(row.inputTaxAccountId) && id(row.outputTaxAccountId) && id(row.cashAccountId);
const expectedDefaults = (value: unknown): boolean =>
  value === null ||
  (exact(value, ['id', 'version']) && id(value.id) && integer(value.version) && value.version >= 1);

/** Exact retained goods view shape (domain SalesGoodsPostingSetupView):
 * no extra or missing fields, Company bound to the page actor. */
function validView(value: unknown, actor: WorkContext): value is SalesGoodsPostingSetupView {
  if (
    !exact(value, ['companyId', 'available', 'configured', 'version', 'canConfigure', 'contextKey', 'configuration', 'charts', 'accounts', 'expectedSalesDefaults', 'requiresApprovedDefaults', 'unavailableReason']) ||
    value.companyId !== actor.companyId ||
    typeof value.available !== 'boolean' ||
    typeof value.canConfigure !== 'boolean' ||
    typeof value.requiresApprovedDefaults !== 'boolean' ||
    !(value.contextKey === null || contextKey(value.contextKey)) ||
    !(value.configured === null || typeof value.configured === 'boolean') ||
    !(value.version === null || value.version === 0 || value.version === 1) ||
    !(value.unavailableReason === null || value.unavailableReason === 'authority-required' || value.unavailableReason === 'purchase-required' || value.unavailableReason === 'goods-history-requires-review' || value.unavailableReason === 'sales-defaults-required') ||
    !expectedDefaults(value.expectedSalesDefaults) ||
    !rows(value.charts, chartRow) ||
    !rows(value.accounts, accountRow)
  ) {
    return false;
  }
  if (!value.available) {
    return (
      value.configured === null &&
      value.version === null &&
      value.contextKey === null &&
      value.configuration === null &&
      !value.canConfigure &&
      !value.requiresApprovedDefaults &&
      value.expectedSalesDefaults === null &&
      (value.charts as unknown[]).length === 0 &&
      (value.accounts as unknown[]).length === 0 &&
      (value.unavailableReason === 'authority-required' || value.unavailableReason === 'purchase-required')
    );
  }
  if (value.contextKey === null) return false;
  if (!(value.unavailableReason === null || value.unavailableReason === 'goods-history-requires-review' || value.unavailableReason === 'sales-defaults-required')) return false;
  if (value.canConfigure && (value.unavailableReason !== null || (value.requiresApprovedDefaults && value.expectedSalesDefaults === null))) return false;
  if (value.configured === true && value.version === 1) return !value.canConfigure && configurationRow(value.configuration);
  return value.configured === false && value.version === 0 && value.configuration === null;
}

function pageHeaders(actor: WorkContext, incoming: Headers): Headers {
  const authority = actor.authority;
  if (!authority || !integer(authority.revision) || !integer(authority.assignmentVersion)) throw unavailable();
  const out = new Headers({accept: 'application/json'});
  const cookie = incoming.get('cookie');
  if (cookie !== null) {
    if (new TextEncoder().encode(cookie).length > 8192) {
      throw new ApiError(413, 'COMMERCE_SALES_GOODS_POSTING_SETUP_UNAVAILABLE', MESSAGE);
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

/** Page bridge to the mounted native sales-goods posting setup GET
 * (commerce posting-setup router mirror): the page actor comes from requireWorkContext as before; cookie
 * and origin forward from the page request and the x-erpx-context facts are
 * bound to that verified actor. Absent config or any native failure fails
 * closed; no TypeScript reader is selected. */
export async function nativeSalesGoodsPostingSetup(actor: WorkContext, holdingSlug: string): Promise<SalesGoodsPostingSetupView> {
  const config = settings(process.env.ERPX_NATIVE_COMMERCE_ORDER_CONFIG);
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
  const url = new URL(`/api/v1/holdings/${encodeURIComponent(holdingSlug)}/commerce/sales-goods-posting-setup`, config.privateBaseUrl);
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

