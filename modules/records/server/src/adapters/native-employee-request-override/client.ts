import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';

/**
 * Strict private transport for the native Records employee-request override
 * read. The composition owner executes the `(id, company_id)` sqlx row read and
 * the shared department-override port; this bridge emits no SQL, accepts no SQL
 * from a caller and fails closed when the native owner is unavailable or its
 * payload is malformed. There is no TypeScript fallback.
 *
 * A server-internal caller needs only a companyId and a request id: no Account
 * session, authority/IAM context or cookie is required. An optional plain
 * actor supplies the identity facts the owner staff check needs; without it
 * `canOverride` only states that the row waits at an overridable department
 * step.
 */
type Holding = Readonly<{
  origin: string;
  holdingSlug: string;
  holdingId: string;
  companyId: string;
}>;
type Settings = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

/** The employee_requests row shape, keys unchanged for server consumers. */
export type NativeOverrideRequest = Readonly<{
  id: string;
  company_id: string;
  branch_id: string | null;
  department_id: string | null;
  kind: string;
  category: string;
  title: string;
  description: string;
  location: string;
  impact: string;
  needed_date: string | null;
  items_json: string;
  currency: string;
  requester_user_id: string;
  created_by: string;
  parent_request_id: string | null;
  state: string;
  team_id: string | null;
  assignee_user_id: string | null;
  routing_json: string;
  approval_json: string;
  blocked_reason: string | null;
  resolution: string;
  purchase_order_id: string | null;
  handover_json: string;
  version: number;
  evidence_version: number;
  created_at: number;
  updated_at: number;
  engagement_id: string | null;
}>;

type NativeOverrideActor = Readonly<{
  userId: string;
  assignmentId: string;
  branchId?: string | null;
  departmentId?: string | null;
}>;

export type NativeEmployeeRequestOverride = Readonly<{
  request: NativeOverrideRequest;
  canOverride: boolean;
}>;

const ENV = 'ERPX_NATIVE_RECORDS_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const MAX_SAFE_INTEGER = 9_007_199_254_740_991;

const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const identifier = (value: unknown): value is string =>
  typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 200;

const unavailable = (
  code = 'RECORDS_OVERRIDE_READ_UNAVAILABLE',
  message = 'The native Records employee-request override read is unavailable.',
): never => {
  throw new ApiError(503, code, message);
};

/** A rejected request or reply fails closed; the caller never falls back. */
const rejected = (code: string): never =>
  unavailable(code, 'The native Records employee-request override read was rejected.');

function configuration(): Settings {
  const raw = process.env[ENV];
  if (!raw) return unavailable('RECORDS_OVERRIDE_READ_CONFIGURATION_REQUIRED');
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return unavailable('RECORDS_OVERRIDE_READ_CONFIGURATION_INVALID');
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
    return unavailable('RECORDS_OVERRIDE_READ_CONFIGURATION_INVALID');
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    return unavailable('RECORDS_OVERRIDE_READ_CONFIGURATION_INVALID');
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
    return unavailable('RECORDS_OVERRIDE_READ_CONFIGURATION_INVALID');
  const holdings: Holding[] = [];
  const seen = new Set<string>();
  for (const item of value.holdings) {
    if (
      !record(item) ||
      typeof item.origin !== 'string' ||
      typeof item.holdingSlug !== 'string' ||
      !/^[a-z0-9_-]{1,128}$/.test(item.holdingSlug) ||
      !identifier(item.holdingId) ||
      !identifier(item.companyId)
    )
      return unavailable('RECORDS_OVERRIDE_READ_CONFIGURATION_INVALID');
    let origin: URL;
    try {
      origin = new URL(item.origin);
    } catch {
      return unavailable('RECORDS_OVERRIDE_READ_CONFIGURATION_INVALID');
    }
    if (
      origin.protocol !== 'https:' ||
      origin.origin !== item.origin ||
      origin.username ||
      origin.password
    )
      return unavailable('RECORDS_OVERRIDE_READ_CONFIGURATION_INVALID');
    const key = `${item.holdingId}\u0000${item.companyId}`;
    if (seen.has(key))
      return unavailable('RECORDS_OVERRIDE_READ_CONFIGURATION_INVALID');
    seen.add(key);
    holdings.push({
      origin: origin.origin,
      holdingSlug: item.holdingSlug,
      holdingId: item.holdingId,
      companyId: item.companyId,
    });
  }
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs, holdings };
}

/** Select the exact registered Holding for the company. There is deliberately
 *  no first-holding default: an unresolved or ambiguous Holding fails closed. */
function selectHolding(config: Settings, companyId: string): Holding {
  const matches = config.holdings.filter((holding) => holding.companyId === companyId);
  if (matches.length !== 1)
    return unavailable('RECORDS_OVERRIDE_READ_HOLDING_UNRESOLVED');
  return matches[0];
}

const text = (value: unknown): string => {
  if (typeof value !== 'string') return rejected('RECORDS_OVERRIDE_READ_RESPONSE_INVALID');
  return value;
};

const optionalText = (value: unknown): string | null => {
  if (value === null) return null;
  if (typeof value !== 'string') return rejected('RECORDS_OVERRIDE_READ_RESPONSE_INVALID');
  return value;
};

/** PostgreSQL bigint values must stay exactly representable in JavaScript. */
const bigint = (value: unknown): number => {
  if (typeof value !== 'number' || !Number.isSafeInteger(value))
    return rejected('RECORDS_OVERRIDE_READ_RESPONSE_INVALID');
  if (Math.abs(value) > MAX_SAFE_INTEGER)
    return unavailable('DATABASE_NUMBER_OUT_OF_RANGE', 'The request could not be completed.');
  return value;
};

function requestRow(value: unknown): NativeOverrideRequest {
  if (!record(value)) return rejected('RECORDS_OVERRIDE_READ_RESPONSE_INVALID');
  return {
    id: text(value.id),
    company_id: text(value.company_id),
    branch_id: optionalText(value.branch_id),
    department_id: optionalText(value.department_id),
    kind: text(value.kind),
    category: text(value.category),
    title: text(value.title),
    description: text(value.description),
    location: text(value.location),
    impact: text(value.impact),
    needed_date: optionalText(value.needed_date),
    items_json: text(value.items_json),
    currency: text(value.currency),
    requester_user_id: text(value.requester_user_id),
    created_by: text(value.created_by),
    parent_request_id: optionalText(value.parent_request_id),
    state: text(value.state),
    team_id: optionalText(value.team_id),
    assignee_user_id: optionalText(value.assignee_user_id),
    routing_json: text(value.routing_json),
    approval_json: text(value.approval_json),
    blocked_reason: optionalText(value.blocked_reason),
    resolution: text(value.resolution),
    purchase_order_id: optionalText(value.purchase_order_id),
    handover_json: text(value.handover_json),
    version: bigint(value.version),
    evidence_version: bigint(value.evidence_version),
    created_at: bigint(value.created_at),
    updated_at: bigint(value.updated_at),
    engagement_id: optionalText(value.engagement_id),
  };
}

function validateActor(actor: NativeOverrideActor): boolean {
  return (
    identifier(actor.userId) &&
    identifier(actor.assignmentId) &&
    (actor.branchId === undefined || actor.branchId === null || identifier(actor.branchId)) &&
    (actor.departmentId === undefined || actor.departmentId === null || identifier(actor.departmentId))
  );
}

/** Read one employee-request override projection from the native owner. Only
 *  the bounded company identity, request id and optional plain actor facts
 *  cross the wire; no SQL is planned or returned to TypeScript. */
export async function nativeEmployeeRequestOverride(
  companyId: string,
  id: string,
  actor?: NativeOverrideActor,
): Promise<NativeEmployeeRequestOverride> {
  if (!identifier(companyId) || !identifier(id))
    return unavailable('RECORDS_OVERRIDE_READ_IDENTIFIER_INVALID');
  if (actor !== undefined && !validateActor(actor))
    return unavailable('RECORDS_OVERRIDE_READ_ACTOR_INVALID');
  const config = configuration();
  const target = selectHolding(config, companyId);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/requests/${encodeURIComponent(id)}/override`,
    config.privateBaseUrl,
  );
  let response: Response;
  try {
    response = await fetch(url, {
      method: 'POST',
      headers: {
        host: new URL(target.origin).host,
        origin: target.origin,
        accept: 'application/json',
        'content-type': 'application/json',
        'cache-control': 'no-cache',
        'x-erpx-context-company': companyId,
      },
      body: JSON.stringify(actor === undefined ? { companyId } : { companyId, actor }),
      cache: 'no-store',
      redirect: 'error',
      signal: AbortSignal.timeout(config.timeoutMs),
    });
  } catch {
    return unavailable();
  }
  if (response.status !== 200) {
    void response.body?.cancel().catch(() => undefined);
    const payload = await response.json().catch((): unknown => null);
    const error = record(payload) && record(payload.error) ? payload.error : undefined;
    if (response.status >= 400 && response.status < 500)
      throw new ApiError(
        response.status,
        typeof error?.code === 'string' ? error.code : 'RECORDS_OVERRIDE_READ_FAILED',
        typeof error?.message === 'string'
          ? error.message
          : 'The native Records employee-request override read was rejected.',
      );
    return unavailable();
  }
  const payload = await response.json().catch((): unknown => null);
  if (!record(payload) || !record(payload.data))
    return unavailable('RECORDS_OVERRIDE_READ_RESPONSE_INVALID');
  const data = payload.data;
  if (typeof data.canOverride !== 'boolean')
    return unavailable('RECORDS_OVERRIDE_READ_RESPONSE_INVALID');
  return { request: requestRow(data.request), canOverride: data.canOverride };
}
