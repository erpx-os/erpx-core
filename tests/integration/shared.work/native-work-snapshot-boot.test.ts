import { beforeAll, expect, it, vi } from "vitest";
import { randomUUID } from "node:crypto";
import { applyMigrations, env } from "../../support/runtime-env";
import { seedExpenseCompany } from "../../../fixtures/expenses/company";
import { productSsoFixture } from "../../support/product-sso-store-oracle";
import { packageGrantStore } from "@erpx/commercial-server/public/package-grants";

/**
 * Boot-level regression net for the composition-bound Work snapshot probe.
 *
 * Runs only under ERPX_TEST_NATIVE_COMPOSITION=1 (suite
 * `shared.work.native-snapshot.integration` in COMPOSITION_SUITES): test.ts
 * boots the real erpx-server (Test profile) on leased databases through
 * boot-suite-composition.ts and publishes ERPX_NATIVE_WORK_PROJECTION_CONFIG
 * pointing at its loopback proxy. The snapshot HTTP route therefore executes
 * the production composition binding — NativeWorkSnapshotService with
 * WorkSnapshotProbe bound — instead of the probe=None read the
 * rust-work-snapshot-maintenance-postgres suite exercises.
 *
 * Seeds one row for each of three bound-probe sources with disjoint
 * applicability gates (benefits module / support module / operations
 * domain job) and asserts the items surface over HTTP while their exact
 * unavailable labels stay absent. `qualityWork` is deliberately not seeded:
 * its composition binding still returns WORK_PROBE_UNAVAILABLE, so the
 * label correctly remains degraded today.
 */
vi.mock("@erpx/platform-runtime-server/adapters/runtime", () => ({ runtimeEnv: async () => env, holdingResources: async () => ({ write: env.H001_DB, files: env.H001_FILES }) }));

const control = env.CONTROL_DB, holding = env.H001_DB;
const HOLDING_AUDIENCE = "holding:development:h001:acme.jesadakorn.com";
const HOLDING_ORIGIN = "https://acme.jesadakorn.com";

beforeAll(async () => { await applyMigrations(control, env.CONTROL_TEST_MIGRATIONS); await applyMigrations(holding, env.STAFF_TEST_MIGRATIONS); });

/** One fixture company + an authorized holding actor holding a real SSO
 *  child session (product cookie) and an active Work context, plus one
 *  seeded row per bound-probe source under test. */
async function fixture() {
  const f = await seedExpenseCompany(holding, env.H001_FILES, false, false);
  const instant = Date.now();
  const role = `work_snapshot_boot_role_${randomUUID().slice(0, 8)}`;
  const permissions = ["iam.self", "self.requests", "self.tasks", "self.roster", "leave.self", "records.read", "records.write", "records.review", "benefits.review", "support.read", "support.create", "support.work", "support.manage"];
  await holding.batch([
    holding.prepare("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*',?, 'Work snapshot boot',false,1,'active')").bind(role),
    holding.prepare("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*',?,1,?,'[]','[\"holding\",\"branch\",\"department\"]','fixture',1)").bind(role, JSON.stringify(permissions)),
  ]);
  await holding.prepare("UPDATE assignments SET role=?, modules_json='[\"benefits\",\"support\",\"operations\"]', version=version+1 WHERE id=?").bind(role, f.owner.assignmentId).run();
  const assignmentVersion = Number((await holding.prepare("SELECT version FROM assignments WHERE id=?").bind(f.owner.assignmentId).first<{ version: number }>())!.version);

  // Control user + parent session + SSO exchange for the holding audience,
  // mirroring the commercial suite's provider() pattern but bound to the
  // holding actor so the child product cookie resolves to this assignment.
  const userId = f.owner.userId, parentId = randomUUID();
  const createdAt = new Date(instant - 60_000), expiresAt = new Date(instant + 3_600_000);
  await control.prepare('INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,?,?,1,?,?)').bind(userId, "Work snapshot actor", `${userId}@example.test`, instant, instant).run();
  await control.prepare('INSERT INTO session(id,token,"userId","createdAt","updatedAt","expiresAt") VALUES(?,?,?,?,?,?)').bind(parentId, randomUUID(), userId, createdAt.toISOString(), createdAt.toISOString(), expiresAt.toISOString()).run();
  const sso = productSsoFixture(control, "development", { account: "https://account-dev-erpx.jesadakorn.com", [HOLDING_AUDIENCE]: HOLDING_ORIGIN });
  await sso.registerCentral({ id: parentId, createdAt, expiresAt });
  // The native session reader joins the parent session through its device
  // browser grouping (account_device_accounts + account_device_browsers with
  // active_session_id = parent); without these rows the holding-audience
  // session resolves to UNAUTHENTICATED.
  const browserId = randomUUID();
  await control.batch([
    control.prepare("INSERT INTO account_device_browsers(id,active_session_id,revision,updated_at) VALUES(?,?,1,?)").bind(browserId, parentId, instant),
    control.prepare("INSERT INTO account_device_accounts(session_id,browser_id,handle) VALUES(?,?,?)").bind(parentId, browserId, `saved-${browserId}`),
  ]);
  const browser = await sso.start(HOLDING_AUDIENCE);
  const grant = await sso.authorize({ transactionId: browser.id, state: browser.state, challenge: browser.challenge, parentSessionId: parentId });
  const child = await sso.consume({ audience: HOLDING_AUDIENCE, code: grant.code, state: browser.state, browserCookie: browser.browserCookie });
  await holding.prepare("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES(?,?,?,?,?,7,?,?)")
    .bind(child.sessionId, userId, f.company, f.owner.assignmentId, assignmentVersion, instant + 3_600_000, instant).run();

  // The Benefits entitlement read is hard-enforced in composition
  // (people.benefits History purpose): without an active people-benefits
  // package grant the bound probe correctly returns an empty queue.
  const grants = packageGrantStore(holding, { authorize: async () => ({ userId: "work-snapshot-boot-fixture" }), obligations: async () => { throw new Error("BOOT_FIXTURE_CANNOT_INACTIVATE"); } });
  for (const packageId of ["people", "people-benefits"]) {
    await grants.apply({ expectedVersion: 0, idempotencyKey: randomUUID(), grant: { companyId: f.company, packageId, packageVersion: 1, state: "active", startsAt: 0, endsAt: null, version: 1, reason: "Work snapshot boot fixture grant", evidence: "test:work-snapshot-boot" } });
  }

  // benefitWork: published plan + open window + the actor's own election.
  const planId = `${f.company}-plan`, windowId = `${f.company}-window`, electionId = `${f.company}-election`;
  await holding.batch([
    holding.prepare("INSERT INTO benefit_plans(id,company_id,name,provider,coverage_type,currency,employee_deduction_minor,employer_cost_minor,effective_from,effective_to,status,created_by,version,created_at,updated_at) VALUES(?,?, 'Boot medical plan','Fixture insurer','family','THB',1000,2000,'2026-01-01','2027-12-31','published',?,1,100,100)").bind(planId, f.company, userId),
    holding.prepare("INSERT INTO benefit_enrollment_windows(id,company_id,name,opens_on,closes_on,effective_on,status,created_by,version,created_at,updated_at) VALUES(?,?, 'Annual window','2026-01-01','2026-12-31','2026-01-01','open',?,1,100,100)").bind(windowId, f.company, userId),
    holding.prepare("INSERT INTO benefit_elections(id,company_id,person_id,engagement_id,plan_id,plan_version,window_id,window_version,coverage_type,currency,employee_deduction_minor,employer_cost_minor,effective_from,effective_to,status,created_by,version,created_at,updated_at) VALUES(?,?,?,?,?,1,?,1,'family','THB',1000,2000,'2026-01-01','2027-12-31','elected',?,1,100,100)").bind(electionId, f.company, `person-${userId}`, `eng-${userId}`, planId, windowId, userId),
  ]);
  // supportWork: general ticket owned by the actor.
  const ticketId = `${f.company}-ticket`;
  await holding.prepare("INSERT INTO support_tickets(id,company_id,branch_id,department_id,title,issue,status,source_kind,owner_id,due_date,created_by,version,created_at,updated_at) VALUES(?,?,?,?, 'Printer broken','Paper jam','open','general',?,'2027-01-01',?,1,100,100)")
    .bind(ticketId, f.company, f.branch, f.department, userId, userId).run();
  // Tasks (domain job): ready staff task assigned to the actor.
  const taskId = `${f.company}-task`;
  await holding.prepare("INSERT INTO staff_tasks(id,company_id,title,description,creator_user_id,assignee_user_id,due_at,state,version,created_at,updated_at) VALUES(?,?,'Boot staff task','',?, ?, ?, 'ready',1,100,100)")
    .bind(taskId, f.company, f.head.userId, userId, instant + 86_400_000).run();

  return { f, electionId, ticketId, taskId, cookie: `__Host-erpx-product=${child.token}` };
}

function snapshotBaseUrl(): string {
  const raw = process.env.ERPX_NATIVE_WORK_PROJECTION_CONFIG;
  if (!raw) throw new Error("NATIVE_WORK_SNAPSHOT_BOOT_CONFIG_REQUIRED");
  const config = JSON.parse(raw) as { privateBaseUrl?: unknown };
  if (typeof config.privateBaseUrl !== "string" || !/^http:\/\/127\.0\.0\.1:\d+$/.test(config.privateBaseUrl)) throw new Error("NATIVE_WORK_SNAPSHOT_BOOT_CONFIG_INVALID");
  return config.privateBaseUrl;
}

it("composes bound benefit, support-ticket and staff-task sources over the native snapshot HTTP route", async () => {
  const x = await fixture();
  const response = await fetch(`${snapshotBaseUrl()}/api/v1/holdings/acme/work/native-snapshot`, {
    headers: { origin: HOLDING_ORIGIN, cookie: x.cookie, "x-erpx-context-company": x.f.company, accept: "application/json" },
    redirect: "manual",
    signal: AbortSignal.timeout(30_000),
  });
  const body = await response.text();
  expect(response.status, body.slice(0, 400)).toBe(200);
  const data = (JSON.parse(body) as { data: { items: Array<{ id: string; type: string }>; unavailableSources: string[] } }).data;
  expect(data.items).toContainEqual(expect.objectContaining({ id: `benefit_enrollment:${x.electionId}`, type: "benefit_enrollment" }));
  expect(data.items).toContainEqual(expect.objectContaining({ id: `support_ticket:${x.ticketId}`, type: "support_ticket" }));
  expect(data.items).toContainEqual(expect.objectContaining({ id: `staff_task:${x.taskId}`, type: "staff_task" }));
  expect(data.unavailableSources).not.toContain("benefitWork");
  expect(data.unavailableSources).not.toContain("supportWork");
  expect(data.unavailableSources).not.toContain("Tasks");
});

it("rejects the native snapshot route without a session cookie", async () => {
  const x = await fixture();
  const response = await fetch(`${snapshotBaseUrl()}/api/v1/holdings/acme/work/native-snapshot`, {
    headers: { origin: HOLDING_ORIGIN, "x-erpx-context-company": x.f.company, accept: "application/json" },
    redirect: "manual",
    signal: AbortSignal.timeout(30_000),
  });
  await response.body?.cancel().catch(() => undefined);
  expect(response.status).not.toBe(200);
});
