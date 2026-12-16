import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { env, applyMigrations } from "../../support/runtime-env";
import { seedExpenseCompany } from "../../../fixtures/expenses/company";
import { archivedPeopleDirectory } from "@erpx/organization-server/public/holding-people-directory";

vi.mock("@erpx/platform-runtime-server/adapters/runtime", () => ({
  holdingBindingBySlug: async (slug: string) => {
    if (slug === "test") return { id: "h001", slug, displayName: "Test Holding" };
    if (slug === "other") return { id: "h002", slug, displayName: "Other Holding" };
    throw new Error("HOLDING_NOT_FOUND");
  },
  holdingResources: async (holdingId: string) => {
    if (holdingId === "h001") return { write: env.H001_DB };
    if (holdingId === "h002") return { write: env.H002_DB };
    throw new Error("HOLDING_NOT_FOUND");
  },
}));

const db = env.H001_DB;
beforeAll(async () => { await applyMigrations(db, env.STAFF_TEST_MIGRATIONS); });

let first: Awaited<ReturnType<typeof seedExpenseCompany>>;
let second: Awaited<ReturnType<typeof seedExpenseCompany>>;
beforeEach(async () => {
  first = await seedExpenseCompany(db, env.H001_FILES);
  second = await seedExpenseCompany(db, env.H001_FILES);
});

it("limits archived and ended profiles to HR's selected Company and Department", async () => {
  const archivedId = `person-${first.head.userId}`;
  const endedId = `person-${first.tie.userId}`;
  const otherDepartmentId = `person-${first.reviewer.userId}`;
  const otherCompanyId = `person-${second.owner.userId}`;
  const noEngagementId = `${first.company}-archived-without-engagement`;
  await db.batch([
    db.prepare("UPDATE hr_engagements SET status='ended',end_date='2020-12-31' WHERE person_id=ANY(?::text[])")
      .bind(`{${[archivedId, endedId, otherDepartmentId, otherCompanyId].join(",")}}`),
    db.prepare("UPDATE hr_people SET status='archived' WHERE id=ANY(?::text[])")
      .bind(`{${[archivedId, otherDepartmentId, otherCompanyId].join(",")}}`),
    db.prepare("UPDATE hr_people SET email='private@example.test',phone='private-number',work_email='hr@example.test' WHERE id=?")
      .bind(archivedId),
    db.prepare(`INSERT INTO hr_people(id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
      VALUES(?,?,?,'TH','archived','fixture',1,1)`)
      .bind(noEngagementId, first.company, "Archived draft"),
  ]);

  await expect(archivedPeopleDirectory(first.claimant))
    .rejects.toMatchObject({ code: "PERMISSION_REQUIRED", status: 403 });

  const companyRows = await archivedPeopleDirectory(first.owner);
  expect(companyRows.map(row => row.personId)).toEqual(expect.arrayContaining([
    archivedId, endedId, otherDepartmentId, noEngagementId,
  ]));
  expect(companyRows.some(row => row.personId === otherCompanyId)).toBe(false);
  expect(companyRows.some(row => row.personId === `person-${first.claimant.userId}`)).toBe(false);
  expect(companyRows.find(row => row.personId === noEngagementId)).toMatchObject({
    id: `archived:${noEngagementId}`, engagementId: "", branchId: null, departmentId: null,
  });

  const departmentActor = {
    ...first.owner,
    branchId: first.branch,
    departmentId: first.department,
    scope: {
      kind: "department" as const,
      holdingId: first.owner.holdingId,
      holdingSlug: first.owner.holdingSlug,
      holdingName: first.owner.holdingName,
      companyId: first.company,
      branchId: first.branch,
      departmentId: first.department,
      departmentSlug: "test-department",
      departmentName: "Test Department",
    },
  };
  const departmentRows = await archivedPeopleDirectory(departmentActor);
  expect(departmentRows.map(row => row.personId).sort()).toEqual([archivedId, endedId].sort());
  expect(departmentRows.find(row => row.personId === archivedId)).toMatchObject({
    workEmail: "hr@example.test", workPhone: null,
  });
  const payload = JSON.stringify(departmentRows);
  expect(payload).not.toContain("private@example.test");
  expect(payload).not.toContain("private-number");
});
