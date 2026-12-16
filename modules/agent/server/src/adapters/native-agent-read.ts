import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativeAll, executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { planNativeAgentRead, NativeReadPlanError, type NativeAgentPlan } from './native-read-plan';
import { nativeOwnerWriteEndpoint, type OwnerWriteConfig } from './native-owner-write';

/**
 * Strict owner transport for the mounted native Agent `agent/read-plan` route.
 *
 * The axum owner resolves a closed read or guard kind against its frozen
 * registry and returns one exact static statement. This bridge emits no SQL,
 * accepts none from a caller, and runs the returned statement on the caller's
 * already-open unit so the read observes uncommitted effects in the caller's
 * serializable transaction. Missing configuration or any configured failure
 * fails closed with no TypeScript fallback.
 */

const unavailable = (): never => {
  throw new ApiError(503, 'AGENT_NATIVE_READ_UNAVAILABLE', 'The native Agent read service is unavailable.');
};
const invalidResponse = (): never => {
  throw new ApiError(503, 'AGENT_NATIVE_READ_RESPONSE_INVALID', 'The native Agent read returned an invalid plan.');
};

/** Plan one allow-listed owner statement. Only the kind and caller values cross
 * the wire; no caller SQL is accepted. Planning itself lives in the shared
 * canonical helper; this bridge only maps its failures onto ApiError. */
export async function nativeAgentReadPlan(
  kind: string,
  values: readonly unknown[] = [],
): Promise<NativeAgentPlan> {
  let config: OwnerWriteConfig;
  try {
    config = nativeOwnerWriteEndpoint();
  } catch {
    return unavailable();
  }
  try {
    return await planNativeAgentRead(config, kind, values);
  } catch (error) {
    if (error instanceof NativeReadPlanError && !error.invalid && error.status !== undefined
      && error.status >= 400 && error.status < 500) {
      throw new ApiError(
        error.status,
        error.code ?? 'AGENT_NATIVE_READ_FAILED',
        error.serverMessage ?? 'The native Agent read was rejected.',
      );
    }
    if (error instanceof NativeReadPlanError && error.invalid) return invalidResponse();
    return unavailable();
  }
}

/** Execute one owner-planned `all` read on the caller's open unit. */
export async function nativeAgentReadAll<T = Record<string, unknown>>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<SqlResult<T>> {
  const planned = await nativeAgentReadPlan(kind, values);
  return executeNativeAll<T>(db, planned);
}

/** Execute one owner-planned `first` read on the caller's open unit. */
export async function nativeAgentReadFirst<T = Record<string, unknown>>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
  column?: string,
): Promise<T | null> {
  const planned = await nativeAgentReadPlan(kind, values);
  return executeNativeFirst<T>(db, planned, column);
}

type GuardContext = Readonly<{
  holdingId?: string;
  companyId?: string;
  db?: SqlDatabase;
  key?: string;
  now?: number;
}>;

/**
 * One owner-planned caller-unit guard. Planning and the unchanged Workflow
 * assertion run at execution time on the caller's own unit, so no guard SQL is
 * composed in TypeScript and caller locks stay in place. Caller-unit flushes
 * supply `{holdingId, companyId, db, key, now}` through withContext
 * (spread-merged); forward it merged with the creation defaults so the
 * assertion executes on that unit. Without a caller context the creation
 * defaults are forwarded unchanged, as before — this descriptor's prior
 * fallback was forced forwarding (direct `run()` callers stay on the creation
 * unit), unlike the identity/operations untouched fallback.
 */
export function nativeAgentGuard(
  kind: string,
  key: string,
  step: string,
  values: readonly unknown[],
  db: SqlDatabase,
  companyId: string,
): SqlStatement {
  const bound = [...values];
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const planned = await nativeAgentReadPlan(kind, bound);
    const effect = assertionPlan(context?.db ?? db, context?.key ?? key, step, planned);
    return effect
      .withContext({
        ...context,
        db: context?.db ?? db,
        companyId: context?.companyId ?? companyId,
        key: context?.key ?? key,
        now: context?.now ?? Date.now(),
      })
      .run();
  };
  const descriptor = {
    __nativeWrite: true as const,
    withContext(next: GuardContext) {
      context = { ...context, ...next };
      return descriptor;
    },
    bind(...extra: unknown[]) {
      bound.push(...extra);
      return descriptor;
    },
    async run() {
      return execute();
    },
    async first<T = Record<string, unknown>>(): Promise<T | null> {
      await execute();
      return null;
    },
    async all<T = Record<string, unknown>>(): Promise<SqlResult<T>> {
      return (await execute()) as unknown as SqlResult<T>;
    },
    async raw<T = unknown[]>(): Promise<T[]> {
      return [] as T[];
    },
  };
  return descriptor as unknown as SqlStatement;
}
