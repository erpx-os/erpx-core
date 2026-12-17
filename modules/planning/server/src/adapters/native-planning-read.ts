import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativePlanningPlan } from './native-lane-36/client';

/** Closed caller-unit guard kinds owned by the native Planning read registry.
 * The mounted owner route returns the byte-exact registered predicate; this
 * transport never composes SQL. */

const READS = new Set<string>([
  'attachments.planning-scenario-descriptor',
  'attachments.planning-scenario-operational',
  'capacity.operations',
  'capacity.calendar',
  'capacity.allocated-minutes',
  'package.obligations',
  'attachments.planning-scenario-source-rows',
  'attachments.planning-recommendation-source-rows',
  'purchases.planning-scenario-rows',
  'purchases.planning-recommendation-rows',
  'purchases.planning-resource-rows',
  'executive-metrics.planning-shortage-scenarios.open.month',
  'executive-metrics.planning-shortage-scenarios.open.status',
  'executive-metrics.planning-shortage-scenarios.open.branch',
  'executive-metrics.proposed-planning-recommendations.open.month',
  'executive-metrics.proposed-planning-recommendations.open.status',
  'executive-metrics.proposed-planning-recommendations.open.branch',
  'executive-metrics.capacity-feasible-recommendations.open.month',
  'executive-metrics.capacity-feasible-recommendations.open.status',
  'executive-metrics.capacity-feasible-recommendations.open.branch',
  'executive-metrics.planning-shortage-scenarios.enforced.month',
  'executive-metrics.planning-shortage-scenarios.enforced.status',
  'executive-metrics.planning-shortage-scenarios.enforced.branch',
  'executive-metrics.proposed-planning-recommendations.enforced.month',
  'executive-metrics.proposed-planning-recommendations.enforced.status',
  'executive-metrics.proposed-planning-recommendations.enforced.branch',
  'executive-metrics.capacity-feasible-recommendations.enforced.month',
  'executive-metrics.capacity-feasible-recommendations.enforced.status',
  'executive-metrics.capacity-feasible-recommendations.enforced.branch',
]);

const WRITES = new Set<string>([
  'attachments.planning-scenario-version-step',
]);

const GUARDS = new Set<string>([
  'command-sources.guard-routing-resource',
  'command-sources.guard-comparison',
  'command-sources.guard-unreleased-scenario',
  'command-sources.guard-independent-recommendation',
  'command-sources.guard-capacity-reservation',
  'resources.guard-resource-version',
  'resources.guard-no-active-allocation',
  'resources.guard-active-resource-version',
  'resources.guard-allocated-resource-version',
  'resources.guard-allocated-calendar-version',
  'attachments.planning-scenario-version-guard',
]);

const closed = (kind: string): never => {
  throw new ApiError(422, 'PLANNING_READ_PLAN_INVALID', 'Review the Planning owner read plan.');
};

const executedRows = async <T>(kind: string, values: readonly unknown[]): Promise<T[]> => {
  const plan = await nativePlanningPlan(kind, values);
  if (!plan.rows)
    throw new ApiError(502, 'NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 'The native Planning plan response was invalid.');
  return plan.rows as T[];
};

/** Owner read returning all rows executed in Rust with the full payload. */
export async function nativePlanningReadAll<T>(
  kind: string,
  values: readonly unknown[],
  _db: SqlDatabase,
): Promise<T[]> {
  if (!READS.has(kind)) return closed(kind);
  return executedRows<T>(kind, values);
}

/** Owner read returning one row (retired `.first()` parity). */
export async function nativePlanningReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  _db: SqlDatabase,
): Promise<T | null> {
  if (!READS.has(kind)) return closed(kind);
  return (await executedRows<T>(kind, values))[0] ?? null;
}

type GuardContext = Readonly<{ holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number }>;

/** Plan one allow-listed Planning guard on the owner route and hand it to the
 * Workflow assertion writer on the caller's open unit. Planning stays deferred
 * until the descriptor runs, so retained synchronous guard lists keep shape;
 * no guard SQL is composed in TypeScript. Caller-unit flushes supply
 * `{holdingId, companyId, db, key, now}` through withContext; forward it
 * merged with the creation defaults to the Workflow assertion so it executes
 * on that unit. Without a caller context the inner descriptor is left
 * untouched, preserving the prior fallback exactly. */
export function nativePlanningGuard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
): SqlStatement {
  if (!GUARDS.has(kind)) return closed(kind);
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const plan = await nativePlanningPlan(kind, values);
    const guard = assertionPlan(context?.db ?? db, context?.key ?? key, step, plan);
    if (!context) return guard.run();
    return guard.withContext({
      ...context,
      db: context.db ?? db,
      key: context.key ?? key,
      now: context.now ?? Date.now(),
    }).run();
  };
  const descriptor = {
    __nativeWrite: true,
    kind,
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

/** Plan one allow-listed fixed version step executed in Rust with the full
 * payload. The descriptor is synchronous so retained effect arrays keep
 * their shape; the owner route executes the single UPDATE in its own unit
 * and this descriptor reports its affected count without re-executing. */
export function nativePlanningWrite(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): SqlStatement {
  if (!WRITES.has(kind)) return closed(kind);
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const plan = await nativePlanningPlan(kind, values);
    if (plan.affected === undefined)
      throw new ApiError(502, 'NATIVE_PLANNING_LANE36_RESPONSE_INVALID', 'The native Planning plan response was invalid.');
    return { results: [], success: true, meta: { changes: plan.affected, duration: 0 } };
  };
  const descriptor = {
    __nativeWrite: true,
    kind,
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
