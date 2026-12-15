import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(__dirname, "../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");
const apps = [
  "recruit", "launcher", "learn", "sales", "projects", "admin",
  "manufacturing", "supply", "support", "people", "finance",
  "service", "legal", "assets",
];

describe("self-service summary route retired to Rust", () => {
  it("TS handler and app re-exports are gone", () => {
    expect(
      existsSync(
        join(
          root,
          "platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/self-service/summary/route.ts",
        ),
      ),
    ).toBe(false);
    for (const app of apps) {
      expect(
        existsSync(
          join(
            root,
            `apps/${app}/src/app/api/v1/holdings/[holdingSlug]/self-service/summary/route.ts`,
          ),
        ),
      ).toBe(false);
    }
  });

  it("composition mounts the self-service summary router", () => {
    const pda = read("platform/composition/src/private_development_api.rs");
    expect(pda).toContain("native_r3_self_service_summary_router(");
    expect(pda).toContain("self_service_summary_targets");
  });

  it("gateway pin exists and package export is removed", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as {
      holdingPaths: { method: string; path: string }[];
    };
    expect(
      paths.holdingPaths.some(
        (e) => e.method === "GET" && e.path === "self-service/summary",
      ),
    ).toBe(true);
    expect(read("platform/workplace/package.json")).not.toContain(
      "self-service/summary/route",
    );
  });
});
