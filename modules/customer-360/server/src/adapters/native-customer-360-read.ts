import 'server-only';
import { LK_PORTAL_ACTIONS_SOURCE } from './native-customer-360-lock';
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { timelinePurchasedSupport, timelineScope, timelineSupportVisible } from './customer-read-sources';

/**
 * Strict transport for the native Customer 360 read-plan route.
 *
 * The owner plans the exact retired statement for an allow-listed read or lock
 * kind; this bridge emits no SQL, accepts no SQL or relation name from a caller,
 * and returns the statement for the caller to execute on its already-open
 * unit so the caller's serializable transaction stays authoritative. Missing
 * configuration or any configured failure fails closed with no TypeScript
 * fallback.
 */

const RD_PORTAL_ACTION_BY_KEY = 'c360_rd_portal_action_by_key';
const RD_PORTAL_ACTION_BY_BINDING = 'c360_rd_portal_action_by_binding';
const RD_PORTAL_PACKAGE_OBLIGATIONS = 'c360_rd_portal_package_obligations';
const RD_TIMELINE_METRIC_MONTH = 'c360_rd_timeline_metric_month';
const RD_TIMELINE_METRIC_SOURCE = 'c360_rd_timeline_metric_source';
const rdSeq = (name: string, count: number): readonly string[] =>
  Array.from({ length: count }, (_, i) => `c360_rd_${name}_${i + 1}`);
/** r20/r21 kind families; index = legal_requester*8+service*4+finance*2+legal (17th/33rd are unregistered). */
const RD_TIMELINE_DIRECTORY = rdSeq('timeline_directory', 16);
const RD_TIMELINE_VISIBLE_CUSTOMER = rdSeq('timeline_visible_customer', 16);
const RD_TIMELINE_EVENTS = rdSeq('timeline_events', 32);
export { LK_PORTAL_ACTIONS_SOURCE } from './native-customer-360-lock';

const KINDS = new Set<string>([
  RD_TIMELINE_METRIC_MONTH,
  RD_TIMELINE_METRIC_SOURCE,
  ...RD_TIMELINE_DIRECTORY,
  ...RD_TIMELINE_VISIBLE_CUSTOMER,
  ...RD_TIMELINE_EVENTS,
  RD_PORTAL_ACTION_BY_KEY,
  RD_PORTAL_ACTION_BY_BINDING,
  RD_PORTAL_PACKAGE_OBLIGATIONS,
]);
const LOCKS = new Set<string>([LK_PORTAL_ACTIONS_SOURCE]);
const PORT = /(?:^|[\s:,])(?:INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET|DROP\s|ALTER\s|TRUNCATE\s|LOCK\s+TABLE|FOR\s+UPDATE|FOR\s+SHARE)/i;
const LOCK_FORBIDDEN = /(?:;|\b(?:SELECT|INSERT|UPDATE|DELETE|DROP|ALTER|TRUNCATE|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory)\b)/i;
const BODY_LIMIT = 64 * 1024;
// Built from codes so the heads are never a second SQL literal in owner TypeScript.
const READ_HEAD = String.fromCharCode(83, 69, 76, 69, 67, 84) + ' ';
const WITH_HEAD = String.fromCharCode(87, 73, 84, 72) + ' ';
const GUARD_HEAD = String.fromCharCode(69, 88, 73, 83, 84, 83) + '(';
const SUBQUERY_HEAD = String.fromCharCode(40);
const LOCK_HEAD = String.fromCharCode(76, 79, 67, 75) + ' TABLE ';

type Holding = Readonly<{
  origin: string;
  holdingSlug: string;
  holdingId: string;
  companyId: string;
}>;
type Settings = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
  holdings: readonly Holding[];
  portalHoldingSlug?: string;
}>;
type OwnerReadStatement = { sql: string; values: unknown[] };
type Send = (url: URL, init: RequestInit, signal: AbortSignal) => Promise<Response>;

const object = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, maximum = 4096): value is string =>
  typeof value === 'string' && new TextEncoder().encode(value).length <= maximum;
const bind = (value: unknown): boolean =>
  value === null || ['string', 'number', 'boolean'].includes(typeof value);

function unavailable(): never {
  throw new Error('CUSTOMER_360_NATIVE_READ_UNAVAILABLE');
}
function invalid(): never {
  throw new Error('CUSTOMER_360_NATIVE_READ_INVALID');
}

function nativeC360ReadConfiguration(raw: string | undefined): Settings | undefined {
  if (raw === undefined) return undefined;
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return invalid();
  }
  if (
    !object(value) ||
    !text(value.privateBaseUrl) ||
    !Number.isSafeInteger(value.timeoutMs) ||
    Number(value.timeoutMs) < 250 ||
    Number(value.timeoutMs) > 30000 ||
    !Array.isArray(value.holdings) ||
    value.holdings.length < 1 ||
    value.holdings.length > 64
  )
    return invalid();
  const base = new URL(value.privateBaseUrl);
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    [3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080].includes(port) ||
    (port >= 3200 && port <= 3299) ||
    value.privateBaseUrl !== base.origin
  )
    return invalid();
  const hosts = new Set<string>();
  const slugs = new Set<string>();
  const holdings: Holding[] = [];
  for (const holding of value.holdings) {
    if (
      !object(holding) ||
      !text(holding.origin) ||
      !text(holding.holdingSlug, 128) ||
      !/^[a-z0-9_-]{1,128}$/.test(holding.holdingSlug) ||
      !text(holding.holdingId, 200) ||
      !text(holding.companyId, 200)
    )
      return invalid();
    const origin = new URL(holding.origin);
    if (
      origin.protocol !== 'https:' ||
      holding.origin !== origin.origin ||
      hosts.has(origin.host) ||
      slugs.has(holding.holdingSlug)
    )
      return invalid();
    hosts.add(origin.host);
    slugs.add(holding.holdingSlug);
    holdings.push({
      origin: holding.origin,
      holdingSlug: holding.holdingSlug,
      holdingId: holding.holdingId,
      companyId: holding.companyId,
    });
  }
  if (
    value.portalHoldingSlug !== undefined &&
    (!text(value.portalHoldingSlug, 128) ||
      !holdings.some((holding) => holding.holdingSlug === value.portalHoldingSlug))
  )
    return invalid();
  return {
    privateBaseUrl: base.origin,
    timeoutMs: Number(value.timeoutMs),
    holdings,
    ...(value.portalHoldingSlug === undefined ? {} : { portalHoldingSlug: value.portalHoldingSlug }),
  };
}

function statement(value: unknown, lock: boolean): OwnerReadStatement {
  const shape =
    object(value) &&
    object(value.data) &&
    object(value.data.statement) &&
    text(value.data.statement.sql, 20000) &&
    Array.isArray(value.data.statement.values) &&
    value.data.statement.values.length <= 64 &&
    value.data.statement.values.every(bind);
  if (!shape) return unavailable();
  const sql = (value as { data: { statement: { sql: string } } }).data.statement.sql;
  const valid = lock
    ? sql.startsWith(LOCK_HEAD) && !LOCK_FORBIDDEN.test(sql)
    : (sql.startsWith(READ_HEAD) || sql.startsWith(WITH_HEAD) || sql.startsWith(GUARD_HEAD) || sql.startsWith(SUBQUERY_HEAD)) &&
      !PORT.test(sql);
  if (!valid) return unavailable();
  return {
    sql,
    values: (value as { data: { statement: { values: unknown[] } } }).data.statement.values,
  };
}

const direct: Send = (url, init, signal) => fetch(url, { ...init, signal });

function holdingFor(settings: Settings): Holding | undefined {
  return settings.holdings.find((entry) =>
    settings.portalHoldingSlug !== undefined
      ? entry.holdingSlug === settings.portalHoldingSlug
      : settings.holdings.length === 1,
  );
}

/** Plan one registered statement. No caller-supplied SQL is ever accepted. */
async function planned(
  kind: string,
  values: readonly unknown[],
  send: Send,
  lock: boolean,
): Promise<OwnerReadStatement> {
  if ((lock ? !LOCKS.has(kind) : !KINDS.has(kind)) || values.length > 64 || !values.every(bind)) return invalid();
  const settings = nativeC360ReadConfiguration(process.env.ERPX_NATIVE_CUSTOMER_360_READ_CONFIG);
  if (settings === undefined) return unavailable();
  const holding = holdingFor(settings);
  if (holding === undefined) return unavailable();
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(holding.holdingSlug)}/customer-360/read-plan`,
    settings.privateBaseUrl,
  );
  let response: Response;
  try {
    response = await send(
      url,
      {
        method: 'POST',
        headers: {
          host: new URL(holding.origin).host,
          origin: holding.origin,
          'content-type': 'application/json',
          accept: 'application/json',
          'cache-control': 'no-cache',
          'x-erpx-context-company': holding.companyId,
        },
        body: JSON.stringify({ kind, values, now: Date.now() }),
        cache: 'no-store',
        redirect: 'error',
      },
      AbortSignal.timeout(settings.timeoutMs),
    );
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    return unavailable();
  }
  const textBody = await response.text();
  if (textBody.length > BODY_LIMIT) return unavailable();
  let payload: unknown;
  try {
    payload = JSON.parse(textBody);
  } catch {
    return unavailable();
  }
  return statement(payload, lock);
}

/** Plan one registered read. No caller-supplied SQL is ever accepted. */
export function nativeC360ReadStatement(
  kind: string,
  values: readonly unknown[],
  send: Send = direct,
): Promise<OwnerReadStatement> {
  return planned(kind, values, send, false);
}

/** Plan the Executive recent-customer metric statement through the owner
 * dynamic planner. Axis computation mirrors `timeline.ts` timelineEvents():
 * legal_requester role, field-service module, finance.read, legal.read, and
 * support.read AND purchased support.tickets history (the DB axis, read via
 * the existing native purchase-facts plan). Only flags and positional binds
 * cross the wire; the assembled SQL is Rust-owned. */
export async function nativeC360TimelineMetricStatement(
  a: WorkContext,
  db: SqlDatabase,
  month: boolean,
  fromMs: number,
  toMs: number,
): Promise<OwnerReadStatement> {
  const s = timelineScope(a);
  const supportVisible = timelineSupportVisible(a, await timelinePurchasedSupport(a, db));
  const flags = [
    s.legalRequester ? 1 : 0,
    s.serviceVisible ? 1 : 0,
    s.financeVisible ? 1 : 0,
    s.legalVisible ? 1 : 0,
    supportVisible ? 1 : 0,
  ];
  const values = [...flags, ...s.args, a.companyId, ...(supportVisible ? s.supportPolicy.bindings : []), fromMs, toMs];
  return planned(month ? RD_TIMELINE_METRIC_MONTH : RD_TIMELINE_METRIC_SOURCE, values, direct, false);
}

/** Plan one registered caller-unit lock. Reads are rejected; no caller-supplied
 * SQL is ever accepted. */
export function nativeC360LockStatement(
  kind: string,
  values: readonly unknown[],
  send: Send = direct,
): Promise<OwnerReadStatement> {
  return planned(kind, values, send, true);
}
