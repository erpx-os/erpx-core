import { env, applyMigrations } from "../../support/runtime-env";
import { beforeAll, beforeEach, describe, expect, it } from "vitest";
import { assertion } from "@erpx/workflow-server/public/command-assertions";
import { commitWorkflowCommand } from "../../support/helpers/native-workflow-commit";
import type { SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import type { CommandActor } from "@erpx/workflow-server/domain/commands";

// DB-backed proof that nativeWorkflowCommit plans the REAL identity guard
// descriptors (work-context locks/assertions, IAM authority guard, assignment
// guard) into real Statements and reaches PostgresDatabase.batch exactly
// once. Unit tests mock the identity modules wholesale and their fake
// databases never enforce the real batch `instanceof Statement` check, so
// this family only becomes reachable coverage against PostgreSQL.
const actor: CommandActor = {
  userId: "operator",
  assignmentId: "grant",
  role: "sales_operator",
  companyId: "company",
  branchId: null,
  departmentId: null,
  authority: { sessionId: "sess-1", revision: 1, assignmentVersion: 3 },
  iam: {
    queuedAssignmentVersion: 3,
    roleRevision: 2,
    identityVersion: 7,
    permissions: [],
    grantablePermissions: [],
    principalId: "principal-1",
    personId: null,
    emergencyUntil: null,
    freshUntil: null,
  },
};

describe("Native workflow commit with real identity guards", () => {
  beforeAll(async () => {
    await applyMigrations(env.H001_DB, env.STAFF_TEST_MIGRATIONS);
    await env.H001_DB.exec("CREATE TABLE business_fixture(id TEXT PRIMARY KEY,version BIGINT,amount BIGINT)");
  });

  beforeEach(async () => {
    await env.H001_DB.exec(`
      DELETE FROM command_assertions;
      TRUNCATE command_receipts,assignments,audit_events,outbox_events,business_fixture,active_work_contexts,iam_roles,iam_members,iam_revoked_sessions CASCADE;
      INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES('company','company','command-company','Command company','company') ON CONFLICT DO NOTHING;
      INSERT INTO iam_roles(company_id,id,name,published_revision,status) VALUES('company','sales_operator','Sales operator',2,'active');
      INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,scopes_json,created_by,created_at) VALUES('company','sales_operator',2,'[]','[\"holding\"]','operator',0);
      INSERT INTO assignments(id,user_id,role,revoked_at,valid_from,valid_until,company_id,scope_kind,scope_node_id,modules_json,version) VALUES('grant','operator','sales_operator',NULL,0,9999999999999,'company','holding',NULL,'[]',3);
      INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES('sess-1','operator','company','grant',3,1,9999999999999,0);
      INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES('company','operator','principal-1','active','local',7);
      INSERT INTO business_fixture VALUES('order',1,0);
    `);
  });

  function command(key: string, expectedVersion = 1, amount = 25) {
    const db = env.H001_DB;
    return commitWorkflowCommand(db, actor, key, "sales.update", { expectedVersion, amount }, "order", expectedVersion + 1, { id: "order", version: expectedVersion + 1 }, [
      assertion(db, key, "version", "EXISTS(SELECT 1 FROM business_fixture WHERE id='order' AND version=?)", [expectedVersion]),
      db.prepare("UPDATE business_fixture SET version=version+1,amount=amount+? WHERE id='order'").bind(amount),
    ]);
  }

  it("plans every identity guard into one real PostgresDatabase.batch and commits", async () => {
    const db = env.H001_DB;
    const calls: SqlStatement[][] = [];
    const original = db.batch.bind(db);
    const restore = () => { db.batch = original; };
    db.batch = async (statements: SqlStatement[]) => { calls.push([...statements]); return original(statements); };
    try {
      await expect(command("guard-family-key-1")).resolves.toEqual({ id: "order", version: 2 });
    } finally { restore(); }
    // One batch for the whole family; the real batch rejects anything that
    // is not a Statement bound to this database, so reaching COMMIT here
    // proves every identity descriptor was planned into a real Statement.
    expect(calls).toHaveLength(1);
    const statements = calls[0];
    expect(statements).toHaveLength(12);
    const sqls: string[] = [];
    for (const statement of statements) {
      const sql = (statement as { sql?: unknown }).sql;
      expect(typeof sql).toBe("string");
      expect((statement as { database?: unknown }).database).toBe(db);
      if (typeof sql === "string") sqls.push(sql);
    }
    // 4 assertion inserts from identity guards (work-context, assignment
    // version, IAM current authority, assignment) + 1 owner version guard.
    expect(sqls.filter(sql => sql.startsWith("INSERT INTO command_assertions"))).toHaveLength(5);
    expect(sqls.filter(sql => sql.includes("FOR UPDATE"))).toHaveLength(1);
    expect(sqls.filter(sql => sql.includes("FOR SHARE"))).toHaveLength(1);
    expect(sqls.filter(sql => sql.startsWith("INSERT INTO command_receipts"))).toHaveLength(1);
    expect(await db.prepare("SELECT version,amount FROM business_fixture").first()).toEqual({ version: 2, amount: 25 });
    for (const table of ["command_receipts", "audit_events", "outbox_events"])
      expect(await db.prepare(`SELECT COUNT(*) n FROM ${table}`).first()).toEqual({ n: 1 });
    expect(await db.prepare("SELECT COUNT(*) n FROM command_assertions WHERE command_id='guard-family-key-1'").first()).toEqual({ n: 0 });
  });

  it("allows only one of two competing commits at the same version, guards live", async () => {
    const results = await Promise.allSettled([command("guard-race-key-a"), command("guard-race-key-b")]);
    expect(results.filter(result => result.status === "fulfilled")).toHaveLength(1);
    expect(results.filter(result => result.status === "rejected")).toHaveLength(1);
    expect(await env.H001_DB.prepare("SELECT version,amount FROM business_fixture").first()).toEqual({ version: 2, amount: 25 });
    for (const table of ["command_receipts", "audit_events", "outbox_events"])
      expect(await env.H001_DB.prepare(`SELECT COUNT(*) n FROM ${table}`).first()).toEqual({ n: 1 });
  });

  it("rejects the whole batch when the work-context revision moved before commit", async () => {
    await env.H001_DB.prepare("UPDATE active_work_contexts SET revision=2 WHERE session_id='sess-1'").run();
    await expect(command("guard-stale-key-1")).rejects.toMatchObject({ status: 409 });
    expect(await env.H001_DB.prepare("SELECT version,amount FROM business_fixture").first()).toEqual({ version: 1, amount: 0 });
    expect(await env.H001_DB.prepare("SELECT COUNT(*) n FROM command_receipts").first()).toEqual({ n: 0 });
  });
});
