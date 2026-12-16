import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(__dirname, "../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

describe("front-access quick-access route retired to Rust", () => {
  it("TS handler and app re-exports are gone", () => {
    expect(
      existsSync(
        join(
          root,
          "platform/workplace/src/routes/api/v1/front-access/quick-access/route.ts",
        ),
      ),
    ).toBe(false);
    expect(
      existsSync(
        join(
          root,
          "apps/pms/src/app/api/v1/front-access/quick-access/route.ts",
        ),
      ),
    ).toBe(false);
    expect(
      existsSync(
        join(
          root,
          "apps/pos/src/app/api/v1/front-access/quick-access/route.ts",
        ),
      ),
    ).toBe(false);
  });

  it("composition mounts the front quick-access router with Pg catalogue supply", () => {
    const pda = read("platform/composition/src/private_development_api.rs");
    expect(pda).toContain("native_r3_front_quick_access_router(");
    expect(pda).toContain("PgFrontCataloguePorts::new");
    expect(pda).toContain("PdaFrontQuickAccessPorts");
  });

  it("gateway pins exist for pms and pos hosts and export removed", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as {
      platform: { host: string; method: string; path: string }[];
    };
    for (const host of ["pms-dev-erpx.jesadakorn.com", "pos-dev-erpx.jesadakorn.com"]) {
      for (const m of ["GET", "POST"]) {
        expect(
          paths.platform.some(
            (e) =>
              e.host === host &&
              e.method === m &&
              e.path === "/api/v1/front-access/quick-access",
          ),
        ).toBe(true);
      }
    }
    expect(read("platform/workplace/package.json")).not.toContain(
      "front-access/quick-access/route",
    );
  });
});
