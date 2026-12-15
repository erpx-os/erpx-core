import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(__dirname, "../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

describe("approvals catch-all retired to Rust", () => {
  it("TS handler and app re-export are gone", () => {
    expect(
      existsSync(
        join(
          root,
          "products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/approvals/[[...path]]/route.ts",
        ),
      ),
    ).toBe(false);
    expect(
      existsSync(
        join(
          root,
          "apps/launcher/src/app/api/v1/holdings/[holdingSlug]/approvals/[[...path]]/route.ts",
        ),
      ),
    ).toBe(false);
  });

  it("composition mounts the staff approvals router", () => {
    const mounts = read("platform/composition/src/native_lane_mounts.rs");
    expect(mounts).toContain("staff_approvals_router(");
    expect(mounts).toContain("PgStaffApiAuthority::new");
  });

  it("gateway pins exist and package export removed", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const want of [
      ["GET", "approvals"],
      ["POST", "approvals"],
      ["GET", "approvals/{id}"],
      ["POST", "approvals/{id}"],
    ]) {
      expect(
        paths.holdingPaths.some((e) => e.method === want[0] && e.path === want[1]),
      ).toBe(true);
    }
    expect(read("products/apps/ui/package.json")).not.toContain(
      "approvals/[[...path]]/route",
    );
  });
});
