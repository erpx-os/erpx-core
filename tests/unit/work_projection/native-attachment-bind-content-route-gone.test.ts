import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(__dirname, "../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

const bindApps = [
  "admin", "assets", "finance", "launcher", "learn", "legal",
  "manufacturing", "people", "pms", "pos", "projects", "recruit",
  "sales", "service", "supply", "support",
];
const contentApps = [
  "assets", "finance", "launcher", "legal", "manufacturing", "pms",
  "pos", "projects", "recruit", "sales", "service", "supply",
];

describe("attachment bind + link content retired to Rust", () => {
  it("TS bind handler and app re-exports are gone", () => {
    expect(
      existsSync(
        join(
          root,
          "platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/attachment-sets/[setId]/bind/route.ts",
        ),
      ),
    ).toBe(false);
    for (const app of bindApps) {
      expect(
        existsSync(
          join(
            root,
            `apps/${app}/src/app/api/v1/holdings/[holdingSlug]/attachment-sets/[setId]/bind/route.ts`,
          ),
        ),
      ).toBe(false);
    }
  });

  it("TS link-content handler and app re-exports are gone", () => {
    expect(
      existsSync(
        join(
          root,
          "platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/attachment-links/[linkId]/content/route.ts",
        ),
      ),
    ).toBe(false);
    for (const app of contentApps) {
      expect(
        existsSync(
          join(
            root,
            `apps/${app}/src/app/api/v1/holdings/[holdingSlug]/attachment-links/[linkId]/content/route.ts`,
          ),
        ),
      ).toBe(false);
    }
  });

  it("composition mounts bind router and PDA boundary allows generic bind", () => {
    const pda = read("platform/composition/src/private_development_api.rs");
    expect(pda).toContain("field_service_reservation_read_router_without_shared_withdraw(");
    expect(pda).toContain('"attachment-sets", id, "bind"');
  });

  it("gateway pins exist and package exports removed", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const want of [
      ["POST", "attachment-sets/{setId}/bind"],
      ["GET", "attachment-links/{linkId}/content"],
    ]) {
      expect(
        paths.holdingPaths.some((e) => e.method === want[0] && e.path === want[1]),
      ).toBe(true);
    }
    const pkg = read("platform/workplace/package.json");
    expect(pkg).not.toContain("attachment-sets/[setId]/bind/route");
    expect(pkg).not.toContain("attachment-links/[linkId]/content/route");
  });
});
