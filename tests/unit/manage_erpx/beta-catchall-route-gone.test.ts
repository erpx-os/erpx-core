// Beta L05 catchall route-gone witness (r49w06 draft): lands in the
// L05 stamp-224 commit. Fails pre-land by construction (handler/shim
// present, catchall pins absent, catchall mount absent). Mirrors
// tests/unit/collaboration/handover-route-gone.test.ts at HEAD
// 82cc7e265ad7. Install as:
// tests/unit/manage_erpx/beta-catchall-route-gone.test.ts
// (suite manage_erpx.beta-catchall-route-gone.unit; see
// suite-entries.json). Uploads pins land in the L06 commit and are
// asserted present here (shared holdingPaths entries, exactly once).
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const root = resolve(__dirname, "../../..");
const read = (p: string) => readFileSync(resolve(root, p), "utf8");
const gone = (p: string) => existsSync(resolve(root, p));

const HANDLER = "products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/beta/[[...path]]/route.ts";
const SHIM = "apps/admin/src/app/api/v1/holdings/[holdingSlug]/beta/[[...path]]/route.ts";
const CATCHALL_HTTP = "modules/manage-erpx/server/src/adapters/beta_catchall/http.rs";
const PDA = "platform/composition/src/private_development_api.rs";
const PINS = "scripts/local/native-api-paths.json";
const REGISTER = "docs/status/next-api-route-retirement.json";
const KEPT = [
  // Shared tail: beta-api.ts stays until routes[93]+[95] retire.
  "modules/manage-erpx/server/src/adapters/beta-api.ts",
  "platform/contracts/src/work-social-api.ts",
];
const EXPECTED_PINS = [
  { method: "GET", path: "beta" },
  { method: "POST", path: "beta" },
  { method: "GET", path: "beta/settings" },
  { method: "POST", path: "beta/feedback" },
  { method: "POST", path: "beta/branches" },
  { method: "POST", path: "beta/invitations" },
  { method: "POST", path: "beta/revoke" },
  { method: "POST", path: "beta/billing" },
  { method: "POST", path: "beta/comment-uploads" },
  { method: "POST", path: "beta/comment-uploads/{id}" },
  { method: "POST", path: "beta/post-edit-uploads" },
  { method: "POST", path: "beta/post-edit-uploads/{id}" },
];

function holdingPaths(): Array<{ method: string; path: string }> {
  return (JSON.parse(read(PINS)) as { holdingPaths: Array<{ method: string; path: string }> })
    .holdingPaths;
}

describe("beta L05 catchall route gone (native-owned)", () => {
  it("deletes the TS handler and admin shim only", () => {
    expect(gone(HANDLER), HANDLER).toBe(false);
    expect(gone(SHIM), SHIM).toBe(false);
  });

  it("pins bare/expanded catchall + uploads routes exactly once each", () => {
    const all = holdingPaths();
    for (const pin of EXPECTED_PINS) {
      expect(all, JSON.stringify(pin)).toContainEqual(pin);
      expect(all.filter((e) => e.method === pin.method && e.path === pin.path))
        .toHaveLength(1);
    }
  });

  it("keeps the landed 9-route catchall table and PDA mount", () => {
    const http = read(CATCHALL_HTTP);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/beta/settings"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/beta/feedback"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/beta/{*path}"');
    expect(read(PDA)).toContain("beta_catchall_router(");
  });

  it("retains beta-api.ts and the contracts allowlist", () => {
    for (const file of KEPT) expect(gone(file), file).toBe(true);
  });

  it("stamps register L05 retired + deleteReady at 224", () => {
    const reg = JSON.parse(read(REGISTER)) as {
      counts: { retired: number; remaining: number; deleteReady: number };
      routes: Array<{ lane: string; handler: string; status: string; deleteReady: boolean }>;
    };
    const row = reg.routes.find(
      (r) => r.lane === "L05" && r.handler === HANDLER,
    );
    expect(row?.status).toBe("retired");
    expect(row?.deleteReady).toBe(true);
    expect(reg.counts.retired).toBe(
      reg.routes.filter((r) => r.status === "retired").length,
    );
    expect(reg.counts.deleteReady).toBe(
      reg.routes.filter((r) => r.deleteReady === true).length,
    );
    expect(reg.counts.retired).toBeGreaterThanOrEqual(224);
    expect(reg.counts.deleteReady).toBeGreaterThanOrEqual(69);
  });
});
