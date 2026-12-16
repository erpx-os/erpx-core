import 'server-only';
import { headers } from 'next/headers';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';

/**
 * Strict private transport for the owner-local Planning command router.
 *
 * The mounted Rust owner route is the sole write authority: it owns the
 * business write, the serializable owner unit and the receipt/audit/outbox
 * ledger. This bridge emits no SQL, accepts no SQL from a caller and fails
 * closed when no registered Holding target or configured transport exists.
 */
type Holding = Readonly<{
  origin: string;
  host: string;
  holdingId: string;
  holdingSlug: string;
  companyId?: string;
}>;
type Settings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: readonly Holding[];
}>;

const ENV = 'ERPX_NATIVE_PLANNING_COMMAND_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const OPERATIONS = [
  'planning.scenario.create',
  'planning.scenario.cancel',
  'planning.recommendation.approve',
  'planning.recommendation.reject',
  'planning.resource.create',
  'planning.resource.update',
  'planning.resource.calendar',
] as const;
export type Operation = (typeof OPERATIONS)[number];

const unavailable = (message = 'The native Planning command is unavailable.'): never => {
  throw new ApiError(503, 'NATIVE_PLANNING_COMMAND_UNAVAILABLE', message);
};

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 4096): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= max;
const identifier = (value: unknown): value is string =>
  text(value, 200) && /^[A-Za-z0-9_.:-]+$/.test(String(value)) && String(value).length > 0;
const hostId = (value: unknown): value is string =>
  text(value, 512) && String(value).length > 0 && !/[\s/?#@]/.test(String(value));

function settings(raw: string): Settings {
  let value: unknown;
  try { value = JSON.parse(raw); } catch { throw unavailable('Native Planning transport is misconfigured.'); }
  if (
    !record(value) || !text(value.privateBaseUrl, 512) ||
    !Number.isSafeInteger(value.timeoutMs) ||
    (value.timeoutMs as number) < 250 || (value.timeoutMs as number) > 30_000 ||
    !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64
  ) throw unavailable('Native Planning transport is misconfigured.');
  let base: URL;
  try { base = new URL(value.privateBaseUrl as string); } catch { throw unavailable('Native Planning transport is misconfigured.'); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    RESERVED_PORTS.has(port) || (port >= 3200 && port <= 3299) ||
    base.username || base.password || base.origin !== value.privateBaseUrl
  ) throw unavailable('Native Planning transport is misconfigured.');
  const holdings: Holding[] = [];
  const hosts = new Set<string>();
  const ids = new Set<string>();
  for (const item of value.holdings) {
    if (
      !record(item) || !text(item.origin, 512) || !hostId(item.host) ||
      !identifier(item.holdingId) ||
      !text(item.holdingSlug, 128) || !/^[a-z0-9_-]+$/.test(String(item.holdingSlug)) ||
      (item.companyId !== undefined && !identifier(item.companyId))
    ) throw unavailable('Native Planning transport is misconfigured.');
    let origin: URL;
    try { origin = new URL(String(item.origin)); } catch { throw unavailable('Native Planning transport is misconfigured.'); }
    if (
      origin.protocol !== 'https:' || origin.origin !== item.origin ||
      origin.username || origin.password || origin.host !== String(item.host) ||
      hosts.has(String(item.host)) || ids.has(String(item.holdingId))
    ) throw unavailable('Native Planning transport is misconfigured.');
    hosts.add(String(item.host));
    ids.add(String(item.holdingId));
    holdings.push({
      origin: origin.origin,
      host: String(item.host),
      holdingSlug: String(item.holdingSlug),
      holdingId: String(item.holdingId),
      ...(item.companyId === undefined ? {} : { companyId: String(item.companyId) }),
    });
  }
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs as number, holdings };
}

/** Next throws synchronously outside a request scope, so `.catch` alone
 * never runs; read inside try/catch and treat absence as no headers. */
async function incomingHeaders(): Promise<Awaited<ReturnType<typeof headers>> | null> {
  try { return await headers(); } catch { return null; }
}

async function targetFor(config: Settings, actor: WorkContext): Promise<Holding> {
  const incoming = await incomingHeaders();
  const host = incoming?.get('host') ?? null;
  const target = config.holdings.find(
    holding =>
      holding.holdingId === actor.holdingId &&
      holding.holdingSlug === actor.holdingSlug &&
      (holding.companyId === undefined || holding.companyId === actor.companyId),
  );
  if (!target || (host !== null && host !== target.host))
    throw unavailable('The current Holding workspace changed. Reload and try again.');
  return target;
}

function route(operation: Operation, recordId: string, slug: string): string {
  const base = `/api/v1/holdings/${encodeURIComponent(slug)}/planning`;
  switch (operation) {
    case 'planning.scenario.create': return `${base}/scenarios`;
    case 'planning.scenario.cancel': return `${base}/scenarios/${encodeURIComponent(recordId)}`;
    case 'planning.recommendation.approve':
    case 'planning.recommendation.reject': return `${base}/recommendations/${encodeURIComponent(recordId)}`;
    case 'planning.resource.create': return `${base}/resources`;
    case 'planning.resource.update': return `${base}/resources/${encodeURIComponent(recordId)}`;
    case 'planning.resource.calendar': return `${base}/resources/${encodeURIComponent(recordId)}/calendar`;
  }
}

/** Execute one owner write in Rust on the owner's serializable unit. The route
 * owns the SQL, replay, guards, receipt, audit and outbox; no TS SQL and no
 * caller-supplied predicate crosses this port. */
export async function nativePlanningCommand<Result>(
  actor: WorkContext,
  operation: Operation,
  recordId: string,
  input: unknown,
  key: string,
): Promise<Result> {
  const raw = process.env[ENV];
  if (raw === undefined) return unavailable('The native Planning transport is not configured.');
  if (
    !OPERATIONS.includes(operation) || !identifier(recordId) ||
    !/^[A-Za-z0-9:_.-]{8,180}$/.test(key) || !record(input)
  ) throw unavailable('Review the Planning command request.');
  if (new TextEncoder().encode(JSON.stringify(input)).length > 64 * 1024)
    throw unavailable('Review the Planning command request.');
  const config = settings(raw);
  const target = await targetFor(config, actor);
  if (target.companyId !== undefined && target.companyId !== actor.companyId)
    throw unavailable('The current Company workspace changed. Reload and try again.');
  const headersIn = await incomingHeaders();
  const h = new Headers({
    host: target.host,
    origin: target.origin,
    accept: 'application/json',
    'content-type': 'application/json',
    'cache-control': 'no-cache',
    'idempotency-key': key,
    'x-erpx-context-company': actor.companyId,
  });
  if (actor.branchId) h.set('x-erpx-workspace-branch', actor.branchId);
  if (actor.departmentId) h.set('x-erpx-workspace-department', actor.departmentId);
  const cookie = headersIn?.get('cookie');
  if (cookie) {
    if (new TextEncoder().encode(cookie).length > 8192) throw unavailable();
    h.set('cookie', cookie);
  }
  const url = new URL(route(operation, recordId, target.holdingSlug), config.privateBaseUrl);
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), config.timeoutMs);
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST', headers: h, body: JSON.stringify(input),
      signal: controller.signal, redirect: 'error', cache: 'no-store',
    });
  } catch {
    return unavailable();
  } finally {
    clearTimeout(timer);
  }
  if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json') {
    void response.body?.cancel().catch(() => undefined);
    if (response.status >= 400 && response.status < 500) throw unavailable('The native Planning command was rejected.');
    return unavailable();
  }
  let parsed: unknown;
  try { parsed = await response.json(); } catch { return unavailable('The native Planning acknowledgement was invalid.'); }
  if (!record(parsed)) return unavailable('The native Planning acknowledgement was invalid.');
  if (record(parsed.error)) {
    const code = text(parsed.error.code, 100) ? String(parsed.error.code) : undefined;
    const message = text(parsed.error.message, 300) ? String(parsed.error.message) : undefined;
    throw new ApiError(
      response.status >= 400 && response.status < 500 ? response.status : 503,
      code ?? 'NATIVE_PLANNING_FAILED',
      message ?? 'The native Planning command was rejected.',
    );
  }
  if (!response.ok) return unavailable();
  if (!record(parsed.data) || !record(parsed.context))
    return unavailable('The native Planning acknowledgement was invalid.');
  return parsed.data as Result;
}
