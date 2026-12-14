import "server-only";
import contract from "./customer-authority-lock-plan-sources.json" with { type: "json" };
import { nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";

/**
 * Strict owner bridge for the native Customer Authority lock-plan registry.
 *
 * The allow-listed kind selects one fixed source lease from
 * `customer-authority-lock-plan-sources.json`, the sole lease-text
 * contract, also bound into Rust. The statement is prepared for the
 * caller's already-open unit, so the lease still covers the caller's
 * transaction. This bridge accepts no caller SQL and has no TypeScript
 * fallback.
 */
export const CA_LOCK_COMPANY_PACKAGE_GRANTS = "customer_authority_lock_company_package_grants";
export const CA_LOCK_PORTAL_SOURCES = "customer_authority_lock_portal_sources";
export const CA_LOCK_PORTAL_SUPPORT_SOURCES = "customer_authority_lock_portal_support_sources";
export const CA_LOCK_COMMAND_LEDGER = "customer_authority_lock_command_ledger";

const LOCKS = contract as Readonly<Record<string, string>>;

function planned(kind: string, values: readonly unknown[]): Readonly<{ sql: string; values: readonly unknown[] }> {
  if (!kind.startsWith("customer_authority_lock_") || !Object.hasOwn(LOCKS, kind)) throw new Error("CUSTOMER_AUTHORITY_LOCK_PLAN_INVALID");
  const sql = LOCKS[kind]!;
  if ((sql.match(/\?/g) ?? []).length !== values.length) throw new Error("CUSTOMER_AUTHORITY_LOCK_PLAN_INVALID");
  return { sql, values };
}

/** Prepare one allow-listed lock for the caller's batch or open unit. */
export function nativeCustomerAuthorityLock(
  database: SqlDatabase,
  kind: string,
  values: readonly unknown[] = [],
): SqlStatement {
  return nativeStatement(database, planned(kind, values));
}
