// Beta L06 route-gone witness (r49w06 draft): lands in the L06
// stamp-223 commit with the TS deletions + gateway pins + register
// flip. Fails pre-land by construction (handler/shim present, pins
// absent, Option A mounts absent). Mirrors
// tests/unit/collaboration/handover-route-gone.test.ts and
// apps-posts-route-gone.test.ts at HEAD 82cc7e265ad7.
// Install as: tests/unit/collaboration/beta-route-gone.test.ts
// (suite collaboration.beta-route-gone.unit; see suite-entries.json).
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const root = resolve(__dirname, "../../..");
const read = (p: string) => readFileSync(resolve(root, p), "utf8");
const gone = (p: string) => existsSync(resolve(root, p));

const HANDLER = "products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/beta/[[...path]]/route.ts";
const SHIM = "apps/launcher/src/app/api/v1/holdings/[holdingSlug]/beta/[[...path]]/route.ts";
const PDA = "platform/composition/src/private_development_api.rs";
const PINS = "scripts/local/native-api-paths.json";
const REGISTER = "docs/status/next-api-route-retirement.json";
const KEPT = [
  // Shared tail: beta-api.ts stays until routes[93]+[95] retire.
  "modules/manage-erpx/server/src/adapters/beta-api.ts",
  "platform/contracts/src/work-social-api.ts",
  "products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/posts/[id]/ai-drafts/route.ts",
  "products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/posts/[id]/task/route.ts",
  "apps/launcher/src/app/api/v1/holdings/[holdingSlug]/posts/[id]/ai-drafts/route.ts",
  "apps/launcher/src/app/api/v1/holdings/[holdingSlug]/posts/[id]/task/route.ts",
];
const EXPECTED_PINS = [
  { method: "GET", path: "beta/home" },
  { method: "GET", path: "beta/meta" },
  { method: "GET", path: "beta/suggestions" },
  { method: "POST", path: "beta/drafts" },
  { method: "POST", path: "beta/drafts/{id}" },
  { method: "POST", path: "beta/drafts/{id}/publish" },
  { method: "POST", path: "beta/comment-uploads" },
  { method: "POST", path: "beta/comment-uploads/{id}" },
  { method: "POST", path: "beta/post-edit-uploads" },
  { method: "POST", path: "beta/post-edit-uploads/{id}" },
  { method: "POST", path: "beta/agent-replies/{id}" },
];

function holdingPaths(): Array<{ method: string; path: string }> {
  return (JSON.parse(read(PINS)) as { holdingPaths: Array<{ method: string; path: string }> })
    .holdingPaths;
}

describe("beta L06 route gone (native-owned)", () => {
  it("deletes the TS handler and launcher shim only", () => {
    expect(gone(HANDLER), HANDLER).toBe(false);
    expect(gone(SHIM), SHIM).toBe(false);
  });

  it("pins the 11 allowlist routes exactly once each", () => {
    const all = holdingPaths();
    for (const pin of EXPECTED_PINS) {
      expect(all, JSON.stringify(pin)).toContainEqual(pin);
      expect(all.filter((e) => e.method === pin.method && e.path === pin.path))
        .toHaveLength(1);
    }
  });

  it("keeps collab home/drafts and Option A manage mounts in PDA", () => {
    const pda = read(PDA);
    expect(pda).toContain("beta_router(beta_targets)");
    expect(pda).toContain("beta_drafts_router(beta_drafts_targets)");
    expect(pda).toContain("beta_http::beta_http_router_no_home(");
    expect(pda).toContain("if !manage_beta_targets.is_empty()");
    expect(pda).toContain("beta_uploads::beta_uploads_router(");
    expect(pda).toContain("if !manage_uploads_targets.is_empty()");
    expect(pda).not.toContain("beta_http::beta_http_router(");
  });

  it("retains beta-api.ts, contracts allowlist and sibling handlers", () => {
    for (const file of KEPT) expect(gone(file), file).toBe(true);
  });

  it("stamps register L06 retired + deleteReady (223, then 224)", () => {
    const reg = JSON.parse(read(REGISTER)) as {
      counts: { retired: number; remaining: number; deleteReady: number };
      routes: Array<{ lane: string; handler: string; status: string; deleteReady: boolean }>;
    };
    const row = reg.routes.find(
      (r) => r.lane === "L06" && r.handler === HANDLER,
    );
    expect(row?.status).toBe("retired");
    expect(row?.deleteReady).toBe(true);
    // Absolute 223/224 progression is flip_c2.py's pre-state assert;
    // here the block must recount from the rows at either stamp.
    expect(reg.counts.retired).toBe(
      reg.routes.filter((r) => r.status === "retired").length,
    );
    expect(reg.counts.deleteReady).toBe(
      reg.routes.filter((r) => r.deleteReady === true).length,
    );
    expect(reg.counts.deleteReady).toBeGreaterThanOrEqual(68);
  });
});
