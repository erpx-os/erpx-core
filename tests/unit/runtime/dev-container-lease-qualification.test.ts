import { describe, expect, it } from "vitest";
import {
  assertAll,
  commentOf,
  legacyOf,
  oldOf,
  qualifies,
  slots,
  strict,
  synthetic,
  type Lease,
  type Row,
} from "../../../scripts/testing/fixtures/dev-container-lease-qualification";
import { parseDevTargets } from "../../../scripts/local/dev-container-native";

const entries: Lease[] = slots.map((binding, i) => {
  const token = String(i + 1).padStart(32, "0");
  return { binding, oldName: oldOf(binding), newName: `erpx_dev_rust_${token}`, token };
});
const rowsOf = (lease: (e: Lease) => string | null, owner = "erpx_test_admin") =>
  new Map<string, Row>(entries.map(e => [e.newName, { datname: e.newName, owner, lease: lease(e) }]));

describe("dev-container lease qualification (synthetic)", () => {
  it("qualifies correct bindings with scoped comments", () => {
    expect(() => assertAll(entries, rowsOf(e => commentOf(e.token, e.binding)), true)).not.toThrow();
    expect(() => assertAll(entries, new Map(entries.map(e => [e.oldName, { datname: e.oldName, owner: `${e.oldName}_migration`, lease: null }])), false)).not.toThrow();
    expect(slots).toEqual(["CONTROL_DB", "CONTROL_READ_DB", "H001_DB", "H001_READ_DB", "H002_DB", "H002_READ_DB", "H003_DB", "H003_READ_DB"]);
    expect(oldOf("H001_DB")).toBe("erpx_dev_h001_write");
    expect(oldOf("H001_READ_DB")).toBe("erpx_dev_h001_read");
    expect(commentOf(entries[2]!.token, "H001_DB")).toBe(`erpx-rust-test:${entries[2]!.token}:h001_db`);
  });

  it("accepts legacy comments only as an upgrade input", () => {
    expect(() => assertAll(entries, rowsOf(e => legacyOf(e.token)), true)).not.toThrow();
    for (const e of entries) {
      expect(qualifies(e, { datname: e.newName, owner: "erpx_test_admin", lease: legacyOf(e.token) }, true)).toBe(true);
      expect(strict(e, { datname: e.newName, owner: "erpx_test_admin", lease: legacyOf(e.token) })).toBe(false);
      expect(strict(e, { datname: e.newName, owner: "erpx_test_admin", lease: commentOf(e.token, e.binding) })).toBe(true);
    }
  });

  it("rejects swapped slots", () => {
    const swapped = rowsOf(e => commentOf(e.token, e.binding));
    const first = swapped.get(entries[0]!.newName)!;
    const second = swapped.get(entries[2]!.newName)!;
    swapped.set(first.datname, { ...first, lease: second.lease });
    swapped.set(second.datname, { ...second, lease: first.lease });
    expect(() => assertAll(entries, swapped, true)).toThrow("LEASE_QUALIFICATION_FAILED");
    const tokenSwapped = entries.map(e => ({ ...e }));
    [tokenSwapped[0]!.token, tokenSwapped[2]!.token] = [tokenSwapped[2]!.token, tokenSwapped[0]!.token];
    for (const e of tokenSwapped) e.newName = `erpx_dev_rust_${e.token}`;
    expect(() => assertAll(tokenSwapped, rowsOf(e => commentOf(e.token, e.binding)), true)).toThrow("LEASE_QUALIFICATION_FAILED");
  });

  it("rejects incomplete or misowned complete leases", () => {
    expect(() => assertAll(entries, rowsOf(e => null), true)).toThrow("LEASE_QUALIFICATION_FAILED");
    expect(() => assertAll(entries, rowsOf(e => commentOf(e.token, e.binding), `${entries[0]!.oldName}_migration`), true)).toThrow("LEASE_QUALIFICATION_FAILED");
    expect(() => assertAll(entries.slice(0, 7), rowsOf(e => commentOf(e.token, e.binding)), true)).toThrow("LEASE_QUALIFICATION_FAILED");
  });

  it("passes the bundled synthetic qualification", () => {
    expect(() => synthetic()).not.toThrow();
  });
});

describe("parseDevTargets (synthetic, no service)", () => {
  it("accepts valid opt-in and absent cases", () => {
    expect(parseDevTargets([{ holdingId: "h001", companyId: "acme-co", extensionFields: ["menu_extra"], workspaceSubmission: true }])).toEqual([
      { holdingId: "h001", companyId: "acme-co", extensionFields: ["menu_extra"], workspaceSubmission: true },
    ]);
    expect(parseDevTargets([{ holdingId: "h001", companyId: "acme-co", extensionFields: ["menu_extra"] }])).toEqual([
      { holdingId: "h001", companyId: "acme-co", extensionFields: ["menu_extra"] },
    ]);
    expect(parseDevTargets(undefined)).toEqual([]);
  });

  it("rejects invalid pair, unknown core field, and duplicate field", () => {
    expect(() => parseDevTargets([{ holdingId: "h001", companyId: "northstar-co", extensionFields: ["menu_extra"] }])).toThrow("NATIVE_DEV_TARGET_INVALID");
    expect(() => parseDevTargets([{ holdingId: "h001", companyId: "acme-co", extensionFields: ["core_extra"] }])).toThrow("NATIVE_DEV_TARGET_INVALID");
    expect(() => parseDevTargets([{ holdingId: "h001", companyId: "acme-co", extensionFields: ["menu_extra", "menu_extra"] }])).toThrow("NATIVE_DEV_TARGET_INVALID");
  });

  it("rejects __proto__ from JSON.parse and exact unknown keys", () => {
    const protoPayload = JSON.parse('[{"holdingId":"h001","companyId":"acme-co","extensionFields":["menu_extra"],"__proto__":{"polluted":true}}]');
    expect(Object.prototype.hasOwnProperty.call(protoPayload[0], "__proto__")).toBe(true);
    expect(() => parseDevTargets(protoPayload)).toThrow("NATIVE_DEV_TARGET_INVALID");
    expect(({} as Record<string, unknown>)["polluted"]).toBeUndefined();
    const protoOnly = JSON.parse('[{"__proto__":{"polluted":true}}]');
    expect(() => parseDevTargets(protoOnly)).toThrow("NATIVE_DEV_TARGET_INVALID");
    expect(({} as Record<string, unknown>)["polluted"]).toBeUndefined();
    for (const key of ["extra", "HoldingId", "holdingID", "extensionField", "workspaceSubmissions", "constructor", "toString", "prototype"]) {
      const payload = JSON.parse(`[{"holdingId":"h001","companyId":"acme-co","extensionFields":["menu_extra"],"${key}":1}]`);
      expect(Object.prototype.hasOwnProperty.call(payload[0], key)).toBe(true);
      expect(() => parseDevTargets(payload)).toThrow("NATIVE_DEV_TARGET_INVALID");
    }
    expect(() => parseDevTargets([{ holdingId: "h001", companyId: "acme-co", extensionFields: ["menu_extra"], extra: true } as never])).toThrow("NATIVE_DEV_TARGET_INVALID");
  });
});
