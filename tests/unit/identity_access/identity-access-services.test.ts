import { describe, it, expect, vi } from "vitest";
import { createIdentitySession, createPlatformContext, createRequestedHoldingScope } from "@erpx/identity-access-server/application/authorization";
import { createBetaAccess } from "@erpx/identity-access-server/application/beta-access";
import { createRequirePermission } from "@erpx/identity-access-server/application/permissions";
import { createIamActorFromWork } from "@erpx/identity-access-server/application/iam-context";
import type { IdentitySession, WorkContext } from "@erpx/identity-access-server/domain/authorization";
import type { RoleRevision, PermissionActor } from "@erpx/identity-access-ui/lib/iam";
const error = (status: number, code: string, message: string) => Object.assign(new Error(message), { status, code });
const session: IdentitySession = { session: { id: "session", expiresAt: new Date(5000) }, user: { id: "user", name: "User", email: "user@example.test" } };
const role: RoleRevision = { id: "employee", name: "Employee", companyId: "company", revision: 1, builtIn: true, permissions: [], grantablePermissions: [], scopes: ["holding"], status: "active" };
const iam: NonNullable<PermissionActor["iam"]> = { roleRevision: 1, identityVersion: 0, permissions: [], grantablePermissions: [], principalId: "local:user", personId: null, freshUntil: null };
describe("Identity workspace and principal policies through semantic ports", () => {
    it("builds session origin from actual forwarded evidence and rejects missing sessions", async () => { const authenticate = vi.fn(async () => session); expect((await createIdentitySession({ headers: async () => new Headers({ host: "localhost:3100" }), authenticate })()).session).toBe(session); expect(authenticate).toHaveBeenCalledWith("http://localhost:3100", expect.any(Headers)); await expect(createIdentitySession({ headers: async () => new Headers({ host: "console.example.test" }), authenticate: async () => null })()).rejects.toThrow("UNAUTHENTICATED"); });
    it("enforces platform-session revocation before loading IAM authority", async () => { const authority = vi.fn(async () => iam); await expect(createPlatformContext({ session: async () => ({ session, requestHeaders: new Headers() }), ready: async () => { }, now: () => 1000, error, assignments: async () => [{ id: "platform", role: "platform_admin", modules_json: "[]" }], revoked: async () => true, preference: async () => null, authority })()).rejects.toMatchObject({ code: "SESSION_REVOKED" }); expect(authority).not.toHaveBeenCalled(); });
    it("uses requested department context only with complete trusted header evidence", async () => { expect(await createRequestedHoldingScope({ headers: async () => new Headers({ "x-erpx-workspace-kind": "department", "x-erpx-department-slug": "people" }) })("acme")).toEqual({ kind: "department", holdingSlug: "acme", branchSlug: undefined, departmentSlug: "people" }); });
    it("keeps the beta destination policy independently injectable", async () => { await expect(createBetaAccess({ enabled: async () => true, error })("company", new Headers({ "x-erpx-destination": "finance", "x-erpx-api": "false" }))).rejects.toMatchObject({ code: "BETA_CAPABILITY_UNAVAILABLE" }); expect(await createBetaAccess({ enabled: async () => false, error })("company", new Headers({ "x-erpx-destination": "finance" }))).toBe(false); });
    it("dispatches page permission failures through the framework port", () => { const forbidden = vi.fn<() => never>(() => { throw new Error("page forbidden"); }); expect(() => createRequirePermission({ error, forbidden })({ role: "employee", pageRequest: true }, "iam.manage")).toThrow("page forbidden"); expect(forbidden).toHaveBeenCalledOnce(); });
    it("requires fresh authority before converting a work role into an IAM actor", () => { expect(() => createIamActorFromWork({ error })({ userId: "user" } as WorkContext)).toThrow(expect.objectContaining({ code: "FRESH_MFA_REQUIRED" })); });
});
import { createIamCommand, type IamCommandTransaction } from "@erpx/identity-access-server/application/iam-command";
import type { IamActor } from "@erpx/identity-access-server/domain/iam-actor";
const iamActor: IamActor = { userId: "user", assignmentId: "assignment", role: "holding_owner", companyId: "company", sessionId: "session", holdingId: "h001", scopeKind: "holding", scopeNodeId: null, branchId: null, departmentId: null, platform: false, iam, authority: { revision: 4, assignmentVersion: 1, sessionId: "session" } };
function command() { const tx: IamCommandTransaction<{
    ok: boolean;
}> = { assignment: async () => ({ role: "holding_owner", version: 1 }), active: async () => true, allowed: async () => true, rolePolicy: async () => ({ published_revision: 1, grantable_json: [] }), member: async () => null, directoryIdentity: async () => null, revoked: async () => false, workContext: async () => ({ revision: 4, assignment_id: "assignment", assignment_version: 1 }), receipt: vi.fn(async () => null), recovery: vi.fn(async () => false), perform: vi.fn(async () => ({ ok: true })), freshMfa: vi.fn(async () => { }), recordReceipt: vi.fn(async () => { }), recordAudit: vi.fn(async () => { }) }; const ports = { error, now: () => 1000, digest: () => "digest", transaction: vi.fn(async (_actor: IamActor, run: (transaction: typeof tx) => Promise<{
        ok: boolean;
    }>) => run(tx)) }; return { tx, ports, run: createIamCommand(ports) }; }
describe("Identity command policy inside an owned transaction", () => {
    it("rejects invalid command keys before acquiring a transaction", async () => { const c = command(); await expect(c.run(iamActor, "bad", "role.propose", {}, "iam.manage")).rejects.toMatchObject({ code: "COMMAND_KEY_REQUIRED" }); expect(c.ports.transaction).not.toHaveBeenCalled(); });
    it("checks current session revocation before replaying a receipt", async () => { const c = command(); c.tx.revoked = async () => true; await expect(c.run(iamActor, "command-key", "assignment.revoke", {}, "iam.manage")).rejects.toMatchObject({ code: "SESSION_REVOKED" }); expect(c.tx.receipt).not.toHaveBeenCalled(); expect(c.tx.perform).not.toHaveBeenCalled(); });
    it("rejects a changed published role before command or receipt access", async () => { const c = command(); c.tx.rolePolicy = async () => ({ published_revision: 2, grantable_json: [] }); await expect(c.run(iamActor, "command-key", "assignment.revoke", {}, "iam.manage")).rejects.toMatchObject({ code: "POLICY_CHANGED" }); expect(c.tx.receipt).not.toHaveBeenCalled(); });
    it("rejects stale directory observations inside the same transaction", async () => { const c = command(); c.tx.member = async () => ({ version: 0, status: "active", login_policy: "directory", identity_id: "directory" }); c.tx.directoryIdentity = async () => ({ enabled: true, status: "active", observed_at: -299000 }); await expect(c.run(iamActor, "command-key", "assignment.revoke", {}, "iam.manage")).rejects.toMatchObject({ code: "DIRECTORY_ACCESS_UNAVAILABLE" }); expect(c.tx.perform).not.toHaveBeenCalled(); });
    it("requires the current selected assignment revision before replay", async () => { const c = command(); c.tx.workContext = async () => ({ revision: 3, assignment_id: "assignment", assignment_version: 1 }); await expect(c.run(iamActor, "command-key", "assignment.revoke", {}, "iam.manage")).rejects.toMatchObject({ code: "WORK_CONTEXT_CHANGED" }); expect(c.tx.receipt).not.toHaveBeenCalled(); });
    it("returns an authorized replay without mutation, fresh MFA or duplicate audit", async () => { const c = command(); c.tx.receipt = async () => ({ request_hash: "digest", result: { ok: true } }); expect(await c.run(iamActor, "command-key", "role.propose", {}, "iam.manage")).toEqual({ ok: true }); expect(c.tx.perform).not.toHaveBeenCalled(); expect(c.tx.freshMfa).not.toHaveBeenCalled(); expect(c.tx.recordReceipt).not.toHaveBeenCalled(); expect(c.tx.recordAudit).not.toHaveBeenCalled(); });
    it("rejects a receipt for a different command payload", async () => { const c = command(); c.tx.receipt = async () => ({ request_hash: "other", result: { ok: true } }); await expect(c.run(iamActor, "command-key", "role.propose", {}, "iam.manage")).rejects.toMatchObject({ code: "IDEMPOTENCY_CONFLICT" }); expect(c.tx.perform).not.toHaveBeenCalled(); });
    it("prevents removing the final recovery administrator before recording a receipt", async () => { const c = command(); let reads = 0; c.tx.recovery = async () => reads++ === 0; await expect(c.run(iamActor, "command-key", "assignment.revoke", {}, "iam.manage")).rejects.toMatchObject({ code: "LAST_RECOVERY_ADMINISTRATOR" }); expect(c.tx.perform).toHaveBeenCalledOnce(); expect(c.tx.recordReceipt).not.toHaveBeenCalled(); });
    it("checks sensitive-command MFA after business changes and before receipt or audit", async () => { const c = command(); c.tx.freshMfa = vi.fn(async () => { throw error(403, "FRESH_MFA_REQUIRED", "Verify MFA"); }); await expect(c.run(iamActor, "command-key", "role.propose", {}, "iam.manage")).rejects.toMatchObject({ code: "FRESH_MFA_REQUIRED" }); expect(c.tx.perform).toHaveBeenCalledOnce(); expect(c.tx.recordReceipt).not.toHaveBeenCalled(); expect(c.tx.recordAudit).not.toHaveBeenCalled(); });
    it("records receipt and audit after a successful independent change", async () => { const c = command(); expect(await c.run(iamActor, "command-key", "review.decide", { review: "id" }, "iam.manage")).toEqual({ ok: true }); expect(c.tx.freshMfa).toHaveBeenCalledOnce(); expect(c.tx.recordReceipt).toHaveBeenCalledWith(expect.objectContaining({ operation: "review.decide", digest: "digest" }), { ok: true }, 1000); expect(c.tx.recordAudit).toHaveBeenCalledOnce(); });
});
import { createBeginMfa, createVerifyMfa, createRequireFreshMfa } from "@erpx/identity-access-server/application/mfa";
import { createIamAuthority } from "@erpx/identity-access-server/application/authority";
const mfaActor = { userId: 'user', sessionId: 'session' };
function authority(): Parameters<typeof createIamAuthority>[0] { return { role: async () => role, member: async () => null, person: async () => null, aliases: async () => [], emergency: async () => null, hrAppointment: async () => null, now: () => 1000, error }; }
describe('Identity MFA, principals and emergency access policies', () => {
    it('requires a recent verified session through the native verification port', async () => { const verified = vi.fn(async () => false); await expect(createRequireFreshMfa({ ready: async () => { }, now: () => 400000, isoNow: () => 'timestamp', error, verified })(mfaActor)).rejects.toMatchObject({ code: 'FRESH_MFA_REQUIRED' }); expect(verified).toHaveBeenCalledWith(mfaActor, 100000, 'timestamp'); });
    it('rejects stale sign-in evidence before generating or sealing MFA secrets', async () => { const secret = vi.fn(() => 'secret'); await expect(createBeginMfa({ throttle: async () => { }, enabled: async () => false, sessionCreated: async () => new Date(0).toISOString(), now: () => 400000, error, secret, seal: async (s) => s, enroll: async () => { } })(mfaActor)).rejects.toMatchObject({ code: 'REAUTHENTICATION_REQUIRED' }); expect(secret).not.toHaveBeenCalled(); });
    it('throttles malformed MFA codes before reading enrollment', async () => { const throttle = vi.fn(async () => { }), enrollment = vi.fn(async () => null); await expect(createVerifyMfa({ throttle, enrollment, now: () => 1000, error, open: async (s) => s, matches: () => true, activate: async () => true, verified: async () => { } })(mfaActor, '123')).rejects.toMatchObject({ code: 'MFA_INVALID' }); expect(throttle).toHaveBeenCalledOnce(); expect(enrollment).not.toHaveBeenCalled(); });
    it('rejects the same TOTP counter and concurrent activation before recording freshness', async () => { const verified = vi.fn(async () => { }); await expect(createVerifyMfa({ throttle: async () => { }, enrollment: async () => ({ secret: 'sealed', last_counter: 0 }), now: () => 90000, error, open: async () => 'secret', matches: () => true, activate: async () => false, verified })(mfaActor, '123456')).rejects.toMatchObject({ code: 'MFA_REPLAY' }); expect(verified).not.toHaveBeenCalled(); });
    it('denies suspended and stale directory identities before deriving principal aliases', async () => { const p = authority(); p.member = async () => ({ status: 'active', login_policy: 'directory', version: 1, person_id: null, principal_id: 'dir', enabled: true, observed_at: -299000, connection_status: 'active' }); await expect(createIamAuthority(p)('company', 'user', 'employee')).rejects.toMatchObject({ code: 'DIRECTORY_ACCESS_UNAVAILABLE' }); p.member = async () => ({ status: 'suspended', login_policy: 'local', version: 1, person_id: null, principal_id: 'local', enabled: true, observed_at: 1000, connection_status: 'active' }); await expect(createIamAuthority(p)('company', 'user', 'employee')).rejects.toMatchObject({ code: 'IDENTITY_SUSPENDED' }); });
    it('requires an active emergency elevation and deduplicates approved person aliases', async () => { const p = authority(); p.member = async () => ({ status: 'active', login_policy: 'emergency', version: 2, person_id: 'person', principal_id: 'local:user', enabled: true, observed_at: 1000, connection_status: 'active' }); await expect(createIamAuthority(p)('company', 'user', 'holding_owner', 'session')).rejects.toMatchObject({ code: 'EMERGENCY_ACCESS_REQUIRED' }); p.emergency = async () => ({ expires_at: 5000 }); p.aliases = async () => ['user', 'alias', 'alias']; expect(await createIamAuthority(p)('company', 'user', 'holding_owner', 'session')).toMatchObject({ personUserIds: ['user', 'alias'], emergencyUntil: 5000, identityVersion: 2 }); });
});

it('keeps one fixed POS Stripe holding-assignment role projection for both facts reads', async () => {
    const { readFile } = await import("node:fs/promises");
    const source = await readFile(new URL("../../../modules/identity-access/server/src/adapters/pos-stripe-facts.ts", import.meta.url), "utf8");
    // Lane 825: the TS statement head is retired; both reads plan the one
    // native pc_pos_holding_assignment_role statement instead.
    expect(source).not.toContain("assignmentRoleSql");
    expect(source).not.toContain("holdingAssignmentRoleSql");
    expect(source.split("pc_pos_holding_assignment_role").length - 1).toBe(2);
    expect(source.split("planIdentityStatement(db,HOLDING_ASSIGNMENT_ROLE_KIND,").length - 1).toBe(1);
    expect(source.split("readHoldingAssignmentRole(db,facts)").length - 1).toBe(2);
});

it('keeps one fixed Records active-assignment projection for the TypeScript facts read and the native principal search', async () => {
    const { readFile } = await import("node:fs/promises");
    const source = await readFile(new URL("../../../modules/identity-access/server/src/adapters/records-records-facts.ts", import.meta.url), "utf8");
    const native = await readFile(new URL("../../../modules/identity-access/server/src/adapters/records_principal_search.rs", import.meta.url), "utf8");
    expect(source).toContain("const activeAssignmentSql");
    expect(source.split("SELECT 1 AS ok FROM assignments WHERE user_id=?").length - 1).toBe(1);
    expect(source.split("database.prepare(activeAssignmentSql)").length - 1).toBe(1);
    expect(native).toContain('const ASSIGNMENT_SQL: &str = "SELECT 1 AS ok FROM assignments WHERE user_id=$1');
});

it('keeps one fixed People roster role-authorization projection for both facts reads', async () => {
    const { readFile } = await import("node:fs/promises");
    const source = await readFile(new URL("../../../modules/identity-access/server/src/adapters/people-roster-facts.ts", import.meta.url), "utf8");
    // r14: the roster projection now shares the owner's single role probe literal.
    expect(source).toContain("import { planIdentityControlRead } from \"./native-control-read-plan\";");
    expect(source).not.toContain("SELECT 1 WHERE iam_role_allows(?,?,?)");
    expect(source.split("planIdentityControlRead(\"pc_role_allows_query\"").length - 1).toBe(2);
});

