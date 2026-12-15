import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(__dirname, "../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

describe("staff catch-all retired to Rust", () => {
  it("TS handler and app re-export are gone", () => {
    expect(
      existsSync(
        join(
          root,
          "products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/staff/[[...path]]/route.ts",
        ),
      ),
    ).toBe(false);
    expect(
      existsSync(
        join(
          root,
          "apps/launcher/src/app/api/v1/holdings/[holdingSlug]/staff/[[...path]]/route.ts",
        ),
      ),
    ).toBe(false);
  });

  it("composition mounts the staff router", () => {
    const mounts = read("platform/composition/src/native_lane_mounts.rs");
    expect(mounts).toContain("staff_api_router(");
    expect(mounts).toContain("PgStaffApiAuthority::new");
  });

  it("gateway pins and settings rewrite exist, package export removed", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as {
      holdingPaths: { method: string; path: string }[];
      rewrites: string[];
    };
    for (const want of [
      ["GET", "staff/notifications"],
      ["GET", "staff/people"],
      ["GET", "staff/settings"],
      ["POST", "staff/notifications/{id}/read"],
    ]) {
      expect(
        paths.holdingPaths.some((e) => e.method === want[0] && e.path === want[1]),
      ).toBe(true);
    }
    expect(paths.rewrites).toContain("/staff/staff/=/staff-settings/");
    expect(read("products/apps/ui/package.json")).not.toContain(
      "staff/[[...path]]/route",
    );
  });
});
