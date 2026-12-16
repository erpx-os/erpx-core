import { describe, expect, test, vi } from "vitest";

const m = vi.hoisted(() => ({ native: vi.fn(), sources: vi.fn() }));
vi.mock("server-only", () => ({}));
vi.mock("../../../modules/ecommerce/server/src/adapters/native-exec-metric/client", () => ({
  nativeExecutiveMetric: (...args: unknown[]) => m.native(...args),
}));
vi.mock("@erpx/platform-runtime-server/public/executive/native-reads", () => ({
  nativeMetricSources: (...args: unknown[]) => m.sources(...args),
}));

import { specs } from "@erpx/platform-runtime-server/public/executive/metric-projection-contract";
import { readExecutiveMetricProjection } from "../../../modules/ecommerce/server/src/adapters/executive-metric-projections";

const RAW = [{ label: "open", value: "3" }];
const VALUES = ["co-1", null, null, null, null] as const;
const ACTOR = {
  companyId: "co-1",
  branchId: null,
  departmentId: null,
  holdingId: "h1",
  holdingSlug: "acme",
} as any;
const FILTERS = { from: "2026-01-01", to: "2026-01-31", currency: "THB" } as any;
const ID = "open-ecommerce-carts" as any;

describe("Ecommerce executive metric consumer delegates to the native port", () => {
  test("forwards scope, metric and filters; issues no owner SQL before the source drill-down", async () => {
    m.native.mockResolvedValue({ raw: RAW, values: [...VALUES] });
    m.sources.mockResolvedValue({ row: {}, rows: [], page: 1, hasNext: false });
    const db = { prepare: vi.fn() } as any;
    const snapshot = await readExecutiveMetricProjection(db, ACTOR, ID, FILTERS, "status" as any);

    expect(m.native).toHaveBeenCalledWith(
      {
        companyId: "co-1",
        branchId: null,
        departmentId: null,
        metric: ID,
        breakdown: "status",
        from: "2026-01-01",
        to: "2026-01-31",
      },
      ACTOR,
    );
    expect(db.prepare).not.toHaveBeenCalled();
    expect(snapshot.raw).toBe(RAW);
    expect(snapshot.referenceAtOverride).toBe(null);
    expect(await snapshot.watermarks()).toEqual([]);

    const group = { label: "open", page: 1 } as any;
    await snapshot.source(group, "3");
    expect(m.sources).toHaveBeenCalledWith(
      ACTOR,
      {
        metric: ID,
        owner: "ecommerce",
        kind: ID,
        values: [...VALUES],
        selection: group,
        raw: RAW,
        description: `${specs["open-ecommerce-carts"].dateBasis} · 2026-01-01 to 2026-01-31 · THB`,
        reported: "3",
        breakdown: "status",
      },
    );
  });
});
