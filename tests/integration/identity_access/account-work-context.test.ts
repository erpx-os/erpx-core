import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { env, applyMigrations } from "../../support/runtime-env";
import type { AccountAccessContext, WorkAssignment } from "@erpx/identity-access-server/public/authorization";
import type { WorkspaceChoice } from "@erpx/work-projection-ui/lib/workspace-choice";
import { assignmentApplies } from "@erpx/identity-access-server/public/rules/workspace-access";
import { selectWorkRole, readWorkSelection } from "@erpx/work-projection-server/public/work-role-store";
import {commitWorkContextCommand} from "../../support/helpers/native-workflow-commit";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { productSsoFixture } from "../../support/product-sso-store-oracle";
vi.mock('next/headers', () => ({ headers: async () => (globalThis as { __workHeaders?: Headers }).__workHeaders ?? new Headers({ host: 'acme.jesadakorn.com', origin: 'https://acme.jesadakorn.com' }) }));

const dependencies = vi.hoisted(() => ({
  session: vi.fn(), access: vi.fn(), choices: vi.fn(), narrowChoices: vi.fn(), manage: vi.fn(), platform: vi.fn(),
}));
vi.mock("@erpx/identity-access-server/public/authorization", () => ({
  currentSession: dependencies.session, requireAccountAccess: dependencies.access,
  canEnterManageErpx: dependencies.manage, requirePlatformContext: dependencies.platform,
  assignmentApplies,
}));
vi.mock("@erpx/organization-server/public/workspace-choices", () => ({ workspaceChoices: dependencies.choices, workspaceChoicesForAssignment: dependencies.narrowChoices }));
vi.mock("@erpx/platform-runtime-server/adapters/runtime", () => ({ holdingResources: async () => ({ write: env.H001_DB }) }));
import { accountWorkContext } from "@erpx/identity-access-server/public/account-work-context";


const WORK_HOST = 'acme.jesadakorn.com';
const WORK_AUDIENCE = `holding:development:h001:${WORK_HOST}`;
// Native work-role selection verifies a real Account proof; mint a central
// session + product-SSO child token per fixture user (inventory-transit pattern).
async function mintSession(userId: string) {
  const control = env.CONTROL_DB, now = Date.now(), createdAt = new Date(now - 1000), expiresAt = new Date(now + 3600000);
  await control.prepare('INSERT INTO "user"(id,name,email,"emailVerified","createdAt","updatedAt") VALUES(?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING').bind(userId, 'Work context fixture', `${userId}@example.test`, 1, now, now).run();
  const parentId = crypto.randomUUID();
  await control.prepare('INSERT INTO session(id,token,"userId","createdAt","updatedAt","expiresAt") VALUES(?,?,?,?,?,?)').bind(parentId, crypto.randomUUID(), userId, createdAt.toISOString(), createdAt.toISOString(), expiresAt.toISOString()).run();
  const deviceBrowser = crypto.randomUUID();
  await control.prepare('INSERT INTO account_device_browsers(id,active_session_id,revision,updated_at) VALUES(?,?,1,?)').bind(deviceBrowser, parentId, createdAt.getTime()).run();
  await control.prepare('INSERT INTO account_device_accounts(session_id,browser_id,handle) VALUES(?,?,?)').bind(parentId, deviceBrowser, crypto.randomUUID()).run();
  const store = productSsoFixture(control, 'development', { [WORK_AUDIENCE]: `https://${WORK_HOST}` });
  await store.registerCentral({ id: parentId, createdAt, expiresAt });
  const browser = await store.start(WORK_AUDIENCE);
  const grant = await store.authorize({ transactionId: browser.id, state: browser.state, challenge: browser.challenge, parentSessionId: parentId });
  const child = await store.consume({ audience: WORK_AUDIENCE, code: grant.code, state: browser.state, browserCookie: browser.browserCookie });
  const headers = new Headers({ host: WORK_HOST, origin: `https://${WORK_HOST}`, cookie: `__Host-erpx-product=${child.token}` });
  (globalThis as { __workHeaders?: Headers }).__workHeaders = headers;
  return { sessionId: child.sessionId, headers, expiresAt: typeof child.expiresAt === 'number' ? child.expiresAt : (child.expiresAt as unknown as Date).getTime() };
}

beforeAll(() => applyMigrations(env.H001_DB, env.STAFF_TEST_MIGRATIONS));
beforeEach(() => {
  vi.clearAllMocks();
  dependencies.manage.mockResolvedValue(false);
});

async function fixture(roles: ("holding_owner" | "employee")[]) {
  const companyId = crypto.randomUUID(), userId = crypto.randomUUID(), sessionId = crypto.randomUUID();
  await env.H001_DB.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES(?,'company',?,'Context company',?)")
    .bind(companyId, companyId, companyId).run();
  const assignments: WorkAssignment[] = [];
  for (const role of roles) {
    const id = crypto.randomUUID();
    await env.H001_DB.prepare("INSERT INTO assignments(id,user_id,role,company_id,modules_json,scope_kind,valid_from,valid_until) VALUES(?,?,?,?,'[]','holding',0,9999999999999)")
      .bind(id, userId, role, companyId).run();
    assignments.push({ id, role, companyId, branchId: null, modules: [], scopeKind: "holding", scopeNodeId: null, version: 1 });
  }
  const minted = await mintSession(userId);
  const access: AccountAccessContext = {
    sessionId: minted.sessionId, userId, expiresAt: minted.expiresAt, name: "New account", email: "context@example.test",
    scope: { kind: "holding", holdingId: "h001", holdingSlug: "acme", holdingName: "Acme", companyId },
    assignments, requestHeaders: minted.headers,
  };
  const choices: WorkspaceChoice[] = [{ kind: "holding", holdingSlug: "acme", label: "Acme", companies: [
    { id: companyId, label: "Context company", destination: "/holdings/acme/home", branches: [], departments: [] },
  ] }];
  dependencies.session.mockResolvedValue({ session: { user: { id: userId, name: access.name, email: access.email } } });
  dependencies.access.mockResolvedValue(access);
  dependencies.choices.mockResolvedValue(choices);
  dependencies.narrowChoices.mockResolvedValue(choices);
  const choose = (assignment: WorkAssignment) => selectWorkRole(env.H001_DB, {
    sessionId: minted.sessionId, userId, companyId, assignmentId: assignment.id, assignmentVersion: 1, revision: 0, expiresAt: access.expiresAt,
  }, minted.headers);
  return { access, assignments, choices, choose };
}

it("inspects the original company and returns the same full page with new authority", async () => {
  const f = await fixture(["holding_owner", "employee"]);
  await f.choose(f.assignments[1]);
  const from = "/holdings/acme/people?search=Mali&tab=organization#person-42";
  const state = await accountWorkContext({ from, companyId: f.access.scope.companyId });
  expect(dependencies.access).toHaveBeenCalledWith({ kind: "holding", holdingSlug: "acme" }, { companyId: f.access.scope.companyId });
  expect(state).toMatchObject({ from, status: "ready", canUseWorkspace: true, requiresWorkspaceSelection: false,
    user: { id: f.access.userId }, context: { userId: f.access.userId, companyId: f.access.scope.companyId, assignmentId: f.assignments[1].id, revision: 1 } });
  expect((await readWorkSelection(env.H001_DB, f.access.sessionId, f.access.userId, f.access.scope.companyId, f.access.requestHeaders))?.revision).toBe(1);
});

it("asks for a role in the same workspace without choosing one among multiple grants", async () => {
  const f = await fixture(["holding_owner", "employee"]);
  const state = await accountWorkContext({ from: "/holdings/acme/people", companyId: f.access.scope.companyId });
  expect(state).toMatchObject({ status: "role-required", canUseWorkspace: false, requiresWorkspaceSelection: false, assignmentId: null });
  expect(await readWorkSelection(env.H001_DB, f.access.sessionId, f.access.userId, f.access.scope.companyId, f.access.requestHeaders)).toBeNull();
});

it("offers workspace selection when the saved role belongs to another scope, preserving its revision", async () => {
  const f = await fixture(["employee"]), branchId = crypto.randomUUID();
  await env.H001_DB.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES(?,'branch',?,'Branch',?,?,?)")
    .bind(branchId, branchId, f.access.scope.companyId, f.access.scope.companyId, branchId).run();
  await env.H001_DB.prepare("UPDATE assignments SET scope_kind='branch',scope_node_id=?,branch_id=? WHERE id=?")
    .bind(branchId, branchId, f.assignments[0].id).run();
  Object.assign(f.assignments[0], { scopeKind: "branch", scopeNodeId: branchId, branchId });
  const otherCompany = { id: "another-company", label: "Another company", destination: "/holdings/acme/home", branches: [], departments: [] };
  if (f.choices[0].kind === "holding") f.choices[0].companies.push(otherCompany);
  const branchChoice = { id: branchId, label: "Branch", branches: [{ kind: "branch", id: branchId, label: "Branch", destination: `/holdings/acme/branches/${branchId}/home`, departments: [] }], departments: [] };
  dependencies.narrowChoices.mockResolvedValue([{ kind: "holding", holdingSlug: "acme", label: "Acme", companies: [{ ...branchChoice, id: f.access.scope.companyId }] }]);
  await f.choose(f.assignments[0]);
  const state = await accountWorkContext({ from: "/holdings/acme/people?view=team#list", companyId: f.access.scope.companyId });
  expect(state).toMatchObject({ status: "workspace-required", requiresWorkspaceSelection: true, canUseWorkspace: false, context: null, revision: 1 });
  expect(state.current).toMatchObject({ kind: "holding", companyId: f.access.scope.companyId });
  expect(state.choices[0]).toMatchObject({ companies: [{ id: f.access.scope.companyId, branches: [{ id: branchId }] }, otherCompany] });
  expect(state.choices[0].kind === "holding" && state.choices[0].companies[0].destination).toBeUndefined();
  expect((await readWorkSelection(env.H001_DB, f.access.sessionId, f.access.userId, f.access.scope.companyId, f.access.requestHeaders))?.assignment_id).toBe(f.assignments[0].id);
});

it("offers the new account's workspaces without selecting a company it cannot use at the original URL", async () => {
  const f = await fixture([]);
  const state = await accountWorkContext({ from: "/holdings/acme/people", companyId: f.access.scope.companyId });
  expect(state).toMatchObject({ status: "workspace-required", requiresWorkspaceSelection: true, canUseWorkspace: false, context: null });
  expect(state.choices).toEqual(f.choices);
  expect(await readWorkSelection(env.H001_DB, f.access.sessionId, f.access.userId, f.access.scope.companyId, f.access.requestHeaders)).toBeNull();
});

it("keeps a recovery context when no work role is assigned", async () => {
  const f = await fixture([]);
  dependencies.choices.mockResolvedValue([]);
  const state = await accountWorkContext({ from: "/holdings/acme/people", companyId: f.access.scope.companyId });
  expect(state).toMatchObject({ status: "forbidden", requiresWorkspaceSelection: false, assignments: [], context: null, user: { id: f.access.userId } });
});

it("only initializes an unambiguous role that covers the current workspace", async () => {
  const f = await fixture(["employee"]);
  const state = await accountWorkContext({ from: "/holdings/acme/home", companyId: f.access.scope.companyId });
  expect(state).toMatchObject({ status: "ready", assignmentId: f.assignments[0].id, revision: 1 });
  const audit = await env.H001_DB.prepare("SELECT action FROM audit_events WHERE actor_id=?").bind(f.access.userId).all();
  expect(audit.results).toEqual([{ action: "work.role.select" }]);
});

it("re-resolves account, Company and role before allowing a command under current authority", async () => {
  const db = env.H001_DB;
  const companyA = crypto.randomUUID(), companyB = crypto.randomUUID();
  const userA = crypto.randomUUID(), userB = crypto.randomUUID();
  const sessionA = crypto.randomUUID(), sessionB = crypto.randomUUID();
  const expiresAt = Date.now() + 60_000;
  for (const companyId of [companyA, companyB]) {
    await db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES(?,'company',?,?,?)")
      .bind(companyId, companyId, `Company ${companyId}`, companyId).run();
  }
  async function assignmentsFor(userId: string, companyId: string): Promise<WorkAssignment[]> {
    const assignments: WorkAssignment[] = [];
    for (const role of ["holding_owner", "employee"] as const) {
      const id = crypto.randomUUID();
      await db.prepare("INSERT INTO assignments(id,user_id,role,company_id,modules_json,scope_kind,valid_from,valid_until) VALUES(?,?,?,?,'[]','holding',0,9999999999999)")
        .bind(id, userId, role, companyId).run();
      assignments.push({ id, role, companyId, branchId: null, modules: [], scopeKind: "holding", scopeNodeId: null, version: 1 });
    }
    return assignments;
  }
  const assignmentsA = await assignmentsFor(userA, companyA);
  const assignmentsB = await assignmentsFor(userB, companyB);
  const accessFor = async (userId: string, _sessionId: string, companyId: string, assignments: WorkAssignment[]): Promise<AccountAccessContext> => { const minted = await mintSession(userId); return {
    sessionId: minted.sessionId, userId, expiresAt: minted.expiresAt, name: `Fictional ${userId}`, email: `${userId}@example.test`, requestHeaders: minted.headers,
    scope: { kind: "holding", holdingId: "h001", holdingSlug: "acme", holdingName: "Acme", companyId }, assignments,
  }; };
  const accessA = await accessFor(userA, sessionA, companyA, assignmentsA);
  const accessB = await accessFor(userB, sessionB, companyB, assignmentsB);
  const choicesFor = (companyId: string): WorkspaceChoice[] => [{ kind: "holding", holdingSlug: "acme", label: "Acme", companies: [
    { id: companyId, label: `Company ${companyId}`, destination: "/holdings/acme/home", branches: [], departments: [] },
  ] }];
  let currentAccess = accessA;
  dependencies.session.mockImplementation(async () => ({ session: { user: {
    id: currentAccess.userId, name: currentAccess.name, email: currentAccess.email,
  } } }));
  dependencies.access.mockImplementation(async (_scope: unknown, options?: { companyId?: string }) => {
    if (options?.companyId !== currentAccess.scope.companyId)
      throw new ApiError(403, "FORBIDDEN", "This account cannot use the requested Company.");
    return currentAccess;
  });
  dependencies.choices.mockImplementation(async () => choicesFor(currentAccess.scope.companyId));

  await selectWorkRole(db, { sessionId: accessA.sessionId, userId: userA, companyId: companyA,
    assignmentId: assignmentsA[0].id, assignmentVersion: 1, revision: 0, expiresAt: accessA.expiresAt }, accessA.requestHeaders);
  const originalPage = "/holdings/acme/people?search=Mali&tab=organization#person-42";
  const first = await accountWorkContext({ from: originalPage, companyId: companyA });
  expect(first).toMatchObject({ from: originalPage, status: "ready", context: {
    userId: userA, companyId: companyA, assignmentId: assignmentsA[0].id, revision: 1,
  } });

  // Model the new authenticated identity/session after a switch. The old page
  // still names Company A, which this account cannot open; it must offer B's
  // workspace without reusing A's selected role.
  currentAccess = accessB;
  dependencies.choices.mockResolvedValue(choicesFor(companyB));
  const switchedAccount = await accountWorkContext({ from: originalPage, companyId: companyA });
  expect(switchedAccount).toMatchObject({ from: originalPage, user: { id: userB }, status: "workspace-required",
    canUseWorkspace: false, context: null, assignmentId: null, current: { kind: "holding", companyId: companyA } });
  expect(switchedAccount.choices).toEqual(choicesFor(companyB));
  expect(await readWorkSelection(db, accessB.sessionId, userB, companyA, accessB.requestHeaders)).toBeNull();
  expect(await readWorkSelection(db, accessA.sessionId, userA, companyA, accessA.requestHeaders)).toMatchObject({ assignment_id: assignmentsA[0].id, revision: 1 });

  // Selecting B's Company is a separate explicit context. Multiple eligible
  // roles require a deliberate choice; the native test does not simulate the
  // BetterAuth activation or the Company-switch UI.
  const companyPage = "/holdings/acme/home?from=account-recovery#workspace";
  const companySelected = await accountWorkContext({ from: companyPage, companyId: companyB });
  expect(companySelected).toMatchObject({ from: companyPage, user: { id: userB }, status: "role-required",
    canUseWorkspace: false, context: null, assignmentId: null, current: { kind: "holding", companyId: companyB } });
  expect(await readWorkSelection(db, accessB.sessionId, userB, companyB, accessB.requestHeaders)).toBeNull();

  const roleB = assignmentsB[1];
  await selectWorkRole(db, { sessionId: accessB.sessionId, userId: userB, companyId: companyB,
    assignmentId: roleB.id, assignmentVersion: roleB.version!, revision: companySelected.revision, expiresAt: accessB.expiresAt }, accessB.requestHeaders);
  const current = await accountWorkContext({ from: companyPage, companyId: companyB });
  expect(current).toMatchObject({ from: companyPage, status: "ready", context: {
    userId: userB, companyId: companyB, assignmentId: roleB.id, revision: 1,
  } });

  const commandId = crypto.randomUUID();
  await expect(commitWorkContextCommand(db, {
    userId: userB, companyId: companyB, assignmentId: assignmentsA[0].id, role: assignmentsA[0].role,
    branchId: null, departmentId: null,
    authority: { sessionId: accessB.sessionId, revision: current.revision, assignmentVersion: 1 },
  }, commandId, "context.test.account-company-role-switch", {}, commandId, 1, { id: commandId }, [
    db.prepare("INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES(?,?,'Test','2026-01-01','2026-12-31',0)")
      .bind(commandId, companyB),
  ])).rejects.toMatchObject({ code: "WORK_CONTEXT_CHANGED" });
  expect(await db.prepare("SELECT 1 FROM finance_periods WHERE id=?").bind(commandId).first()).toBeNull();
  expect(await readWorkSelection(db, accessB.sessionId, userB, companyB, accessB.requestHeaders)).toMatchObject({ assignment_id: roleB.id, revision: 1 });
  expect(await readWorkSelection(db, accessA.sessionId, userA, companyA, accessA.requestHeaders)).toMatchObject({ assignment_id: assignmentsA[0].id, revision: 1 });
});

it("uses the login error for an expired session", async () => {
  await fixture([]);
  dependencies.session.mockRejectedValue(new Error("UNAUTHENTICATED"));
  await expect(accountWorkContext({ from: "/holdings/acme/people" })).rejects.toThrow("UNAUTHENTICATED");
  expect(dependencies.access).not.toHaveBeenCalled();
});

it.each(["https://outside.test/holdings/acme/home", "//outside.test/holdings/acme/home", "/api/v1/holdings/acme/people", "/holdings/acme/%2foutside"])("rejects an unsafe page %s before reading context", async from => {
  await expect(accountWorkContext({ from })).rejects.toMatchObject({ code: "INVALID_WORKSPACE", status: 422 });
  expect(dependencies.session).not.toHaveBeenCalled();
});
