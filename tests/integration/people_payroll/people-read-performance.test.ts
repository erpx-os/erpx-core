import { mkdir, writeFile } from "node:fs/promises";
import { beforeAll, expect, it, vi } from "vitest";
import { seedExpenseCompany } from "../../../fixtures/expenses/company";
import { peopleExplorerDetail } from "@erpx/people-payroll-server/public/people-explorer-detail";
import { measureReads } from "@erpx/platform-runtime-server/adapters/runtime/read-metrics";
import { applyMigrations, env } from "../../support/runtime-env";

vi.mock("@erpx/platform-runtime-server/adapters/runtime", () => ({
  holdingBindingBySlug: async (slug: string) => {
    if (slug !== "test") throw new Error("HOLDING_NOT_FOUND");
    return { id: "h001", slug, displayName: "Test Holding" };
  },
  holdingResources: async (holdingId: string) => {
    if (holdingId !== "h001") throw new Error("HOLDING_NOT_FOUND");
    return { write: env.H001_DB, files: env.H001_FILES };
  },
  runtimeEnv: async () => env,
}));

beforeAll(async () => { await applyMigrations(env.H001_DB, env.STAFF_TEST_MIGRATIONS); });

it("loads the ordinary People profile in two SQL reads", async () => {
  const fixture = await seedExpenseCompany(env.H001_DB, env.H001_FILES);
  const selection = { kind: "person" as const, id: `eng-${fixture.head.userId}` };
  const samples = [];
  for (let round = 0; round < 20; round++) {
    const measured = await measureReads(() => peopleExplorerDetail(fixture.claimant, selection, "Profile"));
    expect(measured.result).toEqual({
      selection, tab: "Profile", tabs: ["Profile"], privatePerson: null, organization: null,
      groups: [], editorNodes: [], staffOptions: null, lifecycle: null, history: [], branding: null, authority: null,
    });
    expect(measured.metrics.queries).toBe(2);
    samples.push({ round, targeted: {
      ...measured.metrics, bytes: Buffer.byteLength(JSON.stringify(measured.result)),
    } });
  }
  await mkdir(".scratch/performance", { recursive: true });
  const evidence = JSON.stringify({ fixture: "seedExpenseCompany", samples }, null, 2);
  const observedAt = new Date().toISOString().replaceAll(":", "-");
  await writeFile(`.scratch/performance/people-profile-targeted-${observedAt}.json`, evidence);
  await writeFile(".scratch/performance/people-profile-targeted.json", evidence);
});
