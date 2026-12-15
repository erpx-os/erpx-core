// Land with the handover deletion (r29w10 REPORT.md §H2–H3):
// after the GET facts binding + GET/POST pins land, delete the TS
// handler and launcher shim in the same commit as this test.
// Fails pre-land by construction: handler/shim still present,
// handover pins absent, PDA facts wrap absent.
// Lands at tests/unit/operations/handover-route-gone.test.ts
// (suite operations.handover-route-gone.unit; see lane REPORT.md).
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const root = resolve(process.cwd());
const read = (p: string) => readFileSync(resolve(root, p), "utf8");
const gone = (p: string) => existsSync(resolve(root, p));

const HANDLER = "products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/handover/route.ts";
const SHIM = "apps/launcher/src/app/api/v1/holdings/[holdingSlug]/handover/route.ts";
const SOCIAL = "modules/collaboration/server/src/adapters/social_http.rs";
const PDA = "platform/composition/src/private_development_api.rs";
const PINS = "scripts/local/native-api-paths.json";
const KEPT = [
  "modules/operations/server/src/adapters/handover.ts",
  "modules/operations/server/src/application/handover.ts",
];

function pins(): Array<{ method: string; path: string }> {
  return (JSON.parse(read(PINS)) as { holdingPaths: Array<{ method: string; path: string }> })
    .holdingPaths;
}

describe("handover route gone (native-owned)", () => {
  it("deletes the TS handler and launcher shim only", () => {
    expect(gone(HANDLER), HANDLER).toBe(false);
    expect(gone(SHIM), SHIM).toBe(false);
  });

  it("pins GET+POST handover exactly once each", () => {
    const all = pins();
    expect(all).toContainEqual({ method: "GET", path: "handover" });
    expect(all).toContainEqual({ method: "POST", path: "handover" });
    expect(all.filter((e) => e.path === "handover")).toHaveLength(2);
  });

  it("keeps the native social registration, PDA mount and facts binding", () => {
    const social = read(SOCIAL);
    expect(social).toContain('"/api/v1/holdings/{holding_slug}/handover"');
    expect(social).toContain("get(read_handover_view).post(publish_handover)");
    const pda = read(PDA);
    expect(pda).toContain("social_http::social_router(social_targets)");
    // GET facts binding (r29w10 §H2): without the wrap the mounted
    // route answers 503 SOCIAL_HANDOVER_VIEW_PORT_UNAVAILABLE.
    expect(pda).toContain("SocialHandoverBackend::new");
  });

  it("retains the TS handoverView service for pms/social-home consumers", () => {
    for (const file of KEPT) expect(gone(file), file).toBe(true);
  });
});
