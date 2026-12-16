import { beforeAll, expect, it, vi } from "vitest";
import { applyMigrations, env } from "../../support/runtime-env";
import { seedExpenseCompany } from "../../../fixtures/expenses/company";
import { createProductWorkspace } from "@erpx/identity-access-server/application/product-workspace";
import { productWorkspaceTarget } from "@erpx/identity-access-server/domain/product-workspace";
import { workspaceGrantsForAccount, type AccountAccessContext } from "@erpx/identity-access-server/public/authorization";
import { accountWorkModuleAccess } from "@erpx/identity-access-server/public/work-module-access";
import { readCompanyPurchaseFacts } from "@erpx/commercial-server/public/package-grants";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
vi.mock("@erpx/platform-runtime-server/public/runtime", () => ({ holdingResources: async () => ({ write: env.H001_DB }), runtimeEnv: async () => env }));
const db=env.H001_DB;
beforeAll(async()=>{await applyMigrations(db,env.STAFF_TEST_MIGRATIONS);});
// OC738: the legacyCompanyModuleAccess / withLegacyModuleAccessLease read
// API was deleted (58dac1c709) with no TS successor; the Rust
// legacy_package_preview owns the preview (pinned below and in
// tests/unit/commercial/legacy-packages.test.ts). The four cases that read
// witnesses or held the TS lease are retired; the workspace projection case
// at the end of this file is retained without the witness read.

it("pins the retired TS legacy-module-access surface to the Rust preview owner", async () => {
  const { existsSync, readFileSync } = await import("node:fs");
  const { resolve } = await import("node:path");
  expect(existsSync(resolve(process.cwd(), "modules/identity-access/server/src/public/legacy-module-access.ts"))).toBe(false);
  const rs = readFileSync(resolve(process.cwd(), "modules/commercial/server/src/domain/legacy_packages.rs"), "utf8");
  expect(rs).toContain("pub fn legacy_package_preview(");
  expect(rs).toContain("UNMAPPED_LEGACY_MODULE");
  expect(rs).toContain("STALE_LEGACY_PREVIEW");
});

it("projects the published commerce/iam/people legacy witness into current Sales workspace entry without writing grants", async () => {
  const f = await seedExpenseCompany(db, env.H001_FILES);
  await db.prepare("UPDATE assignments SET modules_json=? WHERE id=?")
    .bind(JSON.stringify(["commerce", "iam", "people"]), f.owner.assignmentId).run();

  // This snapshot is taken after shaping the fixture as a genuine legacy assignment.
  const assignmentsBefore = (await db.prepare("SELECT id,user_id,role,company_id,modules_json,version,revoked_at,scope_kind,scope_node_id,valid_from,valid_until FROM assignments WHERE company_id=? ORDER BY id")
    .bind(f.company).all()).results;
  const grantsBefore = (await db.prepare("SELECT * FROM company_package_grants WHERE company_id=? ORDER BY package_id")
    .bind(f.company).all()).results;

  const witness = assignmentsBefore.find(row => row.id === f.owner.assignmentId)!;

  const now = Date.now();
  // Explicit active grants for the packages the retired TS preview required
  // (sales/supply/people-payroll); no TS preview logic is reimplemented here.
  const reviewedGrants = ["sales", "supply", "people-payroll"].map(packageId => ({
    companyId: f.company, packageId, packageVersion: 1, state: "active" as const, startsAt: now, endsAt: null,
    version: 1, reason: "Review legacy compatibility for direct Sales entry", evidence: "test:legacy-direct-sales-entry",
  }));

  const sessionId = crypto.randomUUID(), expiresAt = Date.now() + 600_000;
  const scope = { kind: "holding" as const, holdingId: "h001" as const, holdingSlug: "test", holdingName: "Fixture", companyId: f.company };
  const access = async (): Promise<AccountAccessContext> => {
    const { rows, roles } = await workspaceGrantsForAccount(db, f.company, f.owner.userId);
    return {
      scope, sessionId, userId: f.owner.userId, expiresAt, name: "Fictional legacy owner", email: "legacy-owner@example.test", requestHeaders: new Headers(),
      assignments: rows.filter(row => roles.get(row.role)?.scopes.includes(row.scope_kind)).map(row => ({
        id: row.id, role: row.role, companyId: row.company_id, branchId: row.branch_id, scopeKind: row.scope_kind,
        scopeNodeId: row.scope_node_id, modules: JSON.parse(row.modules_json) as string[], version: row.version,
        validUntil: row.valid_until, label: roles.get(row.role)?.name,
      })),
    };
  };
  const input = productWorkspaceTarget("sales", f.company, "/holdings/test/customers-sales/sales/today?legacy=compatibility#entry")!;
  const service = createProductWorkspace({
    access,
    modules: accountWorkModuleAccess,
    // Only the in-memory projection is supplied to the current host; no grant store or write path is used.
    purchaseFacts: async account => {
      const actual = await readCompanyPurchaseFacts(db, account.scope.companyId);
      return { ...actual, grants: reviewedGrants.map(grant => ({ ...grant })) };
    },
    ready: async () => true,
    selection: async (account, applicable) => {
      const owner = applicable.find(assignment => assignment.id === f.owner.assignmentId);
      if (!owner) return null;
      return { session_id: account.sessionId, user_id: account.userId, company_id: f.company,
        assignment_id: owner.id, assignment_version: owner.version!, revision: 1, expires_at: account.expiresAt };
    },
    select: async () => { throw new Error("UNEXPECTED_WORK_SELECTION_WRITE"); },
    now: Date.now,
    error: (status, code, message) => new ApiError(status, code, message),
  });
  const state = await service.read("sales", input);
  expect(state.options.find(option => option.assignmentId === f.owner.assignmentId)).toMatchObject({
    assignmentVersion: witness.version,
    target: input.target,
    purchasePurpose: "new-work",
  });
  expect(state.target).toBe(input.target);

  expect((await db.prepare("SELECT id,user_id,role,company_id,modules_json,version,revoked_at,scope_kind,scope_node_id,valid_from,valid_until FROM assignments WHERE company_id=? ORDER BY id")
    .bind(f.company).all()).results).toEqual(assignmentsBefore);
  expect((await db.prepare("SELECT * FROM company_package_grants WHERE company_id=? ORDER BY package_id")
    .bind(f.company).all()).results).toEqual(grantsBefore);
});
