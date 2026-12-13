import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { executeNativeAll, executeNativeFirst, executeNativeRun } from '@erpx/platform-runtime-server/public/native-plan';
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
  'resources.guard-released-capacity',
  'resources.guard-allocated-resource-version',
  'resources.guard-allocated-calendar-version',
  'attachments.planning-scenario-version-guard',
]);

const closed = (kind: string): never => {
  throw new ApiError(422, 'PLANNING_READ_PLAN_INVALID', 'Review the Planning owner read plan.');
};

/** Planned owner read returning all rows, executed on the caller's unit. */
export async function nativePlanningReadAll<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T[]> {
  if (!READS.has(kind)) return closed(kind);
  return (await executeNativeAll<T>(db, await nativePlanningPlan(kind, values))).results;
}

/** Planned owner read returning one row (retired `.first()` parity). */
export async function nativePlanningReadFirst<T>(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): Promise<T | null> {
  if (!READS.has(kind)) return closed(kind);
  return executeNativeFirst<T>(db, await nativePlanningPlan(kind, values));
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

/** Plan one allow-listed fixed version step and execute it on the caller's
 * open unit. The descriptor is synchronous so retained effect arrays keep
 * their shape; SQL still comes only from the owner plan route. Caller-unit
 * flushes supply their context through withContext (spread-merged); the step
 * executes on `context.db` when supplied, else the creation db. */
export function nativePlanningWrite(
  kind: string,
  values: readonly unknown[],
  db: SqlDatabase,
): SqlStatement {
  if (!WRITES.has(kind)) return closed(kind);
  let context: GuardContext | undefined;
  const execute = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const plan = await nativePlanningPlan(kind, values);
    return executeNativeRun(context?.db ?? db, plan);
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
