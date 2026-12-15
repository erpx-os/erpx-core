import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(__dirname, "../../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

describe("work-summary route retired to Rust", () => {
  it("TS handler and app re-exports are gone", () => {
    expect(
      existsSync(
        join(
          root,
          "platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/work/summary/route.ts",
        ),
      ),
    ).toBe(false);
    expect(
      existsSync(
        join(
          root,
          "apps/finance/src/app/api/v1/holdings/[holdingSlug]/work/summary/route.ts",
        ),
      ),
    ).toBe(false);
  });

  it("composition mounts the native router with a boundary arm", () => {
    const pda = read("platform/composition/src/private_development_api.rs");
    expect(pda).toContain("native_work_summary_router(");
    expect(pda).toContain("let work_summary =");
  });

  it("gateway pin exists and package export is removed", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as {
      holdingPaths: { method: string; path: string }[];
    };
    expect(
      paths.holdingPaths.some(
        (e) => e.method === "GET" && e.path === "work/summary",
      ),
    ).toBe(true);
    expect(read("platform/workplace/package.json")).not.toContain(
      "work/summary/route",
    );
  });
});
