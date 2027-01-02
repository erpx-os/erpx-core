import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { createCapacityPlanner } from "@erpx/planning-server/application/capacity";
type CapacityRepository = Parameters<typeof createCapacityPlanner>[0]["repository"];
import type { CapacityOperation } from "@erpx/planning-server/domain/capacity";

const operation = (overrides: Partial<CapacityOperation> = {}): CapacityOperation => ({ id: "cut", name: "Cut", resource_id: "machine", status: "active", branch_id: "branch", setup_minutes: 15, run_minutes_per_batch: 100, work_weekdays_json: "[1,2,3,4,5]", daily_minutes: 120, resource_version: 7, ...overrides });
const input = { specificationId: "spec", branchId: "branch", factor: 1.5, startDate: "2026-10-02", dueDate: "2026-10-04" };
function planner(operations: CapacityOperation[], overrides: Partial<CapacityRepository> = {}) {
  const repository: CapacityRepository = { operations: async () => operations, calendar: async () => null, allocatedMinutes: async () => 0, ...overrides };
  return createCapacityPlanner({ repository, error: (_status, code) => new Error(code) });
}
it("honors existing allocations, skips ordinary weekends, and measures capacity before the due date", async () => {
  const result = await planner([operation()], { allocatedMinutes: async (_resource, date) => date === "2026-10-02" ? 20 : 0 })("company", input);
  expect(result).toMatchObject({ requiredMinutes: 165, feasibleDate: "2026-10-05", capacityMinutes: 100 });
  expect(result?.allocations).toEqual([
    { resourceId: "machine", workDate: "2026-10-02", minutes: 100, resourceVersion: 7, calendarVersion: 0, availableMinutes: 120 },
    { resourceId: "machine", workDate: "2026-10-05", minutes: 65, resourceVersion: 7, calendarVersion: 0, availableMinutes: 120 },
  ]);
});
it("uses reviewed calendar overrides and consolidates resources reused by consecutive operations", async () => {
  const result = await planner([operation({ setup_minutes: 0, run_minutes_per_batch: 20 }), operation({ id: "finish", setup_minutes: 0, run_minutes_per_batch: 30 })], {
    calendar: async () => ({ available_minutes: 100, version: 4 }),
  })("company", { ...input, factor: 1, startDate: "2026-10-03" });
  expect(result?.allocations).toEqual([{ resourceId: "machine", workDate: "2026-10-03", minutes: 50, resourceVersion: 7, calendarVersion: 4, availableMinutes: 100 }]);
});
it("rejects stale resource eligibility and unavailable capacity; an unconfigured routing returns null", async () => {
  await expect(planner([operation({ status: "archived" })])("company", input)).rejects.toThrow("PLANNING_RESOURCE_CHANGED");
  await expect(planner([operation({ branch_id: "foreign" })])("company", input)).rejects.toThrow("PLANNING_RESOURCE_CHANGED");
  await expect(planner([operation({ daily_minutes: 0 })])("company", input)).rejects.toThrow("PLANNING_CAPACITY_UNAVAILABLE");
  await expect(planner([])("company", input)).resolves.toBeNull();
});

describe("planning metric native registry cutover", () => {
  const source = (path: string) => resolve(process.cwd(), path);
  it("dispatches the census kinds with the exact enforced-mode gate and no TS SQL", async () => {
    const text = readFileSync(source("platform/runtime/server/src/adapters/executive/metrics.ts"), "utf8");
    expect(text).toContain("readPlanningExecutiveMetricProjection");
    expect(text).not.toContain("@erpx/planning-server/public/executive-metric-projections");
    expect(text.match(/\.prepare\(/g) ?? []).toHaveLength(0);
    expect(text).not.toContain("planningBranchDisplayLabelSql");
    expect(text).not.toContain("metricLabelCountProjection");
    expect(text).toContain("execMetricKind(id, breakdown, enforced)");
    expect(text).toContain('await manufacturingPackageEnforcementMode() === "enforced"');
    expect(text).toContain("[...(enforced ? [a.departmentId, a.assignmentId, a.userId, a.role] : []), a.companyId, a.branchId, a.branchId, f.from, f.to]");
    expect(text.match(/await requireManufacturingPurchasedRead/g) ?? []).toHaveLength(2);
    expect(text).not.toContain("manufacturingMetricSource");
    expect(text.match(/SELECT/g) ?? []).toHaveLength(0);
    expect(text).toContain("/planning/lane-36/executive-metric");
    expect(text).toContain("ERPX_NATIVE_PLANNING_LANE36_CONFIG");
    expect(text).not.toContain("nativePlanningPlan(kind, values)");
    for (const kind of [
      "executive-metrics.planning-shortage-scenarios.open.month", "executive-metrics.planning-shortage-scenarios.open.status", "executive-metrics.planning-shortage-scenarios.open.branch",
      "executive-metrics.proposed-planning-recommendations.open.month", "executive-metrics.proposed-planning-recommendations.open.status", "executive-metrics.proposed-planning-recommendations.open.branch",
      "executive-metrics.capacity-feasible-recommendations.open.month", "executive-metrics.capacity-feasible-recommendations.open.status", "executive-metrics.capacity-feasible-recommendations.open.branch",
      "executive-metrics.planning-shortage-scenarios.enforced.month", "executive-metrics.planning-shortage-scenarios.enforced.status", "executive-metrics.planning-shortage-scenarios.enforced.branch",
      "executive-metrics.proposed-planning-recommendations.enforced.month", "executive-metrics.proposed-planning-recommendations.enforced.status", "executive-metrics.proposed-planning-recommendations.enforced.branch",
      "executive-metrics.capacity-feasible-recommendations.enforced.month", "executive-metrics.capacity-feasible-recommendations.enforced.status", "executive-metrics.capacity-feasible-recommendations.enforced.branch",
    ]) expect(text).toContain(kind);
  });
  it("registers the branch label in exactly the six branch variants of the Rust tail registry", () => {
    const registry = readFileSync(source("modules/planning/server/src/public/read_source.rs"), "utf8");
    expect(registry.match(/executive-metrics\./g) ?? []).toHaveLength(18);
    expect(registry.match(/SELECT n\.display_name FROM/g) ?? []).toHaveLength(6);
    expect(registry).toContain("assert_eq!(TAIL_PLANS.len(), 30);");
  });
});
