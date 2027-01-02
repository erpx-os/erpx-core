import "server-only";
import contract from "./release-guard-plan-sources.json" with { type: "json" };
import { assertionPlan } from "@erpx/workflow-server/public/command-assertions";
import artifact from "@erpx/platform-catalogue/release-artifact.json";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

const GUARDS = contract as Readonly<Record<string, string>>;
const REVIEWERS = new Set(["pl_guard_pms_feature_reviewers", "pl_guard_pms_legal_feature_reviewers"]);

function planned(kind: string, values: readonly unknown[]): Readonly<{ sql: string; values: readonly unknown[]; identifier: string }> {
  if (!Object.hasOwn(GUARDS, kind)) throw new Error("PLATFORM_RELEASE_GUARD_PLAN_INVALID");
  const sql = GUARDS[kind]!;
  if (REVIEWERS.has(kind)) {
    if (values.length !== 1) throw new Error("PLATFORM_RELEASE_GUARD_PLAN_INVALID");
    const base = `platform.${kind.slice("pl_guard_".length)}`;
    if (artifact.softwareVersion === "unbuilt") return { sql: "FALSE", values: [], identifier: `${base}.unbuilt` };
    if ((sql.match(/\?/g) ?? []).length !== 2) throw new Error("PLATFORM_RELEASE_GUARD_PLAN_INVALID");
    return { sql, values: [values[0], artifact.softwareVersion], identifier: base };
  }
  if ((sql.match(/\?/g) ?? []).length !== values.length) throw new Error("PLATFORM_RELEASE_GUARD_PLAN_INVALID");
  return { sql, values, identifier: `platform.${kind}` };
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
