import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
const root = join(__dirname, "../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");
describe("people evaluation route retired to Rust", () => {
  it("TS handler and app re-export are gone", () => {
    expect(existsSync(join(root, "products/people/ui/src/routes/api/v1/holdings/[holdingSlug]/people/evaluation/[[...path]]/route.ts"))).toBe(false);
    expect(existsSync(join(root, "apps/people/src/app/api/v1/holdings/[holdingSlug]/people/evaluation/[[...path]]/route.ts"))).toBe(false);
  });
  it("composition mounts the evaluation router with boundary arm", () => {
    const pda = read("platform/composition/src/private_development_api.rs");
    expect(pda).toContain("evaluation_router(people_evaluation_targets)");
    expect(pda).toContain("let people_evaluation =");
  });
  it("gateway pins exist", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as { holdingPaths: { method: string; path: string }[] };
    expect(paths.holdingPaths.some((e) => e.path === "people/evaluation")).toBe(true);
  });
});
