import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(__dirname, "../../..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

describe("routing-attention retired to Rust", () => {
  it("TS handler and app re-exports are gone", () => {
    for (const p of [
      "platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/routing-attention/route.ts",
      "apps/admin/src/app/api/v1/holdings/[holdingSlug]/routing-attention/route.ts",
      "apps/launcher/src/app/api/v1/holdings/[holdingSlug]/routing-attention/route.ts",
    ]) {
      expect(existsSync(join(root, p)), p).toBe(false);
    }
  });

  it("gateway pin exists once and package export removed", () => {
    const paths = JSON.parse(read("scripts/local/native-api-paths.json")) as {
      holdingPaths: { method: string; path: string }[];
    };
    expect(
      paths.holdingPaths.filter(
        (e) => e.method === "GET" && e.path === "routing-attention",
      ),
    ).toHaveLength(1);
    expect(read("platform/workplace/package.json")).not.toContain(
      "routing-attention/route",
    );
  });

  it("owner router and PDA mount exist", () => {
    const owner = read(
      "modules/workflow/server/src/adapters/native_r3_routing_attention.rs",
    );
    expect(owner).toContain("pub fn routing_attention_router");
    expect(owner).toContain("PgRoutingAttentionBackend");
    const pda = read("platform/composition/src/private_development_api.rs");
    expect(pda).toContain("routing_attention_router(routing_attention_targets)");
    expect(pda).toContain("routing_attention_targets.push(");
  });
});
