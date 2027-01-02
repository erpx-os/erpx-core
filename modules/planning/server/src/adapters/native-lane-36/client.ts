import 'server-only';
import { headers } from 'next/headers';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import type { Row } from '@erpx/commerce-server/public/commerce';

/**
 * Strict private transport for the owner-local Planning lane-36 scoped reads.
 * The mounted axum owner route is the sole read authority: it owns the SQL,
 * the projection and the Company/branch scope. This bridge emits no SQL,
 * accepts no SQL from a caller and fails closed when the native service is not
 * configured or returns anything other than the exact bounded envelope.
 *
 * Every registered Holding is supported. The target is selected from the
 * exact incoming Host. There is no first-Holding default and an unknown
 * target never reaches the private service.
 */
type Holding = Readonly<{
  origin: string;
  host: string;
  holdingId: string;
  holdingSlug: string;
}>;
type Config = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;

const ENV = 'ERPX_NATIVE_PLANNING_LANE36_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

const fail = (
  code = 'NATIVE_PLANNING_LANE36_UNAVAILABLE',
  status = 503,
  message = 'The native Planning scoped read is unavailable.',
): never => {
  throw new ApiError(status, code, message);
};
const record = (value: unknown): value is Row =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 4096): value is string =>
  typeof value === 'string' && [...value].length <= max;
const identifier = (value: unknown): value is string => text(value, 200) && [...value].length > 0;
const hostId = (value: unknown): value is string =>
  text(value, 512) && [...value].length > 0 && !/[\s/?#@]/.test(String(value));

function settings(raw: string): Config {
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return fail('NATIVE_PLANNING_LANE36_CONFIG_INVALID'); }
  if (
    !record(value) || !text(value.privateBaseUrl, 512) ||
    !Number.isSafeInteger(value.timeoutMs) ||
    (value.timeoutMs as number) < 250 || (value.timeoutMs as number) > 30_000 ||
    !Array.isArray(value.holdings) || value.holdings.length < 1 || value.holdings.length > 64
  ) return fail('NATIVE_PLANNING_LANE36_CONFIG_INVALID');
  let base: URL;
  try { base = new URL(value.privateBaseUrl as string); } catch { return fail('NATIVE_PLANNING_LANE36_CONFIG_INVALID'); }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    RESERVED_PORTS.has(port) || (port >= 3200 && port <= 3299) ||
    base.username || base.password || base.origin !== value.privateBaseUrl
  ) return fail('NATIVE_PLANNING_LANE36_CONFIG_INVALID');
  const holdings: Holding[] = [];
  const hosts = new Set<string>();
  const ids = new Set<string>();
  for (const item of value.holdings) {
    if (
      !record(item) || !text(item.origin, 512) || !hostId(item.host) ||
      !identifier(item.holdingId) ||
      !text(item.holdingSlug, 128) || !/^[a-z0-9_-]+$/.test(String(item.holdingSlug))
    ) return fail('NATIVE_PLANNING_LANE36_CONFIG_INVALID');
    let origin: URL;
    try { origin = new URL(String(item.origin)); } catch { return fail('NATIVE_PLANNING_LANE36_CONFIG_INVALID'); }
    if (
      origin.protocol !== 'https:' || origin.origin !== item.origin ||
      origin.username || origin.password || origin.host !== String(item.host) ||
      hosts.has(String(item.host)) || ids.has(String(item.holdingId))
    ) return fail('NATIVE_PLANNING_LANE36_CONFIG_INVALID');
    hosts.add(String(item.host));
    ids.add(String(item.holdingId));
    holdings.push({
      origin: origin.origin,
      host: String(item.host),
      holdingSlug: String(item.holdingSlug),
      holdingId: String(item.holdingId),
    });
  }
  return { privateBaseUrl: base.origin, timeoutMs: value.timeoutMs as number, holdings };
}

/** Next throws synchronously outside a request scope, so `.catch` alone
 * never runs; read inside try/catch and treat absence as no headers. */
async function incomingHeaders(): Promise<Awaited<ReturnType<typeof headers>> | null> {
  try { return await headers(); } catch { return null; }
}

/** Resolve exactly one registered Holding by exact incoming Host. No default. */
async function targetFor(config: Config): Promise<Holding> {
  const incoming = await incomingHeaders();
  const host = incoming?.get('host') ?? null;
  const target = host === null ? undefined : config.holdings.find(holding => holding.host === host);
  if (!target) return fail('WORK_CONTEXT_CHANGED', 409);
  return target;
}

export type NativePlanningPlan = Readonly<{
  sql: string;
  values: readonly unknown[];
  rows?: readonly Record<string, unknown>[];
  value?: boolean | null;
  affected?: number;
}>;

const planValue = (value: unknown): boolean =>
  value === null
  || (typeof value === 'string' && [...value].length <= 4096)
  || (typeof value === 'number' && Number.isSafeInteger(value))
  || typeof value === 'boolean';

/** Resolve one registered owner read, guard or version-step plan. The mounted
 * owner route is the sole SQL authority and executes the registered statement
 * in Rust: this bridge sends only the closed kind and positional values and
 * validates the exact single-statement envelope with its executed payload. */
export async function nativePlanningPlan(
  kind: string,
  values: readonly unknown[],
): Promise<NativePlanningPlan> {
  const raw = process.env[ENV];
  if (raw === undefined) return fail('NATIVE_PLANNING_LANE36_CONFIG_REQUIRED');
  if (
    !/^[a-z0-9][a-z0-9.-]{2,159}$/.test(kind) ||
    values.length > 64 ||
    !values.every(planValue)
  ) return fail('PLANNING_READ_PLAN_INVALID', 422);
  const config = settings(raw);
  const target = await targetFor(config);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/planning/read-plan`,
    config.privateBaseUrl,
  );
  let response: Response;
  try {
    response = await nativeRequest(url, {
      method: 'POST',
      headers: {
        host: target.host,
        accept: 'application/json',
        'content-type': 'application/json',
        'cache-control': 'no-cache',
      },
      body: JSON.stringify({ kind, values }),
    }, config.timeoutMs);
  } catch {
    return fail();
  }
  if (response.status === 403 || response.status === 404) return fail('PLANNING_READ_PLAN_NOT_FOUND', response.status);
  if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json')
    return fail();
  let parsed: unknown;
  try { parsed = JSON.parse(await response.text()); } catch { return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502); }
  if (!record(parsed)) return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  if (record(parsed.error)) {
    const code = parsed.error.code;
    const message = parsed.error.message;
    return fail(
      text(code, 100) ? String(code) : undefined,
      response.status >= 400 && response.status < 500 ? response.status : 503,
      text(message, 300) ? String(message) : undefined,
    );
  }
  if (!response.ok) return fail();
  if (!record(parsed.data)) return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  const statements = parsed.data.statements;
  if (!Array.isArray(statements) || statements.length !== 1) return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  const statement = statements[0];
  if (!record(statement) || !text(statement.sql, 16_384) || !Array.isArray(statement.values) ||
    statement.values.length !== values.length || !statement.values.every(planValue))
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  const rows = parsed.data.rows;
  if (rows !== undefined && (!Array.isArray(rows) || rows.length > 5000 || !rows.every(record)))
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  const affected = parsed.data.affected;
  if (affected !== undefined && (!Number.isSafeInteger(affected) || (affected as number) < 0))
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  const guardValue = parsed.data.value;
  if (guardValue !== undefined && guardValue !== null && typeof guardValue !== 'boolean')
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  if (parsed.data.kind !== undefined && parsed.data.kind !== kind)
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  return {
    sql: String(statement.sql),
    values: statement.values as readonly unknown[],
    ...(rows === undefined ? {} : { rows: rows as readonly Record<string, unknown>[] }),
    ...(guardValue === undefined ? {} : { value: guardValue as boolean | null }),
    ...(affected === undefined ? {} : { affected: affected as number }),
  };
}

/** Comparison row through the owner lane-36 rows route. The mounted route
 * owns the SQL, projection and Company/branch scope and returns the closed
 * comparison row (or null inside the envelope); this bridge only transports
 * the bounded scope facts and validates the exact envelope. */
export async function nativePlanningLane36Comparison(
  companyId: string,
  branchId: string | null,
  comparisonScenarioId: string,
  specificationId: string,
): Promise<Row | null> {
  const raw = process.env[ENV];
  if (raw === undefined) return fail('NATIVE_PLANNING_LANE36_CONFIG_REQUIRED');
  const config = settings(raw);
  const target = await targetFor(config);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/planning/lane-36/comparison`,
    config.privateBaseUrl,
  );
  if (branchId !== null) url.searchParams.set('branch', branchId);
  url.searchParams.set('comparisonScenarioId', comparisonScenarioId);
  url.searchParams.set('specificationId', specificationId);
  let response: Response;
  try {
    response = await nativeRequest(url, {
      method: 'GET',
      headers: {
        host: target.host,
        accept: 'application/json',
        'cache-control': 'no-cache',
        'x-erpx-context-company': companyId,
      },
    }, config.timeoutMs);
  } catch {
    return fail();
  }
  if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json')
    return fail();
  let parsed: unknown;
  try { parsed = JSON.parse(await response.text()); } catch { return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502); }
  if (!record(parsed)) return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  if (record(parsed.error)) {
    const code = parsed.error.code;
    const message = parsed.error.message;
    return fail(
      text(code, 100) ? String(code) : undefined,
      response.status >= 400 && response.status < 500 ? response.status : 503,
      text(message, 300) ? String(message) : undefined,
    );
  }
  if (!response.ok) return fail();
  if (parsed.kind !== 'comparison' || parsed.companyId !== companyId || parsed.branchId !== branchId)
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  const data = parsed.data;
  if (data === null) return null;
  if (!record(data) || typeof data.id !== 'string' || typeof data.shortages_json !== 'string' ||
    typeof data.feasible_date !== 'string' ||
    !Number.isSafeInteger(data.version) || !Number.isSafeInteger(data.required_minutes))
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  return data;
}

/** Scenario row through the owner lane-36 rows route. The mounted route
 * owns the SQL, projection and Company/branch scope and returns the closed
 * scenario row (or null inside the envelope); this bridge only transports
 * the bounded scope facts and validates the exact envelope. */
export async function nativePlanningLane36Scenario(
  companyId: string,
  branchId: string | null,
  id: string,
): Promise<Row | null> {
  const raw = process.env[ENV];
  if (raw === undefined) return fail('NATIVE_PLANNING_LANE36_CONFIG_REQUIRED');
  const config = settings(raw);
  const target = await targetFor(config);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/planning/lane-36/scenario`,
    config.privateBaseUrl,
  );
  if (branchId !== null) url.searchParams.set('branch', branchId);
  url.searchParams.set('id', id);
  let response: Response;
  try {
    response = await nativeRequest(url, {
      method: 'GET',
      headers: {
        host: target.host,
        accept: 'application/json',
        'cache-control': 'no-cache',
        'x-erpx-context-company': companyId,
      },
    }, config.timeoutMs);
  } catch {
    return fail();
  }
  if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json')
    return fail();
  let parsed: unknown;
  try { parsed = JSON.parse(await response.text()); } catch { return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502); }
  if (!record(parsed)) return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  if (record(parsed.error)) {
    const code = parsed.error.code;
    const message = parsed.error.message;
    return fail(
      text(code, 100) ? String(code) : undefined,
      response.status >= 400 && response.status < 500 ? response.status : 503,
      text(message, 300) ? String(message) : undefined,
    );
  }
  if (!response.ok) return fail();
  if (parsed.kind !== 'scenario' || parsed.companyId !== companyId || parsed.branchId !== branchId)
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  const data = parsed.data;
  if (data === null) return null;
  if (!record(data) || data.company_id !== companyId ||
    (branchId !== null && data.branch_id !== branchId) ||
    typeof data.id !== 'string' || typeof data.company_id !== 'string' ||
    typeof data.branch_id !== 'string' || typeof data.warehouse_id !== 'string' ||
    typeof data.specification_id !== 'string' || !Number.isSafeInteger(data.specification_version) ||
    !Number.isSafeInteger(data.demand_quantity_milli) || typeof data.due_date !== 'string' ||
    !Number.isSafeInteger(data.capacity_minutes) || typeof data.shortages_json !== 'string' ||
    typeof data.status !== 'string' || typeof data.created_by !== 'string' ||
    !Number.isSafeInteger(data.version) || !Number.isSafeInteger(data.created_at) ||
    !Number.isSafeInteger(data.updated_at) || typeof data.context_json !== 'string')
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  return data;
}

/** Scoped recommendation row through the owner lane-36 rows route. The
 * mounted route owns the SQL, projection and Company/branch scope and
 * returns the closed scoped recommendation row (or null inside the
 * envelope); this bridge only transports the bounded scope facts and
 * validates the exact envelope. */
export async function nativePlanningLane36ScopedRecommendation(
  companyId: string,
  branchId: string | null,
  id: string,
): Promise<Row | null> {
  const raw = process.env[ENV];
  if (raw === undefined) return fail('NATIVE_PLANNING_LANE36_CONFIG_REQUIRED');
  const config = settings(raw);
  const target = await targetFor(config);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/planning/lane-36/scoped-recommendation`,
    config.privateBaseUrl,
  );
  if (branchId !== null) url.searchParams.set('branch', branchId);
  url.searchParams.set('id', id);
  let response: Response;
  try {
    response = await nativeRequest(url, {
      method: 'GET',
      headers: {
        host: target.host,
        accept: 'application/json',
        'cache-control': 'no-cache',
        'x-erpx-context-company': companyId,
      },
    }, config.timeoutMs);
  } catch {
    return fail();
  }
  if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json')
    return fail();
  let parsed: unknown;
  try { parsed = JSON.parse(await response.text()); } catch { return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502); }
  if (!record(parsed)) return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  if (record(parsed.error)) {
    const code = parsed.error.code;
    const message = parsed.error.message;
    return fail(
      text(code, 100) ? String(code) : undefined,
      response.status >= 400 && response.status < 500 ? response.status : 503,
      text(message, 300) ? String(message) : undefined,
    );
  }
  if (!response.ok) return fail();
  if (parsed.kind !== 'scoped-recommendation' || parsed.companyId !== companyId || parsed.branchId !== branchId)
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  const data = parsed.data;
  if (data === null) return null;
  if (!record(data) || data.company_id !== companyId ||
    (branchId !== null && data.branch_id !== branchId) ||
    typeof data.id !== 'string' || typeof data.scenario_id !== 'string' ||
    !Number.isSafeInteger(data.scenario_version) ||
    !Number.isSafeInteger(data.recommended_quantity_milli) ||
    !Number.isSafeInteger(data.required_minutes) || typeof data.feasible_date !== 'string' ||
    typeof data.status !== 'string' || typeof data.created_by !== 'string' ||
    (data.reviewed_by !== null && typeof data.reviewed_by !== 'string') ||
    !Number.isSafeInteger(data.version) || !Number.isSafeInteger(data.created_at) ||
    !Number.isSafeInteger(data.updated_at) || typeof data.company_id !== 'string' ||
    typeof data.branch_id !== 'string' || typeof data.warehouse_id !== 'string' ||
    typeof data.specification_id !== 'string' || !Number.isSafeInteger(data.specification_version) ||
    typeof data.context_json !== 'string' || typeof data.scenario_created_by !== 'string')
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  return data;
}

const executiveText = (value: unknown): boolean =>
  value === null || typeof value === 'string';
const executiveRevision = (value: unknown): boolean =>
  value === null || Number.isSafeInteger(value);

/** Executive shortage row through the owner lane-36 rows route. The mounted
 * route owns the SQL, projection and Company/branch scope and returns the
 * closed executive evidence row (or null inside the envelope); this bridge
 * only transports the bounded scope facts and validates the exact envelope. */
export async function nativePlanningLane36ExecutiveShortage(
  companyId: string,
  branchId: string | null,
  id: string,
  from: string,
  to: string,
): Promise<Row | null> {
  const raw = process.env[ENV];
  if (raw === undefined) return fail('NATIVE_PLANNING_LANE36_CONFIG_REQUIRED');
  const config = settings(raw);
  const target = await targetFor(config);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/planning/lane-36/executive-shortage`,
    config.privateBaseUrl,
  );
  if (branchId !== null) url.searchParams.set('branch', branchId);
  url.searchParams.set('id', id);
  url.searchParams.set('from', from);
  url.searchParams.set('to', to);
  let response: Response;
  try {
    response = await nativeRequest(url, {
      method: 'GET',
      headers: {
        host: target.host,
        accept: 'application/json',
        'cache-control': 'no-cache',
        'x-erpx-context-company': companyId,
      },
    }, config.timeoutMs);
  } catch {
    return fail();
  }
  if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json')
    return fail();
  let parsed: unknown;
  try { parsed = JSON.parse(await response.text()); } catch { return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502); }
  if (!record(parsed)) return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  if (record(parsed.error)) {
    const code = parsed.error.code;
    const message = parsed.error.message;
    return fail(
      text(code, 100) ? String(code) : undefined,
      response.status >= 400 && response.status < 500 ? response.status : 503,
      text(message, 300) ? String(message) : undefined,
    );
  }
  if (!response.ok) return fail();
  if (parsed.kind !== 'executive-shortage' || parsed.companyId !== companyId || parsed.branchId !== branchId)
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  const data = parsed.data;
  if (data === null) return null;
  if (!record(data) || data.company_id !== companyId ||
    (branchId !== null && data.branch_id !== branchId) ||
    typeof data.scenario_id !== 'string' || typeof data.company_id !== 'string' ||
    typeof data.branch_id !== 'string' || !executiveText(data.branch_name) ||
    typeof data.warehouse_id !== 'string' || !executiveText(data.warehouse_name) ||
    typeof data.specification_id !== 'string' || !executiveText(data.specification_name) ||
    !executiveText(data.output_product_id) || !executiveText(data.output_product_name) ||
    !Number.isSafeInteger(data.specification_version) ||
    typeof data.demand_quantity_milli !== 'string' || typeof data.due_date !== 'string' ||
    typeof data.capacity_minutes !== 'string' || typeof data.scenario_status !== 'string' ||
    !Number.isSafeInteger(data.scenario_version) ||
    !Number.isSafeInteger(data.scenario_created_at) ||
    !Number.isSafeInteger(data.scenario_updated_at) ||
    !executiveText(data.recommendation_id) || !executiveText(data.recommendation_status) ||
    !executiveText(data.recommended_quantity_milli) || !executiveText(data.required_minutes) ||
    !executiveText(data.feasible_date) || !executiveRevision(data.recommendation_version) ||
    !executiveRevision(data.scenario_version_ref) ||
    !executiveRevision(data.recommendation_created_at) ||
    !executiveRevision(data.recommendation_updated_at) ||
    typeof data.shortage_count !== 'string' || typeof data.shortage_items_json !== 'string')
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  return data;
}

/** Executive recommendation row through the owner lane-36 rows route. The
 * mounted route owns the SQL, projection and Company/branch scope and
 * returns the closed executive evidence row for one closed eligibility
 * branch (or null inside the envelope); this bridge only transports the
 * bounded scope facts and validates the exact envelope. */
export async function nativePlanningLane36ExecutiveRecommendation(
  companyId: string,
  branchId: string | null,
  id: string,
  from: string,
  to: string,
  eligibility: 'proposed' | 'capacity',
): Promise<Row | null> {
  const raw = process.env[ENV];
  if (raw === undefined) return fail('NATIVE_PLANNING_LANE36_CONFIG_REQUIRED');
  const config = settings(raw);
  const target = await targetFor(config);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/planning/lane-36/executive-recommendation`,
    config.privateBaseUrl,
  );
  if (branchId !== null) url.searchParams.set('branch', branchId);
  url.searchParams.set('id', id);
  url.searchParams.set('from', from);
  url.searchParams.set('to', to);
  url.searchParams.set('eligibility', eligibility);
  let response: Response;
  try {
    response = await nativeRequest(url, {
      method: 'GET',
      headers: {
        host: target.host,
        accept: 'application/json',
        'cache-control': 'no-cache',
        'x-erpx-context-company': companyId,
      },
    }, config.timeoutMs);
  } catch {
    return fail();
  }
  if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json')
    return fail();
  let parsed: unknown;
  try { parsed = JSON.parse(await response.text()); } catch { return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502); }
  if (!record(parsed)) return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  if (record(parsed.error)) {
    const code = parsed.error.code;
    const message = parsed.error.message;
    return fail(
      text(code, 100) ? String(code) : undefined,
      response.status >= 400 && response.status < 500 ? response.status : 503,
      text(message, 300) ? String(message) : undefined,
    );
  }
  if (!response.ok) return fail();
  if (parsed.kind !== 'executive-recommendation' || parsed.companyId !== companyId || parsed.branchId !== branchId)
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  const data = parsed.data;
  if (data === null) return null;
  if (!record(data) || data.company_id !== companyId ||
    (branchId !== null && data.branch_id !== branchId) ||
    typeof data.scenario_id !== 'string' || typeof data.company_id !== 'string' ||
    typeof data.branch_id !== 'string' || !executiveText(data.branch_name) ||
    typeof data.warehouse_id !== 'string' || !executiveText(data.warehouse_name) ||
    typeof data.specification_id !== 'string' || !executiveText(data.specification_name) ||
    !executiveText(data.output_product_id) || !executiveText(data.output_product_name) ||
    !Number.isSafeInteger(data.specification_version) ||
    typeof data.demand_quantity_milli !== 'string' || typeof data.due_date !== 'string' ||
    typeof data.capacity_minutes !== 'string' || typeof data.scenario_status !== 'string' ||
    !Number.isSafeInteger(data.scenario_version) ||
    !Number.isSafeInteger(data.scenario_created_at) ||
    !Number.isSafeInteger(data.scenario_updated_at) ||
    !executiveText(data.recommendation_id) || !executiveText(data.recommendation_status) ||
    !executiveText(data.recommended_quantity_milli) || !executiveText(data.required_minutes) ||
    !executiveText(data.feasible_date) || !executiveRevision(data.recommendation_version) ||
    !executiveRevision(data.scenario_version_ref) ||
    !executiveRevision(data.recommendation_created_at) ||
    !executiveRevision(data.recommendation_updated_at) ||
    typeof data.shortage_count !== 'string' || typeof data.shortage_items_json !== 'string')
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  return data;
}

const wholeNumber = (value: unknown): boolean => Number.isSafeInteger(value);

/** One scoped list envelope through the owner lane-36 rows route. The mounted
 * route owns the SQL, projection and Company/branch scope and returns the
 * closed list (bounded by the owner at 500 rows); this bridge only transports
 * the bounded scope facts, validates the exact envelope and each closed row. */
async function nativePlanningLane36List(
  kind: string,
  companyId: string,
  branchId: string | null,
  validRow: (row: Row) => boolean,
): Promise<Row[]> {
  const raw = process.env[ENV];
  if (raw === undefined) return fail('NATIVE_PLANNING_LANE36_CONFIG_REQUIRED');
  const config = settings(raw);
  const target = await targetFor(config);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(target.holdingSlug)}/planning/lane-36/${encodeURIComponent(kind)}`,
    config.privateBaseUrl,
  );
  if (branchId !== null) url.searchParams.set('branch', branchId);
  let response: Response;
  try {
    response = await nativeRequest(url, {
      method: 'GET',
      headers: {
        host: target.host,
        accept: 'application/json',
        'cache-control': 'no-cache',
        'x-erpx-context-company': companyId,
      },
    }, config.timeoutMs);
  } catch {
    return fail();
  }
  if (response.headers.get('content-type')?.split(';')[0]?.trim() !== 'application/json')
    return fail();
  let parsed: unknown;
  try { parsed = JSON.parse(await response.text()); } catch { return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502); }
  if (!record(parsed)) return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  if (record(parsed.error)) {
    const code = parsed.error.code;
    const message = parsed.error.message;
    return fail(
      text(code, 100) ? String(code) : undefined,
      response.status >= 400 && response.status < 500 ? response.status : 503,
      text(message, 300) ? String(message) : undefined,
    );
  }
  if (!response.ok) return fail();
  if (parsed.kind !== kind || parsed.companyId !== companyId || parsed.branchId !== branchId)
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  const data = parsed.data;
  if (!Array.isArray(data) || data.length > 500 || !data.every(row => record(row) && validRow(row)))
    return fail('NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 502);
  return data as Row[];
}

/** Scenario scoped list through the owner lane-36 rows route. */
export async function nativePlanningLane36Scenarios(
  companyId: string,
  branchId: string | null,
): Promise<Row[]> {
  return nativePlanningLane36List('scenarios', companyId, branchId, row =>
    typeof row.id === 'string' && row.company_id === companyId &&
    (branchId === null || row.branch_id === branchId) &&
    typeof row.branch_id === 'string' && typeof row.warehouse_id === 'string' &&
    typeof row.specification_id === 'string' && Number.isSafeInteger(row.specification_version) &&
    Number.isSafeInteger(row.demand_quantity_milli) && typeof row.due_date === 'string' &&
    Number.isSafeInteger(row.capacity_minutes) && typeof row.shortages_json === 'string' &&
    typeof row.status === 'string' && typeof row.created_by === 'string' &&
    Number.isSafeInteger(row.version) && Number.isSafeInteger(row.created_at) &&
    Number.isSafeInteger(row.updated_at) && typeof row.context_json === 'string' &&
    typeof row.specification_name === 'string');
}

/** Recommendation scoped list through the owner lane-36 rows route. */
export async function nativePlanningLane36Recommendations(
  companyId: string,
  branchId: string | null,
): Promise<Row[]> {
  return nativePlanningLane36List('recommendations', companyId, branchId, row =>
    typeof row.id === 'string' && typeof row.scenario_id === 'string' &&
    Number.isSafeInteger(row.scenario_version) && Number.isSafeInteger(row.recommended_quantity_milli) &&
    Number.isSafeInteger(row.required_minutes) && typeof row.feasible_date === 'string' &&
    typeof row.status === 'string' && typeof row.created_by === 'string' &&
    (row.reviewed_by === null || typeof row.reviewed_by === 'string') &&
    Number.isSafeInteger(row.version) && Number.isSafeInteger(row.created_at) &&
    Number.isSafeInteger(row.updated_at) && row.company_id === companyId &&
    (branchId === null || row.branch_id === branchId) && typeof row.branch_id === 'string');
}

/** Resource scoped list through the owner lane-36 rows route. */
export async function nativePlanningLane36Resources(
  companyId: string,
  branchId: string | null,
): Promise<Row[]> {
  return nativePlanningLane36List('resources', companyId, branchId, row =>
    typeof row.id === 'string' && row.company_id === companyId &&
    (branchId === null || row.branch_id === branchId) &&
    typeof row.branch_id === 'string' && typeof row.code === 'string' &&
    typeof row.name === 'string' && wholeNumber(row.daily_minutes) &&
    typeof row.work_weekdays_json === 'string' && typeof row.status === 'string' &&
    wholeNumber(row.version) && typeof row.created_by === 'string' &&
    wholeNumber(row.created_at) && wholeNumber(row.updated_at));
}

/** Calendar scoped list through the owner lane-36 rows route. */
export async function nativePlanningLane36Calendar(
  companyId: string,
  branchId: string | null,
): Promise<Row[]> {
  return nativePlanningLane36List('calendar', companyId, branchId, row =>
    typeof row.resource_id === 'string' && typeof row.work_date === 'string' &&
    wholeNumber(row.available_minutes) && typeof row.reason === 'string' &&
    wholeNumber(row.version) && typeof row.updated_by === 'string' &&
    wholeNumber(row.updated_at));
}
