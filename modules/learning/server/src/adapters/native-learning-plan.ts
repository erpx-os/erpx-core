import 'server-only';
import { Agent, request as httpRequest } from 'node:http';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeStatement } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import contract from './learning-plan-sources.json' with { type: 'json' };
import artifact from "@erpx/platform-catalogue/release-artifact.json" with { type: 'json' };

/**
 * Learning native plan delegation.
 *
 * Async planning is owned by Rust: `planLearningKind` asks the owner
 * command-plan route (`learning_http.rs` `{kind, values}` branch) for the
 * allow-listed statement and this client executes nothing itself, so reads
 * observe uncommitted effects, guards keep the caller's assertion key/step,
 * and locks and writes keep the caller's order and scope on its open unit.
 * The route replies in the fam2 `{statements:[{sql, values}]}` shape; this
 * client mirrors `record-purchases.ts` (same deployment config, fail-closed
 * 503, strict reply checks) and accepts no SQL from a caller.
 *
 * The synchronous lock/guard/write builders below stay on the plain-kind
 * registry checks because their cross-owner consumers build caller-unit
 * statements synchronously and batch them (`instanceof`-checked) in this
 * slice. Scheduled kinds never take that path: they plan only through the
 * Rust scheduled planners, and the retired TypeScript segment validator is
 * gone. A plan miss at the route (422) surfaces here as the transport 503,
 * never as a fallback statement.
 */
export type LearningPlanValue = string | number | null;
const SOURCES: Readonly<Record<string, string>> = contract;
const MAX_SQL = 12_000;
const MAX_VALUE = 1_000_000;
const PREFIX = { read: 'learning_rd_', guard: 'learning_guard_', lock: 'learning_lock_', write: 'learning_wr_' } as const;

function invalid(kind: string): never {
  throw new ApiError(500, 'LEARNING_NATIVE_PLAN_INVALID', `The native Learning plan "${kind}" was invalid.`);
}

function planned(kind: string, values: readonly LearningPlanValue[], route: keyof typeof PREFIX): string {
  if (!kind.startsWith(PREFIX[route]) || !Object.hasOwn(SOURCES, kind)) invalid(kind);
  const sql = SOURCES[kind];
  if (typeof sql !== 'string' || !sql || [...sql].length > MAX_SQL || sql.includes(';')) invalid(kind);
  if ((sql.match(/\?/g) ?? []).length !== values.length) invalid(kind);
  for (const value of values) {
    if (value === null) continue;
    if (typeof value === 'string') {
      if ([...value].length > MAX_VALUE) invalid(kind);
    } else if (!Number.isSafeInteger(value) || value < 0) invalid(kind);
  }
  return sql;
}

/** Built rollout segment template: the release literal is stamped from
 * the same compiled artifact at plan time. */
const BUILT_SEGMENT_TEMPLATE: string = contract['learning_segment_people_evaluation_rollout_built'];

/** The built scheduled segment for the compiled artifact, or null while
 * the compiled release artifact is unbuilt. Callers only use it to pick
 * the built kind; the Rust planner constructs the executed segment. */
export function learningBuiltScheduledSegment(): string | null {
  if (artifact.softwareVersion === 'unbuilt') return null;
  return BUILT_SEGMENT_TEMPLATE.split('__LEARNING_RELEASE__').join(artifact.softwareVersion);
}

/** Plan one allow-listed caller-unit guard for the unchanged Workflow assertion
 * writer, which records the audit row and runs the condition on the caller's
 * open unit. Synchronous plain-kind builder (see header). */
export function nativeLearningGuard(
  kind: string,
  key: string,
  step: string,
  values: readonly LearningPlanValue[],
  db: SqlDatabase,
): SqlStatement {
  return assertionPlan(db, key, step, { sql: planned(kind, values, 'guard'), values });
}

/** Prepare one fixed caller-unit lock for the caller to batch or run, keeping
 * lock order, transaction scope and result shape caller-owned.
 * Synchronous plain-kind builder (see header). */
export function nativeLearningLock(
  kind: string,
  values: readonly LearningPlanValue[],
  db: SqlDatabase,
): SqlStatement {
  return nativeStatement(db, { sql: planned(kind, values, 'lock'), values });
}

/** Prepare one allow-listed fixed caller-unit version step for the caller to
 * batch or run on its open unit, keeping the retired statement's shape.
 * Synchronous plain-kind builder (see header). */
export function nativeLearningWrite(
  kind: string,
  values: readonly LearningPlanValue[],
  db: SqlDatabase,
): SqlStatement {
  return nativeStatement(db, { sql: planned(kind, values, 'write'), values });
}

const OWNER_CONFIG = 'ERPX_NATIVE_LEARNING_OWNER_READ_CONFIG';
const RESERVED_PORTS = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

type OwnerConfig = Readonly<{ base: string; host: string; holdingSlug: string; origin: string; timeoutMs: number }>;

const fail = (code: string, message: string): never => { throw new ApiError(503, code, message); };
const obj = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const txt = (value: unknown, max: number): value is string =>
  typeof value === 'string' && [...value].length <= max;

function ownerConfig(raw: string | undefined): OwnerConfig {
  if (!raw) return fail('LEARNING_OWNER_PLAN_UNAVAILABLE', 'The native Learning plan service is not configured.');
  let value: Record<string, unknown>;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!obj(parsed)) throw new Error('not an object');
    value = parsed;
  } catch {
    return fail('LEARNING_OWNER_PLAN_CONFIG_INVALID', 'The native Learning plan transport is misconfigured.');
  }
  if (
    !txt(value.privateBaseUrl, 512) || !txt(value.host, 512) || !txt(value.holdingSlug, 128) ||
    !/^[a-z0-9_-]{1,128}$/.test(value.holdingSlug) || !txt(value.origin, 512) ||
    typeof value.timeoutMs !== 'number' || !Number.isSafeInteger(value.timeoutMs) ||
    value.timeoutMs < 250 || value.timeoutMs > 30_000
  ) return fail('LEARNING_OWNER_PLAN_CONFIG_INVALID', 'The native Learning plan transport is misconfigured.');
  let base: URL, origin: URL;
  try { base = new URL(value.privateBaseUrl); origin = new URL(value.origin); } catch {
    return fail('LEARNING_OWNER_PLAN_CONFIG_INVALID', 'The native Learning plan transport is misconfigured.');
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' || !['127.0.0.1', '[::1]'].includes(base.hostname) || !base.port ||
    RESERVED_PORTS.has(port) || (port >= 3200 && port <= 3299) ||
    base.username || base.password || base.origin !== value.privateBaseUrl ||
    origin.protocol !== 'https:' || origin.origin !== value.origin || origin.host !== value.host ||
    origin.username || origin.password
  ) return fail('LEARNING_OWNER_PLAN_CONFIG_INVALID', 'The native Learning plan transport is misconfigured.');
  return { base: base.origin, host: origin.host, holdingSlug: value.holdingSlug, origin: origin.origin, timeoutMs: value.timeoutMs };
}

function post(url: URL, headers: Record<string, string>, body: string, timeoutMs: number): Promise<{ status: number; value: unknown }> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({ keepAlive: false, maxSockets: 1, maxTotalSockets: 1, proxyEnv: {} as import('node:http').ProxyEnv });
    const out = httpRequest(url, {
      method: 'POST', agent,
      headers: { ...headers, 'content-length': String(Buffer.byteLength(body)) },
      signal: AbortSignal.timeout(timeoutMs), maxHeaderSize: 8192,
    }, incoming => {
      const chunks: Buffer[] = [];
      incoming.on('data', chunk => chunks.push(Buffer.from(chunk as Buffer)));
      incoming.on('end', () => {
        agent.destroy();
        const payload = Buffer.concat(chunks).toString('utf8');
        let value: unknown = null;
        try { value = payload ? JSON.parse(payload) : null; } catch { value = null; }
        resolve({ status: incoming.statusCode ?? 502, value });
      });
      incoming.on('error', error => { agent.destroy(); reject(error); });
    });
    out.on('error', error => { agent.destroy(); reject(error); });
    out.end(body);
  });
}

const validReplyValue = (value: unknown): value is LearningPlanValue =>
  value === null ||
  (typeof value === 'string' && [...value].length <= MAX_VALUE) ||
  (typeof value === 'number' && Number.isSafeInteger(value) && value >= 0);

/** Plan one allow-listed kind through the owner route. The reply carries
 * the exact statement to execute on the caller's unit; scheduled kinds
 * (eng trailing segment, built artifact segment) are validated and
 * spliced Rust-side. Fail-closed 503 on any transport or reply fault. */
export async function planLearningKind(
  kind: string,
  values: readonly LearningPlanValue[],
): Promise<{ sql: string; values: readonly LearningPlanValue[] }> {
  const cfg = ownerConfig(process.env[OWNER_CONFIG]);
  let response: { status: number; value: unknown };
  try {
    response = await post(
      new URL(`/api/v1/holdings/${encodeURIComponent(cfg.holdingSlug)}/learning/command-plan`, cfg.base),
      { host: cfg.host, origin: cfg.origin, accept: 'application/json', 'content-type': 'application/json', 'cache-control': 'no-cache' },
      JSON.stringify({ kind, values }),
      cfg.timeoutMs,
    );
  } catch {
    return fail('LEARNING_OWNER_PLAN_UNAVAILABLE', 'The native Learning plan service is unavailable.');
  }
  if (response.status !== 200) return fail('LEARNING_OWNER_PLAN_UNAVAILABLE', 'The native Learning plan service is unavailable.');
  const value = response.value;
  if (!obj(value) || !obj(value.data) || !Array.isArray(value.data.statements) || value.data.statements.length !== 1)
    return fail('LEARNING_OWNER_PLAN_RESPONSE_INVALID', 'The native Learning plan reply was invalid.');
  const entry = value.data.statements[0] as Record<string, unknown>;
  if (!obj(entry) || typeof entry.sql !== 'string' || [...entry.sql].length === 0 || [...entry.sql].length > MAX_SQL ||
    !Array.isArray(entry.values) || entry.values.length !== (entry.sql.match(/\?/g) ?? []).length ||
    !entry.values.every(validReplyValue))
    return fail('LEARNING_OWNER_PLAN_RESPONSE_INVALID', 'The native Learning plan reply was invalid.');
  return { sql: entry.sql, values: entry.values as LearningPlanValue[] };
}
