import "server-only";
import contract from "./release-guard-plan-sources.json" with { type: "json" };
import { assertionPlan } from "@erpx/workflow-server/public/command-assertions";
import artifact from "@erpx/platform-catalogue/release-artifact.json";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

/**
 * Strict owner bridge for the native release guard-plan registry.
 *
 * The allow-listed kind selects one fixed guard condition from
 * `release-guard-plan-sources.json` (also bound into Rust by
 * `release_guard_plan.rs`). The condition is packaged through the unchanged
 * Workflow assertion writer, so the guard still records and executes on the
 * caller's already-open unit. The two PMS reviewers templates substitute
 * the compiled artifact literal exactly as the retired generator did, or
 * collapse to the `FALSE` unbuilt arm. This bridge accepts no caller SQL
 * and has no TypeScript fallback.
 */
const GUARDS = contract as Readonly<Record<string, string>>;
const REVIEWERS = new Set(["pl_guard_pms_feature_reviewers", "pl_guard_pms_legal_feature_reviewers"]);
const SOFTWARE_VERSION_TOKEN = "{softwareVersion}";

function planned(kind: string, values: readonly unknown[]): Readonly<{ sql: string; values: readonly unknown[] }> {
  if (!Object.hasOwn(GUARDS, kind)) throw new Error("PLATFORM_RELEASE_GUARD_PLAN_INVALID");
  let sql = GUARDS[kind]!;
  if ((sql.match(/\?/g) ?? []).length !== values.length) throw new Error("PLATFORM_RELEASE_GUARD_PLAN_INVALID");
  if (REVIEWERS.has(kind)) {
    if (artifact.softwareVersion === "unbuilt") return { sql: "FALSE", values };
    if (!sql.includes(SOFTWARE_VERSION_TOKEN)) throw new Error("PLATFORM_RELEASE_GUARD_PLAN_INVALID");
    sql = sql.split(SOFTWARE_VERSION_TOKEN).join(`'${artifact.softwareVersion.replaceAll("'", "''")}'`);
    if ((sql.match(/\?/g) ?? []).length !== values.length) throw new Error("PLATFORM_RELEASE_GUARD_PLAN_INVALID");
  }
  return { sql, values };
}

/** Package one allow-listed release guard as a caller-unit command assertion. */
export function nativeReleaseGuard(
  database: SqlDatabase,
  key: string,
  step: string,
  kind: string,
  values: readonly unknown[] = [],
) {
  return assertionPlan(database, key, step, planned(kind, values));
}
