import "server-only";
import contract from "./lock-plan-sources.json" with { type: "json" };
import { executeNativeRun, nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import type { SqlDatabase, SqlResult, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";

/**
 * Strict owner bridge for the native lock-plan registry.
 *
 * The allow-listed kind selects one fixed `LOCK TABLE` or row-lock statement
 * from `lock-plan-sources.json` (also bound into Rust by
 * `native_lock_plan.rs`). The statement executes on the caller's already-open
 * unit, so the lock still covers the caller's transaction. This bridge accepts
 * no caller SQL and has no TypeScript fallback.
 */
const LOCKS = contract as Readonly<Record<string, string>>;

/** Resolve one allow-listed lock kind to its exact native contract statement. */
function lockPlanSql(kind: string): string {
  if (!Object.hasOwn(LOCKS, kind)) throw new Error("PLATFORM_LOCK_PLAN_INVALID");
  return LOCKS[kind]!;
}

function planned(kind: string, values: readonly unknown[]): Readonly<{ sql: string; values: readonly unknown[] }> {
  const sql = lockPlanSql(kind);
  if ((sql.match(/\?/g) ?? []).length !== values.length) throw new Error("PLATFORM_LOCK_PLAN_INVALID");
  return { sql, values };
}

/** Prepare one allow-listed lock for the caller's batch or open unit. */
export function nativePlatformLock(
  database: SqlDatabase,
  kind: string,
  values: readonly unknown[] = [],
): SqlStatement {
  return nativeStatement(database, planned(kind, values));
}

/** Execute one allow-listed lock on the caller's open unit. */
export async function runNativePlatformLock<T = Record<string, unknown>>(
  database: SqlDatabase,
  kind: string,
  values: readonly unknown[] = [],
): Promise<SqlResult<T>> {
  return executeNativeRun<T>(database, planned(kind, values));
}
