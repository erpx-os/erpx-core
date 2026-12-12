import 'server-only';
import { Agent, request as httpRequest } from 'node:http';
import { Readable } from 'node:stream';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { ManufacturingPostingSetupView } from '@erpx/commerce-server/public/manufacturing-posting-setup';

/**
 * Fail-closed loopback transport for the native R3 Manufacturing
 * posting-setup GET (N341 Option A). The owner axum router is the only
 * reader once composition mounts it; the settings page SSR seed calls
 * this client. Absent config or any native failure surfaces
 * unavailable; no TypeScript reader is ever selected here.
 * Same loopback config (`ERPX_NATIVE_MANUFACTURING_POSTING_CONFIG`) as
 * the prerequisites client.
 */
type Target = { origin: string; holdingSlug: string; holdingId: string };
type Settings = { privateBaseUrl: string; timeoutMs: number; holdings: Target[] };
const MESSAGE = 'The native Manufacturing posting setup service is unavailable.';
const unavailable = (status = 503) => new ApiError(status, 'NATIVE_MANUFACTURING_UNAVAILABLE', MESSAGE);
const obj = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value);
const exact = (value: unknown, keys: readonly string[]): value is Record<string, unknown> =>
  obj(value) && Object.keys(value).length === keys.length && keys.every((key) => Object.hasOwn(value, key));
const text = (value: unknown): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= 512;
const id = (value: unknown): value is string => text(value) && value.length > 0;
const int = (value: unknown): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
const contextKey = (value: unknown) => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);

export function nativeManufacturingPostingSetupAvailable(): boolean {
  return process.env.ERPX_NATIVE_MANUFACTURING_POSTING_CONFIG !== undefined;
}

/** Strict ERPX_NATIVE_MANUFACTURING_POSTING_CONFIG: loopback private base,
 * exact registered Holding targets. Any doubt fails closed with 503. */
function settings(raw: string | undefined): Settings {
  if (raw === undefined) throw unavailable();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw unavailable();
  }
  if (!obj(value)) throw unavailable();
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
  )
    throw unavailable();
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
  )
    throw unavailable();
  const hosts = new Set<string>();
  const slugs = new Set<string>();
  for (const entry of record.holdings) {
    if (!obj(entry)) throw unavailable();
    const holding = entry as Record<string, unknown>;
    if (
      typeof holding.origin !== 'string' ||
      typeof holding.holdingSlug !== 'string' ||
      typeof holding.holdingId !== 'string' ||
      !/^[a-z0-9_-]{1,128}$/.test(holding.holdingSlug) ||
      !holding.holdingId ||
      new TextEncoder().encode(holding.holdingId).length > 200
    )
      throw unavailable();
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
    )
      throw unavailable();
    hosts.add(origin.host);
    slugs.add(holding.holdingSlug);
  }
  return record as unknown as Settings;
}

const chartRow = (row: unknown) =>
  exact(row, ['id', 'name', 'baseCurrency']) && id(row.id) && text(row.name) && text(row.baseCurrency);
const accountRow = (row: unknown) =>
  exact(row, ['id', 'chartId', 'code', 'name', 'category', 'currency', 'controlKind']) &&
  id(row.id) && id(row.chartId) && text(row.code) && text(row.name) && text(row.category) && text(row.currency) && text(row.controlKind);
const rows = (value: unknown, guard: (row: unknown) => boolean) =>
  Array.isArray(value) && value.length <= 10000 && value.every(guard);
const mappingFields = ['chartId', 'currency', 'receivableAccountId', 'payableAccountId', 'revenueAccountId', 'inventoryAccountId', 'clearingAccountId', 'cogsAccountId', 'inputTaxAccountId', 'outputTaxAccountId', 'cashAccountId'] as const;
const configurationRow = (value: unknown) =>
  exact(value, [...mappingFields]) && mappingFields.every((field) => id((value as Record<string, unknown>)[field]));

/** Exact retained view (ManufacturingPostingSetupView), bound to the
 * actor Company; mirrors `validManufacturingPostingSetup` in
 * `posting-setup-command.ts` plus exact-key strictness. A refs-only
 * native projection is rejected fail-closed. */
function validView(value: unknown, actor: WorkContext): value is ManufacturingPostingSetupView {
  if (
    !exact(value, ['companyId', 'available', 'configured', 'version', 'canConfigure', 'contextKey', 'configuration', 'charts', 'accounts', 'expectedSalesDefaults', 'requiresApprovedDefaults', 'unsupportedExistingMapping', 'unavailableReason']) ||
    value.companyId !== actor.companyId ||
    typeof value.available !== 'boolean' ||
    typeof value.canConfigure !== 'boolean' ||
    typeof value.requiresApprovedDefaults !== 'boolean' ||
    typeof value.unsupportedExistingMapping !== 'boolean' ||
    !(value.expectedSalesDefaults === null || (obj(value.expectedSalesDefaults) && exact(value.expectedSalesDefaults, ['id', 'version']) && id(value.expectedSalesDefaults.id) && int(value.expectedSalesDefaults.version) && (value.expectedSalesDefaults.version as number) >= 1)) ||
    !rows(value.charts, chartRow) ||
    !rows(value.accounts, accountRow)
  )
    return false;
  if (!value.available)
    return (
      value.contextKey === null &&
      value.configuration === null &&
      value.configured === null &&
      value.version === null &&
      !value.canConfigure &&
      value.expectedSalesDefaults === null &&
      (value.charts as unknown[]).length === 0 &&
      (value.accounts as unknown[]).length === 0 &&
      (value.unavailableReason === 'authority-required' || value.unavailableReason === 'purchase-required') &&
      value.requiresApprovedDefaults === false &&
      value.unsupportedExistingMapping === false
    );
  if (
    !contextKey(value.contextKey) ||
    !(value.unavailableReason === null || value.unavailableReason === 'history-requires-review' || value.unavailableReason === 'sales-defaults-required')
  )
    return false;
  if (value.canConfigure && (value.unavailableReason !== null || (value.requiresApprovedDefaults && value.expectedSalesDefaults === null)))
    return false;
  if (value.configured === true) return value.version === 1 && !value.canConfigure && configurationRow(value.configuration);
  return value.configured === false && value.version === 0 && value.configuration === null;
}

/** Direct loopback GET: fetch would drop the registered-Holding Host the
 * native router matches on, and would honor proxy env. */
function directGet(url: URL, out: Headers, signal: AbortSignal): Promise<Response> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({ keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import('node:http').ProxyEnv });
    const outgoing = httpRequest(url, { method: 'GET', agent, maxHeaderSize: 8192, headers: Object.fromEntries(out), signal }, (incoming) => {
      incoming.once('close', () => agent.destroy());
      try {
        const replyHeaders = new Headers();
        for (let i = 0; i < incoming.rawHeaders.length; i += 2) replyHeaders.append(incoming.rawHeaders[i]!, incoming.rawHeaders[i + 1]!);
        resolve(new Response(Readable.toWeb(incoming) as unknown as ReadableStream<Uint8Array>, { status: incoming.statusCode ?? 502, headers: replyHeaders }));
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

async function boundedJson(response: Response): Promise<unknown> {
  if (response.body === null) throw unavailable(502);
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  try {
    for (;;) {
      const part = await reader.read();
      if (part.done) break;
      size += part.value.length;
      if (size > 2 * 1024 * 1024) {
        await reader.cancel();
        throw unavailable(502);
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
  try {
    return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
  } catch {
    throw unavailable(502);
  }
}

/**
 * GET the posting-setup view from the native axum router over loopback.
 * Session cookie/origin forward from the incoming headers (route Request
 * or RSC `headers()`); the x-erpx-context facts are bound to the
 * verified work actor, never the browser. Business errors from the
 * router pass through unchanged.
 */
export async function nativeManufacturingPostingSetup(
  incoming: Pick<Headers, 'get'>,
  actor: WorkContext,
  holdingSlug: string,
): Promise<ManufacturingPostingSetupView> {
  const config = settings(process.env.ERPX_NATIVE_MANUFACTURING_POSTING_CONFIG);
  if (actor.holdingSlug !== holdingSlug) throw unavailable();
  const host = incoming.get('host');
  const target = host
    ? config.holdings.find(
        (holding) => holding.holdingSlug === holdingSlug && new URL(holding.origin).host === host && holding.holdingId === actor.holdingId,
      )
    : undefined;
  if (!target) throw new ApiError(404, 'NOT_FOUND', 'Not found.');
  const origin = incoming.get('origin');
  if (origin !== null && origin !== target.origin)
    throw new ApiError(403, 'ORIGIN_FORBIDDEN', 'Use the application origin.');
  if (!actor.authority || !int(actor.authority.revision) || !int(actor.authority.assignmentVersion)) throw unavailable();
  const out = new Headers({ host: host!, accept: 'application/json' });
  const cookie = incoming.get('cookie');
  if (cookie !== null) {
    if (new TextEncoder().encode(cookie).length > 8192) throw unavailable(413);
    out.set('cookie', cookie);
  }
  if (origin !== null) out.set('origin', origin);
  out.set('x-erpx-context-company', actor.companyId);
  out.set('x-erpx-context-assignment', actor.assignmentId);
  out.set('x-erpx-context-revision', String(actor.authority.revision));
  out.set('x-erpx-context-assignment-version', String(actor.authority.assignmentVersion));
  if (actor.scope.kind === 'branch') out.set('x-erpx-workspace-branch', actor.scope.branchSlug);
  if (actor.scope.kind === 'department') {
    if (actor.scope.branchSlug) out.set('x-erpx-workspace-branch', actor.scope.branchSlug);
    out.set('x-erpx-workspace-department', actor.scope.departmentSlug);
  }
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(holdingSlug)}/production/posting-setup`,
    config.privateBaseUrl,
  );
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), config.timeoutMs);
  try {
    const response = await directGet(url, out, controller.signal);
    if (response.status >= 300 && response.status < 400) throw unavailable(502);
    if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') throw unavailable(502);
    const value = await boundedJson(response);
    if (response.status === 200 && obj(value) && validView(value.data, actor)) return value.data;
    const error = obj(value) && obj(value.error) ? value.error : undefined;
    if (
      response.status < 400 ||
      response.status > 599 ||
      !error ||
      typeof error.code !== 'string' ||
      !error.code ||
      typeof error.message !== 'string' ||
      !error.message
    )
      throw unavailable(502);
    throw new ApiError(response.status, error.code, error.message);
  } catch (error) {
    if (error instanceof ApiError) throw error;
    throw unavailable();
  } finally {
    clearTimeout(timer);
  }
}
