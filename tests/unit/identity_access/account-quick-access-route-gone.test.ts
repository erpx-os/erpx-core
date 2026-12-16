import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(__dirname, "../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

describe("account quick-access route retired to Rust", () => {
  it("TS handler and app re-export are gone", () => {
    expect(
      existsSync(
        join(
          root,
          "products/account/ui/src/routes/api/v1/account/quick-access/[area]/route.ts",
        ),
      ),
    ).toBe(false);
    expect(
      existsSync(
        join(
          root,
          "apps/account/src/app/api/v1/account/quick-access/[area]/route.ts",
        ),
      ),
    ).toBe(false);
  });

  it("composition mounts the native quick-access router behind the boundary arm", () => {
    const pda = read("platform/composition/src/private_development_api.rs");
    expect(pda).toContain("native_r3_account_quick_access_router(");
    expect(pda).toContain("account_quick_access");
  });

  it("gateway pins exist and package export is removed", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as {
      platform: { host: string; method: string; path: string }[];
    };
    for (const m of ["GET", "POST"]) {
      expect(
        paths.platform.some(
          (e) =>
            e.host === "account-dev-erpx.jesadakorn.com" &&
            e.method === m &&
            e.path === "/api/v1/account/quick-access/{area}",
        ),
      ).toBe(true);
    }
    expect(read("products/account/ui/package.json")).not.toContain(
      "quick-access/[area]/route",
    );
  });
});
