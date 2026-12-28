import "server-only";
import { headers } from "next/headers";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeRequest } from "@erpx/platform-runtime-server/public/native-http";
import { assertionPlan } from "@erpx/workflow-server/public/command-assertions";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase, SqlResult, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import type { TargetRow } from "@erpx/files-server/public/contracts/attachments-operational";

type Holding = Readonly<{
  origin: string;
  host: string;
  holdingId: string;
  holdingSlug: string;
}>;
type Config = Readonly<{ privateBaseUrl: string; timeoutMs: number; holdings: readonly Holding[] }>;
type Plan = Readonly<{
  sql: string;
  values: readonly unknown[];
  rows?: readonly Record<string, unknown>[];
  value?: boolean | null;
  affected?: number;
}>;
type GuardContext = Readonly<{ holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number }>;

const ENV = 'ERPX_NATIVE_PLANNING_LANE36_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);
const READS = new Set<string>([
  'attachments.planning-scenario-descriptor',
  'attachments.planning-scenario-operational',
]);

const fail = (
  code = 'NATIVE_PLANNING_LANE36_UNAVAILABLE',
  status = 503,
  message = 'The native Planning scoped read is unavailable.',
): never => {
  throw new ApiError(status, code, message);
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const text = (value: unknown, max = 4096): value is string =>
  typeof value === 'string' && [...value].length <= max;
const identifier = (value: unknown): value is string => text(value, 200) && [...value].length > 0;
const hostId = (value: unknown): value is string =>
  text(value, 512) && [...value].length > 0 && !/[\s/?#@]/.test(String(value));
const planValue = (value: unknown): boolean =>
  value === null
  || (typeof value === 'string' && [...value].length <= 4096)
  || (typeof value === 'number' && Number.isSafeInteger(value))
  || typeof value === 'boolean';
const closed = (): never => {
  throw new ApiError(422, 'PLANNING_READ_PLAN_INVALID', 'Review the Planning owner read plan.');
};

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

async function incomingHeaders(): Promise<Awaited<ReturnType<typeof headers>> | null> {
  try { return await headers(); } catch { return null; }
}

async function targetFor(config: Config): Promise<Holding> {
  const incoming = await incomingHeaders();
  const host = incoming?.get('host') ?? null;
  const target = host === null ? undefined : config.holdings.find(holding => holding.host === host);
  if (!target) return fail('WORK_CONTEXT_CHANGED', 409);
  return target;
}

async function plan(kind: string, values: readonly unknown[]): Promise<Plan> {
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

async function readFirst<T>(kind: string, values: readonly unknown[]): Promise<T | null> {
  if (!READS.has(kind)) return closed();
  const resolved = await plan(kind, values);
  if (!resolved.rows)
    throw new ApiError(502, 'NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 'The native Planning plan response was invalid.');
  return (resolved.rows as T[])[0] ?? null;
}

function guard(db: SqlDatabase, key: string, step: string, values: readonly unknown[]): SqlStatement {
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const resolved = await plan('attachments.planning-scenario-version-guard', values);
    const assertion = assertionPlan(context?.db ?? db, context?.key ?? key, step, resolved);
    if (!context) return assertion.run();
    return assertion.withContext({
      ...context,
      db: context.db ?? db,
      key: context.key ?? key,
      now: context.now ?? Date.now(),
    }).run();
  };
  const descriptor = {
    __nativeWrite: true,
    kind: 'attachments.planning-scenario-version-guard',
    values,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind() { return descriptor; },
    run() { return execute(); },
    async first<T>() { await execute(); return null as T | null; },
    async all<T>() {
      await execute();
      return { results: [] as T[], success: true, meta: { changes: 0, duration: 0 } } as SqlResult<T>;
    },
    async raw<T>() { return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

function write(values: readonly unknown[]): SqlStatement {
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const resolved = await plan('attachments.planning-scenario-version-step', values);
    if (resolved.affected === undefined)
      throw new ApiError(502, 'NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 'The native Planning plan response was invalid.');
    return { results: [], success: true, meta: { changes: resolved.affected, duration: 0 } };
  };
  const descriptor = {
    __nativeWrite: true,
    kind: 'attachments.planning-scenario-version-step',
    values,
    withContext(next: GuardContext) { context = { ...context, ...next }; return descriptor; },
    bind() { return descriptor; },
    run() { return execute(); },
    async first<T>() { await execute(); return null as T | null; },
    async all<T>() { return await execute() as SqlResult<T>; },
    async raw<T>() { await execute(); return [] as T[]; },
  };
  return descriptor as unknown as SqlStatement;
}

export function planningScenarioVersionGuard(db: SqlDatabase, commandId: string, targetType: string, targetId: string, actor: WorkContext, version: number, index: number): SqlStatement | null {
  if (targetType !== "planning_scenario") return null;
  return guard(db, commandId, `attachment-owner-${index}`, [targetId, actor.companyId, version]);
}

export function planningScenarioVersionStep(_db: SqlDatabase, targetType: string, targetId: string, expectedVersion: number, now: number, companyId: string): SqlStatement | null {
  if (targetType !== "planning_scenario") return null;
  return write([now, targetId, companyId, expectedVersion]);
}

export function planningScenarioDescriptor(_db: SqlDatabase, facts: { targetId: string; companyId: string; targetType: string }) {
  if (facts.targetType !== "planning_scenario") return Promise.resolve(null);
  return readFirst<{ company_id: string; branch_id: string | null; department_id: string | null; version: number }>("attachments.planning-scenario-descriptor", [facts.targetId, facts.companyId]);
}

export function planningScenarioOperational(_db: SqlDatabase, facts: { targetType: string; targetId: string; companyId: string }) {
  return facts.targetType === "planning_scenario"
    ? readFirst<TargetRow>("attachments.planning-scenario-operational", [facts.targetId, facts.companyId])
    : Promise.resolve(null);
}
