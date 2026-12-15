import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(__dirname, "../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

describe("overtime-requests catch-all retired to Rust", () => {
  it("TS handler and app re-exports are gone", () => {
    for (const p of [
      "platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/overtime-requests/[[...path]]/route.ts",
      "apps/people/src/app/api/v1/holdings/[holdingSlug]/overtime-requests/[[...path]]/route.ts",
      "apps/launcher/src/app/api/v1/holdings/[holdingSlug]/overtime-requests/[[...path]]/route.ts",
    ]) {
      expect(existsSync(join(root, p)), p).toBe(false);
    }
  });

  it("composition binds authority and mounts all overtime arms", () => {
    const r3 = read("platform/composition/src/overtime_r3.rs");
    expect(r3).toContain("PgOvertimeCompanyAuthority");
    expect(r3).toContain(".with_authority(");
    expect(r3).toContain("PgOvertimePreview");
  });

  it("gateway pins exist for preview and eligibility", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const m of ["POST", "PATCH"]) {
      expect(paths.holdingPaths.some((e) => e.method === m && e.path === "overtime-requests/preview")).toBe(true);
      expect(paths.holdingPaths.some((e) => e.method === m && e.path === "overtime-requests/eligibility")).toBe(true);
    }
    expect(read("platform/workplace/package.json")).not.toContain("overtime-requests/[[...path]]/route");
  });
});
