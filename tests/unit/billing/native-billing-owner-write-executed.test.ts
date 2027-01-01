// billrebase92 (billcombine84 rebased onto billapply83-final; E5 over
// billcandidate78): Rust executes, TS consumes {rows}/{affected} once for
// exactly the 8 executed kinds (the old evidence-sources kind swapped for
// its page/snapshot pair). No client, no retry, no statement fallback;
// each page is capped at 500 rows by SQL.
import { afterEach, describe, expect, it, vi } from "vitest";
import type { QueryResult } from "pg";

const nativeRequest = vi.hoisted(() => vi.fn());
const incomingHeaders = vi.hoisted(() =>
  vi.fn(async (): Promise<Headers> => {
    throw new Error("no request context");
  }),
);

vi.mock("next/headers", () => ({ headers: incomingHeaders }));

vi.mock("@erpx/platform-runtime-server/public/native-http", async (importActual) => {
  const actual = await importActual<typeof import("@erpx/platform-runtime-server/public/native-http")>();
  return { ...actual, nativeRequest };
});

import {
  nativeBillingOwnerExecutedQuery,
  nativeBillingOwnerQuery,
} from "@erpx/billing-server/adapters/native-billing-owner-write";

const reply = (data: unknown, status = 200) => ({
  status,
  ok: status >= 200 && status < 300,
  json: async () => ({ data }),
});

function fixture(data: unknown, status = 200) {
  nativeRequest.mockReset();
  nativeRequest.mockResolvedValue(reply(data, status));
  incomingHeaders.mockReset();
  incomingHeaders.mockRejectedValue(new Error("no request context"));
  process.env.ERPX_NATIVE_BILLING_CONFIG = JSON.stringify({
    privateBaseUrl: "http://127.0.0.1:4310",
    timeoutMs: 5000,
    holdings: [
      { origin: "https://acme.example.com", holdingSlug: "acme", holdingId: "h001" },
    ],
  });
  process.env.ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET = "fixture-secret";
}

function sentHeaders(): Record<string, string> {
  const [, init] = nativeRequest.mock.calls[0] as unknown[];
  return (init as { headers: Record<string, string> }).headers;
}

afterEach(() => {
  delete process.env.ERPX_NATIVE_BILLING_CONFIG;
  delete process.env.ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET;
});

describe("nativeBillingOwnerExecutedQuery (R1 evidence kinds)", () => {
  it("fixture config parses under nativeConfiguration({companyRequired:false, strictId:true}) and reaches HTTP once", async () => {
    fixture({ rows: [] });
    await expect(nativeBillingOwnerExecutedQuery("billing_rd_evidence_stored_totals", [])).resolves.toMatchObject({ rows: [], rowCount: 0 });
    expect(nativeRequest).toHaveBeenCalledTimes(1);
  });

  it("consumes executed rows for billing_rd_evidence_stored_totals with one POST, system proof, no cookie", async () => {
    const rows = [
      { id: "source-1", holding_id: "h001", object_key: "original", size: "3", sha256: "hash", source_state: "stored" },
    ];
    fixture({ rows });
    const result = await nativeBillingOwnerExecutedQuery("billing_rd_evidence_stored_totals", []);
    expect(result.rows).toEqual(rows);
    expect(result.rowCount).toBe(1);
    expect(nativeRequest).toHaveBeenCalledTimes(1);
    const [, init] = nativeRequest.mock.calls[0] as unknown[];
    expect(JSON.parse((init as { body: string }).body)).toMatchObject({
      kind: "billing_rd_evidence_stored_totals",
      values: [],
    });
    expect(sentHeaders()["x-erpx-owner-write-system"]).toBe("fixture-secret");
    expect(sentHeaders().cookie).toBeUndefined();
  });

  it("preserves the cookie branch: forwards cookie and context headers, never the system proof", async () => {
    fixture({ rows: [] });
    incomingHeaders.mockResolvedValue(new Headers({
      cookie: "sid=abc",
      "x-erpx-context-company": "company-1",
      "x-erpx-context-revision": "7",
      "x-erpx-platform-assignment": "assign-1",
    }));
    await nativeBillingOwnerExecutedQuery("billing_rd_evidence_stored_totals", []);
    expect(nativeRequest).toHaveBeenCalledTimes(1);
    expect(sentHeaders().cookie).toBe("sid=abc");
    expect(sentHeaders()["x-erpx-context-company"]).toBe("company-1");
    expect(sentHeaders()["x-erpx-context-revision"]).toBe("7");
    expect(sentHeaders()["x-erpx-platform-assignment"]).toBe("assign-1");
    expect(sentHeaders()["x-erpx-owner-write-system"]).toBeUndefined();
  });

  it.each([
    "billing_rd_evidence_readiness_counts",
    "billing_rd_evidence_latest_final_reconciliation",
    "billing_rd_evidence_source_ledger",
    "billing_rd_evidence_stored_totals",
    "billing_rd_evidence_pending_scans",
    "billing_rd_evidence_sources_page",
    "billing_rd_evidence_sources_snapshot",
  ])("consumes rows for R1 read kind %s with exactly one POST", async (kind) => {
    fixture({ rows: [{ id: "row-1" }] });
    const result = await nativeBillingOwnerExecutedQuery(kind, kind.endsWith("source_ledger") ? ["e1", "h001", "k1"] : kind.endsWith("sources_page") ? [null] : []);
    expect(result.rows).toEqual([{ id: "row-1" }]);
    expect(result.rowCount).toBe(1);
    expect(nativeRequest).toHaveBeenCalledTimes(1);
  });

  it("consumes affected=1 for the single reconciliation_run INSERT without re-executing", async () => {
    fixture({ affected: 1 });
    const result = await nativeBillingOwnerExecutedQuery("reconciliation_run", [
      "billing-reconciliation-fixture", "final", true, true, "fixture-engine", 1, true, "{}", 123,
    ]);
    expect(result.rows).toEqual([]);
    expect(result.rowCount).toBe(1);
    expect(nativeRequest).toHaveBeenCalledTimes(1);
    const [, init] = nativeRequest.mock.calls[0] as unknown[];
    expect(JSON.parse((init as { body: string }).body)).toMatchObject({ kind: "reconciliation_run" });
  });

  it("refuses every non-R1 kind before any HTTP call (strict 8-kind allowlist, B1)", async () => {
    fixture({ rows: [] });
    for (const kind of [
      "billing_rd_tx_begin",
      "billing_rd_tx_commit",
      "billing_rd_tx_rollback",
      "billing_rd_target_snapshot_lock",
      "billing_rd_active_enrollment_lock",
      "billing_rd_locked_account",
      "billing_rd_advisory_xact_lock",
      "billing_rd_advisory_unlock",
      "billing_rd_advisory_try_lock",
      "enroll",
      "billing_rd_account_holdings",
      "create_billing_period",
      "unknown_kind",
      "billing_rd_evidence_sources",
    ]) {
      await expect(nativeBillingOwnerExecutedQuery(kind, [])).rejects.toMatchObject({
        status: 503,
        code: "NATIVE_BILLING_RESPONSE_INVALID",
      });
    }
    expect(nativeRequest).not.toHaveBeenCalled();
  });

  it("passes exactly 500 rows and empty rows (latest-final with no run)", async () => {
    fixture({ rows: Array.from({ length: 500 }, (_, i) => ({ id: `source-${i}` })) });
    const full = await nativeBillingOwnerExecutedQuery("billing_rd_evidence_stored_totals", []);
    expect(full.rows).toHaveLength(500);
    expect(full.rowCount).toBe(500);
    expect(nativeRequest).toHaveBeenCalledTimes(1);
    fixture({ rows: [] });
    const empty = await nativeBillingOwnerExecutedQuery("billing_rd_evidence_latest_final_reconciliation", []);
    expect(empty.rows).toEqual([]);
    expect(empty.rowCount).toBe(0);
    expect(nativeRequest).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["statement payload", { sql: "SELECT 1", values: [] }],
    ["mixed rows and affected", { rows: [], affected: 1 }],
    ["neither rows nor affected", { ok: true }],
    ["rows not an array", { rows: {} }],
    ["rows over the 500 cap", { rows: Array.from({ length: 501 }, () => ({})) }],
    ["negative affected", { affected: -1 }],
    ["fractional affected", { affected: 1.5 }],
  ])("rejects malformed executed payload (%s) fail-closed", async (_label, data) => {
    fixture(data);
    await expect(
      nativeBillingOwnerExecutedQuery("billing_rd_evidence_stored_totals", []),
    ).rejects.toMatchObject({ status: 503, code: "NATIVE_BILLING_RESPONSE_INVALID" });
    expect(nativeRequest).toHaveBeenCalledTimes(1);
  });

  it("forwards Rust execute failures without fallback execution", async () => {
    nativeRequest.mockReset();
    nativeRequest.mockResolvedValue({
      status: 503,
      ok: false,
      json: async () => ({
        error: { code: "BILLING_OWNER_WRITE_EXECUTE_UNAVAILABLE", message: "unavailable" },
      }),
    });
    process.env.ERPX_NATIVE_BILLING_CONFIG = JSON.stringify({
      privateBaseUrl: "http://127.0.0.1:4310",
      timeoutMs: 5000,
      holdings: [{ origin: "https://acme.example.com", holdingSlug: "acme", holdingId: "h001" }],
    });
    process.env.ERPX_BILLING_OWNER_WRITE_SYSTEM_SECRET = "fixture-secret";
    await expect(
      nativeBillingOwnerExecutedQuery("billing_rd_evidence_stored_totals", []),
    ).rejects.toMatchObject({ status: 503, code: "BILLING_OWNER_WRITE_EXECUTE_UNAVAILABLE" });
    expect(nativeRequest).toHaveBeenCalledTimes(1);
  });

  it("transport throw on the INSERT fails closed after exactly one call, never duplicated", async () => {
    fixture({ affected: 1 });
    nativeRequest.mockReset();
    nativeRequest.mockRejectedValue(new Error("socket reset"));
    await expect(
      nativeBillingOwnerExecutedQuery("reconciliation_run", ["id", "final", true, true, "e", 1, true, "{}", 1]),
    ).rejects.toMatchObject({ status: 503, code: "NATIVE_BILLING_UNAVAILABLE" });
    expect(nativeRequest).toHaveBeenCalledTimes(1);
  });

  it("3xx redirect reply fails closed as unavailable after exactly one call", async () => {
    fixture({ rows: [] }, 302);
    await expect(
      nativeBillingOwnerExecutedQuery("billing_rd_evidence_stored_totals", []),
    ).rejects.toMatchObject({ status: 503, code: "NATIVE_BILLING_UNAVAILABLE" });
    expect(nativeRequest).toHaveBeenCalledTimes(1);
  });

  it("takes no client or transaction handle and never re-executes a statement payload", async () => {
    expect(nativeBillingOwnerExecutedQuery.length).toBe(2);
    fixture({ sql: "INSERT INTO billing_evidence_reconciliation_runs VALUES(1)", values: [] });
    await expect(
      nativeBillingOwnerExecutedQuery("reconciliation_run", ["id", "final", true, true, "e", 1, true, "{}", 1]),
    ).rejects.toMatchObject({ status: 503, code: "NATIVE_BILLING_RESPONSE_INVALID" });
    expect(nativeRequest).toHaveBeenCalledTimes(1);
  });
});

describe("statement mode is unchanged (caller transaction isolation)", () => {
  it("nativeBillingOwnerQuery executes the owner statement once through the caller client", async () => {
    fixture({ sql: "SELECT $1 AS id", values: ["source-1"] });
    const client = { query: vi.fn(async (_sql: string, _values: readonly unknown[]): Promise<QueryResult> => ({ command: "SELECT", rowCount: 1, oid: 0, fields: [], rows: [{ id: "source-1" }] })) };
    const result = await nativeBillingOwnerQuery(client, "billing_rd_evidence_sources", []);
    expect(result.rows).toEqual([{ id: "source-1" }]);
    expect(client.query).toHaveBeenCalledTimes(1);
    expect(client.query).toHaveBeenCalledWith("SELECT $1 AS id", ["source-1"]);
  });

  it("nativeBillingOwnerQuery still rejects executed {rows} replies and never touches the client", async () => {
    fixture({ rows: [{ id: "source-1" }] });
    const client = { query: vi.fn(async (_sql: string, _values: readonly unknown[]): Promise<QueryResult> => ({ command: "SELECT", rowCount: 0, oid: 0, fields: [], rows: [] })) };
    await expect(
      nativeBillingOwnerQuery(client, "billing_rd_evidence_sources", []),
    ).rejects.toMatchObject({ status: 503, code: "NATIVE_BILLING_RESPONSE_INVALID" });
    expect(client.query).not.toHaveBeenCalled();
  });
});
