import { mkdir, writeFile } from "node:fs/promises";
import { beforeAll, expect, it, vi } from "vitest";
import { seedExpenseCompany } from "../../../fixtures/expenses/company";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { archivedPeopleDirectory, type HoldingPeopleDirectory } from "@erpx/organization-server/public/holding-people-directory";
import { peopleWorkspaceData } from "@erpx/people-payroll-server/public/people-workspace";
import { measureReads } from "@erpx/platform-runtime-server/adapters/runtime/read-metrics";
import { applyMigrations, env } from "../../support/runtime-env";

const readArrangement = vi.hoisted(() => vi.fn());
vi.mock("../../../modules/people-payroll/server/src/adapters/native-organization-access", () => ({
  organizationAccessNativeFirst: readArrangement,
}));

vi.mock("@erpx/platform-runtime-server/adapters/runtime", () => ({
  holdingBindingBySlug: async (slug: string) => {
    if (slug !== "test") throw new Error("HOLDING_NOT_FOUND");
    return { id: "h001", slug, displayName: "Test Holding" };
  },
  holdingResources: async (holdingId: string) => {
    if (holdingId !== "h001") throw new Error("HOLDING_NOT_FOUND");
    return { write: env.H001_DB, files: env.H001_FILES };
  },
}));
beforeAll(async () => { await applyMigrations(env.H001_DB, env.STAFF_TEST_MIGRATIONS); });

function fixtureArrangement(actor: WorkContext) {
  return { actorId: actor.userId, canManage: true, canMovePeople: true, people: [], nodes: [], positions: [], levels: [] };
}

function fixtureDirectory(actor: WorkContext): HoldingPeopleDirectory {
  return {
    companies: [{ id: actor.companyId, slug: "company", name: "Fixture Company" }],
    nodes: [], levels: [], positions: [], people: [],
  };
}

it("loads archived profiles only when HR opens Archived and retains the native graph", async () => {
  const fixture = await seedExpenseCompany(env.H001_DB, env.H001_FILES);
  const archivedId = `${fixture.company}-archived-profile`;
  await env.H001_DB.prepare(`INSERT INTO hr_people
    (id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
    VALUES(?,?,?,'TH','archived','fixture',1,1)`).bind(archivedId, fixture.company, "Archived colleague").run();
  const incoming = new Headers();
  readArrangement.mockReset().mockImplementation(fixtureArrangement);
  const readDirectory = vi.fn(async (actor: WorkContext) => fixtureDirectory(actor));
  const current = await measureReads(() => peopleWorkspaceData(fixture.owner, {}, incoming, readDirectory));
  const archived = await measureReads(() => peopleWorkspaceData(fixture.owner, { status: "archived" }, incoming, readDirectory));
  expect(current.result.directory).toEqual(fixtureDirectory(fixture.owner));
  expect(archived.result.directory).toEqual(current.result.directory);
  expect(readDirectory).toHaveBeenCalledWith(fixture.owner, incoming);
  expect(current.result.accessOrganization).toEqual(fixtureArrangement(fixture.owner));
  expect(current.result.archivedPeople).toEqual([]);
  expect(archived.metrics.queries).toBe(current.metrics.queries + 2);
  expect(archived.result.archivedPeople).toContainEqual(expect.objectContaining({
    personId: archivedId, legalName: "Archived colleague",
  }));
  expect(archived.result.accessOrganization).toEqual(current.result.accessOrganization);
  expect((await peopleWorkspaceData(fixture.claimant, { status: "archived" }, incoming, readDirectory)).archivedPeople).toEqual([]);
  const sectionBytes = (result: typeof current.result) => Buffer.byteLength(JSON.stringify({
    directory: result.directory, archivedPeople: result.archivedPeople, accessOrganization: result.accessOrganization,
  }));
  expect(sectionBytes(current.result)).toBeLessThan(sectionBytes(archived.result));
  await mkdir(".scratch/performance", { recursive: true });
  await writeFile(".scratch/performance/people-workspace-sections.json", JSON.stringify({
    fixture: "seedExpenseCompany + 1 archived profile", current: current.metrics, archived: archived.metrics,
    sectionBytes: { current: sectionBytes(current.result), archived: sectionBytes(archived.result) },
  }, null, 2));
});

it("skips the private arrangement graph for scoped HR and preserves archive revocation", async () => {
  const fixture = await seedExpenseCompany(env.H001_DB, env.H001_FILES);
  const scoped = { ...fixture.owner, branchId: fixture.branch, departmentId: fixture.department,
    scope: { ...fixture.owner.scope, kind: "department" } } as WorkContext;
  const incoming = new Headers();
  readArrangement.mockReset().mockImplementation(fixtureArrangement);
  const readDirectory = async (actor: WorkContext) => fixtureDirectory(actor);
  const company = await measureReads(() => peopleWorkspaceData(fixture.owner, {}, incoming, readDirectory));
  const after = await measureReads(() => peopleWorkspaceData(scoped, {}, incoming, readDirectory));
  expect(after.result.directory).toEqual(fixtureDirectory(scoped));
  expect(after.result.accessOrganization).toBeNull();
  expect(after.result.canManageStructure).toBe(false);
  expect(company.result.accessOrganization).toEqual(fixtureArrangement(fixture.owner));
  expect(readArrangement).toHaveBeenCalledTimes(1);
  expect(readArrangement).toHaveBeenCalledWith(fixture.owner, expect.any(Function), { request: expect.any(Function) });
  expect(await readArrangement.mock.calls[0]![2].request()).toBe(incoming);
  await mkdir(".scratch/performance", { recursive: true });
  await writeFile(".scratch/performance/people-workspace-scoped-sections.json", JSON.stringify({
    company: company.metrics, scoped: after.metrics,
  }, null, 2));
  await env.H001_DB.prepare("UPDATE assignments SET revoked_at=? WHERE id=?").bind(Date.now(), scoped.assignmentId).run();
  await expect(archivedPeopleDirectory(scoped)).rejects.toMatchObject({ status: 403, code: "HOLDING_DIRECTORY_FORBIDDEN" });
});
