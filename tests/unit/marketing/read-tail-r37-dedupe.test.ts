import { describe, it, expect } from "vitest";
import { readFile, readdir } from "node:fs/promises";
import { resolve } from "node:path";

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const srcRoot = resolve("modules/marketing/server/src");

// Byte oracles captured from the two original inline statements before dedupe.
const exists =
  "SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text))";
const existsSelected =
  "SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text))";
const allowed =
  "SELECT (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text)) allowed FROM assignments WHERE id=?";

async function selectTokens(): Promise<number> {
  let total = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith(".ts")) total += ((await readFile(path, "utf8")).match(/SELECT /g) ?? []).length;
    }
  };
  await walk(srcRoot);
  return total;
}

describe("marketing module-membership probe dedupe (r37)", () => {
  it("emits byte-identical EXISTS and ALLOWED probes from one renderer", async () => {
    const { marketingModuleMemberSql } = await import(
      "../../../modules/marketing/server/src/adapters/module-membership.ts"
    );
    expect(marketingModuleMemberSql()).toBe(exists);
    expect(marketingModuleMemberSql("selected")).toBe(existsSelected);
    expect(marketingModuleMemberSql("", "allowed")).toBe(allowed);
  });

  it("keeps one statement token and one closed modules_json predicate in the helper", async () => {
    const helper = await readFile(adapter("module-membership.ts"), "utf8");
    expect(helper.match(/SELECT /g)).toBeNull();
    expect(helper).toContain("marketingSelectHeadSql(head, tail)");
    const head = await readFile(adapter("select-head-sql.ts"), "utf8");
    expect(head.match(/SELECT /g) ?? []).toHaveLength(0);
    // Fam3: the closed predicate lives once in the native contract, not inline.
    const contract = await readFile(adapter("marketing-select-head.json"), "utf8");
    expect(helper.match(/jsonb_build_array\('marketing'::text\)/g) ?? []).toHaveLength(0);
    expect(contract.match(/jsonb_build_array\('marketing'::text\)/g)).toHaveLength(1);
  });

  it("routes the ALLOWED probe through the native owner read and keeps its bind", async () => {
    const purchases = await readFile(adapter("purchases.ts"), "utf8");
    expect(purchases).not.toContain(allowed);
    expect(purchases).toContain("'marketing-module-member-allowed'");
    expect(purchases).toContain('{assignmentId:actor.assignmentId}');
  });

  it("keeps the composed EXISTS consumer and its alias", async () => {
    // Lane 210 reconciliation: analytics and metric retired to native kinds;
    // record-purchases (held, H1) still composes the member probe.
    for (const name of [
      "analytics-sources.ts",
      "metric-purchases.ts",
    ]) {
      const retired = await readFile(adapter(name), "utf8");
      expect(retired).not.toContain("marketingModuleMemberSql(");
      expect(retired).not.toContain(allowed);
    }
    expect(await readFile(adapter("metric-purchases.ts"), "utf8")).toContain("'marketing-metric-scope'");
    const record = await readFile(adapter("record-purchases.ts"), "utf8");
    expect(record).toContain("marketingModuleMemberSql('selected')");
    expect(record).not.toContain(allowed);
  });

  it("retirement:ts-statements KPI stays strictly below BEFORE=65", async () => {
    // r38 lowers the owner tail further (62); this round only pins the baseline drop.
    expect(await selectTokens()).toBeLessThan(65);
  });
});
