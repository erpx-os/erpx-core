// People-access L02 route-gone witness (r51w02 draft): lands in the
// routes[3] stamp commit with the TS deletions + gateway pins + register
// flip. Fails pre-land by construction (handler/shim present, pins
// absent, native_r3_people_access mount absent at HEAD bd421acd424a).
// Mirrors tests/unit/collaboration/beta-route-gone.test.ts.
// Install as: tests/unit/people_payroll/people-access-route-gone.test.ts
// (suite people_payroll.people-access.route-gone.unit; manifest entry:
//  { "id": "people_payroll.people-access.route-gone.unit", "lane": "unit",
//    "owner": "people_payroll", "modules": ["people_payroll"],
//    "files": ["tests/unit/people_payroll/people-access-route-gone.test.ts"],
//    "fixture": "none", "requires": { "jobs": false, "scanner": false },
//    "ci": { "critical": true,
//      "reason": "People access L02 route-gone, native route and gateway assertions." },
//    "apps": ["apps/people"],
//    "packages": ["@erpx/people-payroll-server", "@erpx/product-people-ui"] }
//  — lead verifies package names against suite-manifest precedent at land time.)
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const root = resolve(__dirname, "../../..");
const read = (p: string) => readFileSync(resolve(root, p), "utf8");
const exists = (p: string) => existsSync(resolve(root, p));

const HANDLER =
  "products/people/ui/src/routes/api/v1/holdings/[holdingSlug]/people/access/[[...path]]/route.ts";
const SHIM =
  "apps/people/src/app/api/v1/holdings/[holdingSlug]/people/access/[[...path]]/route.ts";
const PDA = "platform/composition/src/private_development_api.rs";
const SLICE =
  "modules/people-payroll/server/src/adapters/native_r3_people_access/http.rs";
const PINS = "scripts/local/native-api-paths.json";
const REGISTER = "docs/status/next-api-route-retirement.json";
// Retained stack: SSR presenters still call TS peopleAccessData server-side.
const KEPT = [
  "modules/people-payroll/server/src/application/people-access.ts",
  "modules/people-payroll/server/src/adapters/people-access.ts",
  "modules/people-payroll/server/src/public/people-access.ts",
  "modules/identity-access/server/src/adapters/presentation-context-queries.ts",
  "modules/people-payroll/ui/src/components/access-explorer.tsx",
  "modules/identity-access/server/src/adapters/native-user-management.ts",
];
const EXPECTED_PINS = [
  { method: "GET", path: "people/access/tree" },
  { method: "GET", path: "people/access/entries" },
  { method: "GET", path: "people/access/objects/{id}" },
  { method: "GET", path: "people/access/compare" },
  { method: "GET", path: "iam/user-management" },
];
const EXPECTED_ROUTES = [
  "/api/v1/holdings/{holding_slug}/people/access/tree",
  "/api/v1/holdings/{holding_slug}/people/access/entries",
  "/api/v1/holdings/{holding_slug}/people/access/objects/{id}",
  "/api/v1/holdings/{holding_slug}/people/access/compare",
];

describe("people access L02 route-gone", () => {
  it("deletes the TS handler and app shim, keeps the SSR stack", () => {
    expect(exists(HANDLER), HANDLER).toBe(false);
    expect(exists(SHIM), SHIM).toBe(false);
    for (const file of KEPT) expect(exists(file), file).toBe(true);
  });

  it("mounts the native people-access router in PDA", () => {
    const pda = read(PDA);
    expect(pda).toContain("people_access_targets");
    expect(pda).toContain("native_r3_people_access::router");
    const slice = read(SLICE);
    for (const route of EXPECTED_ROUTES) expect(slice).toContain(route);
  });

  it("pins every native subpath plus the management successor", () => {
    const pins = JSON.parse(read(PINS)) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    for (const pin of EXPECTED_PINS) {
      expect(
        pins.holdingPaths.some(
          (p) => p.method === pin.method && p.path === pin.path,
        ),
        `${pin.method} ${pin.path}`,
      ).toBe(true);
    }
  });

  it("stamps register routes[3] retired with gateway entries", () => {
    const register = JSON.parse(read(REGISTER)) as {
      routes: Array<{
        path: string;
        status?: string;
        deleteReady?: boolean;
        gatewayEntries?: string[];
      }>;
    };
    const entry = register.routes.find(
      (r) => r.path === "/api/v1/holdings/{holdingSlug}/people/access/{...path}",
    );
    expect(entry?.status).toBe("retired");
    expect(entry?.deleteReady).toBe(true);
    expect(entry?.gatewayEntries?.length).toBeGreaterThan(0);
    expect(
      entry?.gatewayEntries?.some((g) => g.includes("people/access/entries")),
    ).toBe(true);
  });
});
