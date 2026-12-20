import { describe, expect, it } from "vitest";
import { readFile } from "node:fs/promises";

/**
 * Cross-language contract pin for the native Account switcher routes.
 * The Rust HTTP behavior itself is exercised by
 * `rust-account-switcher-http.test.rs`; this test pins the shared wire
 * contract (paths, cache header, gate/error codes and CAS ordering facts)
 * between the TS adapter being retired and its Rust successor so the two
 * cannot drift silently. The `accountContinueRequest` successor is
 * `GET /account/continue` in the Rust adapter; its TS export is pinned as
 * still present until the TS adapter retires.
 */
const read = (relative: string) =>
  readFile(new URL(`../../../${relative}`, import.meta.url), "utf8");

const rust = () =>
  read("modules/work-projection/server/src/adapters/account_switcher_http.rs");
const ts = () =>
  read("modules/work-projection/server/src/adapters/account-switcher.ts");

const ROUTES = [
  "/api/v1/account/switcher-context",
  "/api/v1/account/role-selection",
] as const;

const SHARED_CODES = [
  "NOT_FOUND",
  "ORIGIN_FORBIDDEN",
  "JSON_REQUIRED",
  "REQUEST_TOO_LARGE",
  "VALIDATION_FAILED",
  "ACCOUNT_CHANGED",
  "PROVIDER_CONTEXT_CHANGED",
  "IDEMPOTENCY_KEY_REQUIRED",
  "WORK_CONTEXT_CHANGED",
  "INVALID_FRONT_WORKSPACE",
] as const;

describe("native account-switcher routes", () => {
  it("registers the exact TS route paths in Rust", async () => {
    const source = await rust();
    for (const route of ROUTES) {
      expect(source).toContain(`"${route}"`);
    }
    expect(source).toContain("get(context_handler)");
    expect(source).toContain("post(select_role_handler)");
  });

  it("keeps the private no-store cache header on every response", async () => {
    const [rustSource, tsSource] = await Promise.all([rust(), ts()]);
    expect(rustSource).toContain('"private, no-store"');
    expect(tsSource).toContain("'private, no-store'");
    expect(rustSource).toContain('"no-referrer"');
    expect(tsSource).toContain("'no-referrer'");
  });

  it("shares every TS gate and CAS error code with the Rust successor", async () => {
    const [rustSource, tsSource] = await Promise.all([rust(), ts()]);
    for (const code of SHARED_CODES) {
      expect(rustSource, code).toContain(code);
      expect(tsSource, code).toContain(code);
    }
  });

  it("keeps the TS check ordering facts the Rust layer mirrors", async () => {
    const [rustSource, tsSource] = await Promise.all([rust(), ts()]);
    // authorizedHost before origin before content-type before size (TS :76-79).
    const tsOrigin = tsSource.indexOf("ORIGIN_FORBIDDEN");
    const tsJson = tsSource.indexOf("JSON_REQUIRED");
    const tsLarge = tsSource.indexOf("REQUEST_TOO_LARGE");
    expect(tsOrigin).toBeGreaterThan(-1);
    expect(tsOrigin).toBeLessThan(tsJson);
    expect(tsJson).toBeLessThan(tsLarge);
    // Provider CAS before the idempotency key gate (TS :86-87).
    expect(tsSource.indexOf("PROVIDER_CONTEXT_CHANGED")).toBeLessThan(
      tsSource.indexOf("IDEMPOTENCY_KEY_REQUIRED"),
    );
    // Rust keeps both orderings structurally in select_role_inner.
    const rustSelect = rustSource.indexOf("async fn select_role_inner");
    expect(rustSelect).toBeGreaterThan(-1);
    expect(rustSource.indexOf("origin_forbidden()", rustSelect)).toBeLessThan(
      rustSource.indexOf("json_required()", rustSelect),
    );
    expect(rustSource.indexOf("json_required()", rustSelect)).toBeLessThan(
      rustSource.indexOf("ok_or_else(too_large)", rustSelect),
    );
    expect(rustSource.indexOf("PROVIDER_CONTEXT_CHANGED", rustSelect)).toBeLessThan(
      rustSource.indexOf("IDEMPOTENCY_KEY_REQUIRED", rustSelect),
    );
  });

  it("pins the bounded 8192-byte role-selection body in both adapters", async () => {
    const [rustSource, tsSource] = await Promise.all([rust(), ts()]);
    expect(rustSource).toContain("MAX_ROLE_SELECTION_BYTES: usize = 8192");
    expect(tsSource).toContain("8192");
  });

  it("registers the continue page route with the TS export still present", async () => {
    const [rustSource, tsSource] = await Promise.all([rust(), ts()]);
    expect(rustSource).toContain("accountContinueRequest");
    expect(rustSource).toContain("account-switcher.ts:110-139");
    expect(rustSource).toContain('"/account/continue"');
    expect(rustSource).toContain("get(continue_handler)");
    expect(tsSource).toContain("export async function accountContinueRequest");
    expect(tsSource).toContain("erpx:account-resumed");
    expect(rustSource).toContain("erpx:account-resumed");
    // Page route, not an API route.
    expect(rustSource).not.toContain('"/api/v1/account/continue"');
  });
});
