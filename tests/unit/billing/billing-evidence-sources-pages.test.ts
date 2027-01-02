// billrebase92 (billcombine84 rebased onto billapply83-final) focused regression (not run by the preparer): paging of
// billing_rd_evidence_sources_page under the unchanged 500-row executor
// guard, with before/after snapshot verification from
// billing_rd_evidence_sources_snapshot plus the accumulated-rows digest
// check that rejects a row read in an intermediate state even when the
// snapshot state is restored before the after snapshot (ABA). Fixture
// pattern mirrors billcandidate78 (mocked nativeRequest through the
// executed-result consumer in native-billing-owner-write.ts). Snapshot
// digests below are computed with the owner SQL formula (per-row md5 of
// the six columns joined by chr(31), concatenated in id order, md5 of the
// concatenation; empty set digest is ""), so a pass proves the TS loop
// recompute matches this JS fixture formula. TS-vs-Postgres equivalence
// is proven only by the E12 real-DB gate.
import { createHash } from "node:crypto";
import { afterEach, describe, expect, it, vi } from "vitest";

const nativeRequest = vi.hoisted(() => vi.fn());

vi.mock("next/headers", () => ({
  headers: async () => {
    throw new Error("no request context");
  },
}));

vi.mock("@erpx/platform-runtime-server/public/native-http", async (importActual) => {
  const actual = await importActual<typeof import("@erpx/platform-runtime-server/public/native-http")>();
  return { ...actual, nativeRequest };
});

import { billingEvidenceSources } from "@erpx/billing-server/adapters/billing-attachments";

type Row = {
  id: string;
  holding_id: string;
  object_key: string;
  size: number;
  sha256: string;
  source_state: string;
};

const row = (n: number): Row => ({
  id: `ev-${String(n).padStart(4, "0")}`,
  holding_id: "h001",
  object_key: `h001/ev-${String(n).padStart(4, "0")}`,
  size: 3,
  sha256: "hash",
  source_state: "available",
});
const dataset = (total: number): Row[] => Array.from({ length: total }, (_, i) => row(i));
const digestOf = (rows: Row[]): string =>
  rows.length
    ? createHash("md5")
        .update(
          rows
            .map((r) =>
              createHash("md5")
                .update([r.id, r.holding_id, r.object_key, String(r.size), r.sha256, r.source_state].join("\x1f"), "utf8")
                .digest("hex"),
            )
            .join(""),
          "utf8",
        )
        .digest("hex")
    : "";

type Fixture = {
  rows: Row[];
  beforeSnapshot?: { source_count: number; digest: string };
  afterSnapshot?: { source_count: number; digest: string };
  onPage?: (pageIndex: number, rows: Row[]) => void;
  pageOverride?: (pageIndex: number, afterId: string | null) => Row[] | undefined;
  snapshotOverride?: unknown;
  snapshotOverrideAfter?: unknown;
  throwOnPageIndex?: number;
};

function fixture(fx: Fixture) {
  nativeRequest.mockReset();
  let snapshotCalls = 0;
  let pageCalls = 0;
  nativeRequest.mockImplementation(async (_url: unknown, init: { body: string }) => {
    const body = JSON.parse(init.body) as { kind: string; values: unknown[] };
    let data: unknown;
    if (body.kind === "billing_rd_evidence_sources_snapshot") {
      snapshotCalls += 1;
      const snapRow =
        snapshotCalls === 1
          ? (fx.snapshotOverride ??
            fx.beforeSnapshot ?? { source_count: fx.rows.length, digest: digestOf(fx.rows) })
          : (fx.snapshotOverrideAfter ??
            fx.snapshotOverride ??
            fx.afterSnapshot ??
            fx.beforeSnapshot ?? { source_count: fx.rows.length, digest: digestOf(fx.rows) });
      data = { rows: [snapRow] };
    } else if (body.kind === "billing_rd_evidence_sources_page") {
      const afterId = body.values[0] as string | null;
      const pageIndex = pageCalls;
      pageCalls += 1;
      if (fx.throwOnPageIndex === pageIndex) throw new Error("socket reset");
      const override = fx.pageOverride?.(pageIndex, afterId);
      const page =
        override ??
        fx.rows.filter((r) => afterId === null || r.id > afterId).slice(0, 500);
      fx.onPage?.(pageIndex, fx.rows);
      data = { rows: page };
    } else {
      throw new Error(`unexpected kind ${body.kind}`);
    }
    return { status: 200, ok: true, json: async () => ({ data }) };
  });
  process.env.ERPX_NATIVE_BILLING_CONFIG = JSON.stringify({
    privateBaseUrl: "http://127.0.0.1:4310",
    timeoutMs: 5000,
    holdings: [
      { origin: "https://acme.example.com", holdingSlug: "acme", holdingId: "h001" },
    ],
  });
  process.env.ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET = "fixture-secret";
}

const kinds = () =>
  nativeRequest.mock.calls.map(
    (call) => (JSON.parse((call[1] as { body: string }).body) as { kind: string }).kind,
  );
const pageBinds = () =>
  nativeRequest.mock.calls
    .map((call) => JSON.parse((call[1] as { body: string }).body) as { kind: string; values: unknown[] })
    .filter((b) => b.kind === "billing_rd_evidence_sources_page")
    .map((b) => b.values[0]);

afterEach(() => {
  delete process.env.ERPX_NATIVE_BILLING_CONFIG;
  delete process.env.ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET;
});

describe("billingEvidenceSources paging (billcombine84)", () => {
  it("0 rows: one empty page between equal snapshots", async () => {
    fixture({ rows: [] });
    await expect(billingEvidenceSources()).resolves.toEqual([]);
    expect(kinds()).toEqual([
      "billing_rd_evidence_sources_snapshot",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_snapshot",
    ]);
    expect(pageBinds()).toEqual([null]);
  });

  it("500 rows: full page plus one empty page, cursor is the last id", async () => {
    fixture({ rows: dataset(500) });
    const rows = await billingEvidenceSources();
    expect(rows).toHaveLength(500);
    expect(rows[499].id).toBe("ev-0499");
    expect(pageBinds()).toEqual([null, "ev-0499"]);
    expect(kinds()).toHaveLength(4);
    expect(kinds()).not.toContain("reconciliation_run");
  });

  it("501 rows: pages of 500 and 1, no third page, no writes", async () => {
    fixture({ rows: dataset(501) });
    const rows = await billingEvidenceSources();
    expect(rows).toHaveLength(501);
    expect(rows[500].id).toBe("ev-0500");
    expect(pageBinds()).toEqual([null, "ev-0499"]);
    expect(kinds()).toEqual([
      "billing_rd_evidence_sources_snapshot",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_snapshot",
    ]);
    expect(nativeRequest).toHaveBeenCalledTimes(4);
  });

  it("1001 rows: three pages (500, 500, 1) under one snapshot pair", async () => {
    fixture({ rows: dataset(1001) });
    const rows = await billingEvidenceSources();
    expect(rows).toHaveLength(1001);
    expect(rows[1000].id).toBe("ev-1000");
    expect(pageBinds()).toEqual([null, "ev-0499", "ev-0999"]);
    expect(kinds()).toHaveLength(5);
    expect(kinds()).not.toContain("reconciliation_run");
  });

  it("concurrent update after paging (digest drift, same count) fails closed without retry", async () => {
    fixture({
      rows: dataset(501),
      afterSnapshot: { source_count: 501, digest: "b".repeat(32) },
    });
    await expect(billingEvidenceSources()).rejects.toMatchObject({
      status: 503,
      code: "NATIVE_BILLING_EVIDENCE_SNAPSHOT_CHANGED",
    });
    expect(kinds()).toEqual([
      "billing_rd_evidence_sources_snapshot",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_snapshot",
    ]);
  });

  it("concurrent insert behind the cursor (count drift) fails closed", async () => {
    const rows = dataset(3);
    fixture({
      rows,
      afterSnapshot: { source_count: 4, digest: digestOf(rows) },
    });
    await expect(billingEvidenceSources()).rejects.toMatchObject({
      status: 503,
      code: "NATIVE_BILLING_EVIDENCE_SNAPSHOT_CHANGED",
    });
  });

  it("changed state visible in the after snapshot (row read in its new state) fails closed", async () => {
    const rows = dataset(501);
    const changedRow = { ...rows[500], source_state: "scanning" };
    fixture({
      rows,
      afterSnapshot: { source_count: 501, digest: digestOf([...rows.slice(0, 500), changedRow]) },
      pageOverride: (pageIndex) => (pageIndex === 1 ? [changedRow] : undefined),
    });
    await expect(billingEvidenceSources()).rejects.toMatchObject({
      status: 503,
      code: "NATIVE_BILLING_EVIDENCE_SNAPSHOT_CHANGED",
    });
    expect(kinds()).toEqual([
      "billing_rd_evidence_sources_snapshot",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_snapshot",
    ]);
    expect(kinds()).not.toContain("reconciliation_run");
  });

  it("ABA: row read in an intermediate state, snapshot state restored before the after snapshot, still fails closed", async () => {
    const rows = dataset(501);
    const intermediateRow = { ...rows[500], source_state: "scanning" };
    fixture({
      rows,
      pageOverride: (pageIndex) => (pageIndex === 1 ? [intermediateRow] : undefined),
    });
    await expect(billingEvidenceSources()).rejects.toMatchObject({
      status: 503,
      code: "NATIVE_BILLING_EVIDENCE_SNAPSHOT_CHANGED",
    });
    expect(kinds()).toEqual([
      "billing_rd_evidence_sources_snapshot",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_snapshot",
    ]);
    expect(kinds()).not.toContain("reconciliation_run");
    expect(nativeRequest).toHaveBeenCalledTimes(4);
  });

  it("concurrent insert ahead of the cursor is rejected as soon as the count is exceeded", async () => {
    const rows = dataset(500);
    fixture({
      rows,
      onPage: (pageIndex) => {
        if (pageIndex === 0) rows.push(row(500));
      },
    });
    await expect(billingEvidenceSources()).rejects.toMatchObject({
      status: 503,
      code: "NATIVE_BILLING_EVIDENCE_SNAPSHOT_CHANGED",
    });
    expect(kinds()).toEqual([
      "billing_rd_evidence_sources_snapshot",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_page",
    ]);
  });

  it("insert ahead of an empty snapshot is rejected on the first page without an after snapshot", async () => {
    fixture({
      rows: [row(0)],
      beforeSnapshot: { source_count: 0, digest: "" },
    });
    await expect(billingEvidenceSources()).rejects.toMatchObject({
      status: 503,
      code: "NATIVE_BILLING_EVIDENCE_SNAPSHOT_CHANGED",
    });
    expect(kinds()).toEqual([
      "billing_rd_evidence_sources_snapshot",
      "billing_rd_evidence_sources_page",
    ]);
  });

  it("non-advancing cursor (duplicate page) fails closed instead of looping", async () => {
    const rows = dataset(501);
    fixture({
      rows,
      pageOverride: (pageIndex, afterId) =>
        pageIndex === 1
          ? rows.filter((r) => r.id > (afterId as string)).slice(0, 500).concat(rows[499])
          : undefined,
    });
    await expect(billingEvidenceSources()).rejects.toMatchObject({
      status: 503,
      code: "NATIVE_BILLING_RESPONSE_INVALID",
    });
  });

  it("transport throw on the second page fails closed with no retry and no write", async () => {
    fixture({ rows: dataset(501), throwOnPageIndex: 1 });
    await expect(billingEvidenceSources()).rejects.toMatchObject({
      status: 503,
      code: "NATIVE_BILLING_UNAVAILABLE",
    });
    expect(kinds()).toEqual([
      "billing_rd_evidence_sources_snapshot",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_page",
    ]);
    expect(nativeRequest).toHaveBeenCalledTimes(3);
    expect(kinds()).not.toContain("reconciliation_run");
  });

  it("malformed after snapshot only fails closed after paging", async () => {
    fixture({
      rows: dataset(3),
      snapshotOverrideAfter: { source_count: 3, digest: "zz" },
    });
    await expect(billingEvidenceSources()).rejects.toMatchObject({
      status: 503,
      code: "NATIVE_BILLING_RESPONSE_INVALID",
    });
    expect(kinds()).toEqual([
      "billing_rd_evidence_sources_snapshot",
      "billing_rd_evidence_sources_page",
      "billing_rd_evidence_sources_snapshot",
    ]);
  });

  it.each([
    ["negative count", { source_count: -1, digest: digestOf([row(0)]) }],
    ["fractional count", { source_count: 1.5, digest: digestOf([row(0)]) }],
    ["non-hex digest", { source_count: 0, digest: "zz" }],
    ["missing digest", { source_count: 0 }],
  ])("malformed snapshot row (%s) fails closed before paging", async (_label, snapshotOverride) => {
    fixture({ rows: [], snapshotOverride });
    await expect(billingEvidenceSources()).rejects.toMatchObject({
      status: 503,
      code: "NATIVE_BILLING_RESPONSE_INVALID",
    });
    expect(kinds()).toEqual(["billing_rd_evidence_sources_snapshot"]);
  });
});
