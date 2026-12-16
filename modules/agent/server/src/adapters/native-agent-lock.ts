import 'server-only';
import { createHash } from 'node:crypto';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { executeNativePlan } from '@erpx/platform-runtime-server/public/native-plan';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeOwnerWriteEndpoint } from './native-owner-write';

/**
 * Strict owner transport for the mounted native Agent `agent/lock-plan` route.
 *
 * The axum owner resolves a closed lock kind against its frozen registry and
 * returns one exact static statement. This descriptor plans lazily and runs the
 * returned statement on the caller's already-open unit, so caller batch order,
 * lock order and the surrounding serializable transaction are unchanged.
 * Missing configuration or any configured failure fails closed with no
 * TypeScript fallback.
 */
export const AGENT_LOCK_PRIVATE_SESSION = 'ag_lock_private_session';
export const AGENT_LOCK_APPROVED_ASSIGNMENT = 'ag_lock_approved_assignment';
export const AGENT_LOCK_ASSIGNED_POOL = 'ag_lock_assigned_pool';
export const AGENT_LOCK_GATEWAY_HOLDING = 'ag_lock_gateway_holding';
export const AGENT_LOCK_REQUEST_BUDGET = 'ag_lock_request_budget';
export const AGENT_LOCK_PROVIDER_SOURCES = 'ag_lock_provider_sources';

type LockContext = Readonly<{
  holdingId?: string;
  companyId?: string;
  db?: SqlDatabase;
  key?: string;
  now?: number;
}>;

const unavailable = (): never => {
  throw new ApiError(503, 'AGENT_NATIVE_LOCK_UNAVAILABLE', 'The native Agent lock service is unavailable.');
};
const invalidResponse = (): never => {
  throw new ApiError(503, 'AGENT_NATIVE_LOCK_RESPONSE_INVALID', 'The native Agent lock returned an invalid plan.');
};
const record = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);

/** Owner-planned caller-unit lock descriptor. Plans on execution so callers can
 * keep synchronous effect arrays and batch the returned statement in order.
 * Caller-unit flushes supply `{holdingId, companyId, db, key, now}` through
 * withContext (spread-merged); the lock executes on `context.db` when
 * supplied, else the creation db, exactly as before. */
export function nativeAgentLock(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): SqlStatement {
  if (!/^ag_lock_[a-z0-9_]{1,100}$/.test(kind)) return unavailable();
  const bound = [...values];
  let context: LockContext | undefined;
  const load = async (): Promise<SqlResult<Record<string, unknown>>> => {
    let config;
    try {
      config = nativeOwnerWriteEndpoint();
    } catch {
      return unavailable();
    }
    const key = 'agent-lock-' + createHash('sha256')
      .update(kind).update('\u0000').update(JSON.stringify(bound))
      .digest('hex').slice(0, 32);
    const url = new URL(
      `/api/v1/holdings/${encodeURIComponent(config.holdingSlug)}/agent/lock-plan`,
      config.privateBaseUrl,
    );
    let response: Response;
    try {
      // nativeRequest carries the exact Holding Host (global fetch forbids
      // overriding Host) and applies the configured timeout; fail closed.
      response = await nativeRequest(url, {
        method: 'POST',
        headers: {
          host: new URL(config.origin).host,
          origin: config.origin,
          'content-type': 'application/json',
          accept: 'application/json',
          'cache-control': 'no-cache',
          'idempotency-key': key,
        },
        body: JSON.stringify({ kind, values: bound }),
      }, config.timeoutMs);
    } catch {
      return unavailable();
    }
    if (response.status !== 200) {
      const payload = await response.json().catch((): unknown => null);
      void response.body?.cancel().catch(() => undefined);
      const error = record(payload) && record(payload.error) ? payload.error : undefined;
      if (response.status >= 400 && response.status < 500) {
        throw new ApiError(
          response.status,
          typeof error?.code === 'string' ? error.code : 'AGENT_NATIVE_LOCK_FAILED',
          typeof error?.message === 'string' ? error.message : 'The native Agent lock was rejected.',
        );
      }
      return unavailable();
    }
    const payload = await response.json().catch((): unknown => null);
    const data = record(payload) && record(payload.data) ? payload.data : undefined;
    const statements = data?.statements;
    if (!data || data.kind !== kind || !Array.isArray(statements) || statements.length !== 1)
      return invalidResponse();
    const statement = statements[0];
    if (
      !record(statement) ||
      typeof statement.sql !== 'string' ||
      statement.sql.length === 0 ||
      statement.sql.length > 16 * 1024 ||
      !Array.isArray(statement.values) ||
      statement.values.length !== bound.length
    )
      return invalidResponse();
    const result = await executeNativePlan(context?.db ?? db, [
      { sql: statement.sql, values: statement.values },
    ]);
    return result[0] ?? { results: [], success: true, meta: { changes: 0, duration: 0 } };
  };
  const descriptor = {
    __nativeWrite: true as const,
    withContext(next: LockContext) {
      context = { ...context, ...next };
      return descriptor;
    },
    bind(...extra: unknown[]) {
      bound.push(...extra);
      return descriptor;
    },
    async run<T = Record<string, unknown>>() {
      return (await load()) as unknown as SqlResult<T>;
    },
    async first<T = Record<string, unknown>>(column?: string): Promise<T | null> {
      const row = (await load()).results[0] as Record<string, unknown> | undefined;
      if (!row) return null;
      return (column ? row[column] : row) as T;
    },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await load()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> {
      return (await load()).results as T[];
    },
  };
  return descriptor as unknown as SqlStatement;
}
