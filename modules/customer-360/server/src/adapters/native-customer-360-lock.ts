import "server-only";
import contract from "./customer-360-lock-plan-sources.json" with { type: "json" };
import { nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";

/**
 * Strict synchronous bridge for the native Customer 360 lock-plan registry.
 *
 * The allow-listed kind selects one fixed source lease from
 * `customer-360-lock-plan-sources.json` (also bound into Rust by
 * `native_360_read_sql.rs`). The statement is prepared for the caller's
 * already-open unit, so the lease still covers the caller's transaction. This
 * bridge accepts no caller SQL and has no TypeScript fallback.
 */
export const LK_PORTAL_ACTIONS_SOURCE = "c360_lk_portal_actions_source";

const LOCKS = contract as Readonly<Record<string, string>>;

function planned(
  kind: string,
  values: readonly unknown[],
): Readonly<{ sql: string; values: readonly unknown[] }> {
  if (!Object.hasOwn(LOCKS, kind)) throw new Error("CUSTOMER_360_LOCK_PLAN_INVALID");
  const sql = LOCKS[kind]!;
  if ((sql.match(/\?/g) ?? []).length !== values.length)
    throw new Error("CUSTOMER_360_LOCK_PLAN_INVALID");
  return { sql, values };
}

/** Prepare one allow-listed lock for the caller's batch or open unit. */
export function nativeC360SyncLock(
  database: SqlDatabase,
  kind: string,
  values: readonly unknown[] = [],
): SqlStatement {
  return nativeStatement(database, planned(kind, values));
}
