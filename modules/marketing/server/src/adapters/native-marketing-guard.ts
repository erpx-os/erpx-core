import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { assertionPlan } from '@erpx/workflow-server/public/command-assertions';
import type { SqlDatabase, SqlResult, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeMarketingGuardPlan } from './native-marketing-read';

type GuardContext = Readonly<{
  holdingId?: string;
  db?: SqlDatabase;
  companyId?: string;
  userId?: string;
  assignmentId?: string;
  role?: string;
  key?: string;
  now?: number;
}>;

export type NativeMarketingGuard = SqlStatement & {
  readonly __nativeWrite: true;
  withContext(context: GuardContext): NativeMarketingGuard;
};

/**
 * One fixed owner-planned caller-unit assertion. The owner supplies the exact
 * boolean condition; the unchanged Workflow assertion writer records and
 * executes it on the caller's open unit. No caller SQL and no fallback.
 * Caller-unit flushes supply `{holdingId, companyId, db, key, now}` through
 * withContext (merged); the merged context is forwarded to the Workflow
 * assertion with creation defaults filled, exactly as this descriptor always
 * forwarded its creation defaults.
 */
export function nativeMarketingGuard(
  db: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[],
): NativeMarketingGuard {
  const bound = [...values];
  let context: GuardContext = {};
  const run = async (): Promise<SqlResult<Record<string, unknown>>> => {
    const plan = await nativeMarketingGuardPlan(kind, { companyId: context.companyId, userId: context.userId, assignmentId: context.assignmentId, role: context.role });
    if (plan.binds !== bound.length) {
      throw new ApiError(503, 'MARKETING_NATIVE_GUARD_INVALID', 'The native Marketing guard plan is invalid.');
    }
    const statement = assertionPlan(context.db ?? db, context.key ?? key, step, {
      sql: plan.condition,
      values: bound,
    });
    return statement.withContext({
      ...context,
      db: context.db ?? db,
      key: context.key ?? key,
      now: context.now ?? Date.now(),
    }).run();
  };
  const guard: NativeMarketingGuard = {
    __nativeWrite: true,
    withContext(next) { context = { ...context, ...next }; return guard; },
    bind(...extra) { bound.push(...extra); return guard; },
    async first<T = Record<string, unknown>>() { await run(); return null as T | null; },
    async all<T = Record<string, unknown>>() {
      const result = await run();
      return { results: result.results as T[], success: true, meta: result.meta };
    },
    async run<T = Record<string, unknown>>() { return await run() as SqlResult<T>; },
    async raw<T = unknown[]>() { await run(); return [] as T[]; },
  };
  return guard;
}
