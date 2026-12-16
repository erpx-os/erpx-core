import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(__dirname, "../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

describe("attachment-sets bare route retired to Rust", () => {
  it("TS handler and app re-exports are gone", () => {
    expect(
      existsSync(
        join(
          root,
          "platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/attachment-sets/route.ts",
        ),
      ),
    ).toBe(false);
    expect(
      existsSync(
        join(
          root,
          "apps/launcher/src/app/api/v1/holdings/[holdingSlug]/attachment-sets/route.ts",
        ),
      ),
    ).toBe(false);
  });

  it("composition mounts the create-set router behind the boundary arm", () => {
    const pda = read("platform/composition/src/private_development_api.rs");
    expect(pda).toContain("attachment_create_set_router(");
    expect(pda).toContain('"attachment-sets"');
  });

  it("gateway pin exists and package export is removed", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as {
      holdingPaths: { method: string; path: string }[];
    };
    expect(
      paths.holdingPaths.some(
        (e) => e.method === "POST" && e.path === "attachment-sets",
      ),
    ).toBe(true);
    expect(read("platform/workplace/package.json")).not.toContain(
      "attachment-sets/route",
    );
  });
});
