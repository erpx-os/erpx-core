import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(__dirname, "../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

const apps = [
  "admin", "assets", "finance", "launcher", "learn", "legal",
  "manufacturing", "people", "pms", "pos", "projects", "recruit",
  "sales", "service", "supply", "support",
];

describe("attachment-set links retired to Rust", () => {
  it("TS handler and app re-exports are gone", () => {
    expect(
      existsSync(
        join(
          root,
          "platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/attachment-sets/[setId]/links/route.ts",
        ),
      ),
    ).toBe(false);
    for (const app of apps) {
      expect(
        existsSync(
          join(
            root,
            `apps/${app}/src/app/api/v1/holdings/[holdingSlug]/attachment-sets/[setId]/links/route.ts`,
          ),
        ),
      ).toBe(false);
    }
  });

  it("gateway pins exist once per method and package export removed", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const method of ["GET", "POST"]) {
      expect(
        paths.holdingPaths.filter(
          (e) => e.method === method && e.path === "attachment-sets/{setId}/links",
        ),
      ).toHaveLength(1);
    }
    expect(read("platform/workplace/package.json")).not.toContain(
      "attachment-sets/[setId]/links/route",
    );
  });

  it("owner generic link-set read and PDA mounts exist", () => {
    const owner = read(
      "modules/files/server/src/adapters/native_r3_link_set.rs",
    );
    expect(owner).toContain("GenericLinkSetRead");
    const http = read("modules/files/server/src/adapters/attachment_http.rs");
    expect(http).toContain("attachment_link_router");
    const pda = read("platform/composition/src/private_development_api.rs");
    expect(pda).toContain("GenericLinkSetRead::new(");
    expect(pda).toContain('"attachment-sets", id, "links"');
  });
});
