import {reservedWorkspaceSlug} from '@erpx/platform-contracts/holding-hosts';
import { readFileSync } from "node:fs";
import { businessRoles } from "@erpx/identity-access-ui/lib/business-roles";
import { moduleRegistry } from "@erpx/platform-catalogue/module-registry";
import { hashPassword } from "better-auth/crypto";
import { getLocalProxy } from "../local/fixtures";
import type { SqlStatement } from "@erpx/platform-runtime-server/adapters/runtime/types";

const mode = process.argv[2] ?? "--preview";
if (!["--preview", "--apply", "--verify"].includes(mode) || process.argv.length > 3) throw new Error("Use --preview, --apply, or --verify.");
const company = "empty-co", branch = "empty-main";
const user = { id: "usr_jesadakorn", name: "Jesadakorn Kirtnu", email: "jesadakorn.kirtnu@gmail.com", password: "12345678" } as const;
const role = "auditor" as const;
const assignmentId = `dev_${user.id}_${company}_${role}`;
const now = Date.UTC(2026, 8, 6, 9, 0, 0), validUntil = Date.UTC(2027, 8, 6, 9, 0, 0);
const allModules = JSON.stringify(moduleRegistry.map(item => item.id));
const modules = JSON.stringify(businessRoles[role]);
const financeTables = ["finance_charts", "finance_accounts", "finance_periods", "finance_parties", "finance_invoices", "finance_payments", "finance_expenses", "finance_bank_transactions", "finance_journals"] as const;
const proxy = await getLocalProxy();
try {
  const path = process.env.ERPX_DATABASE_MANIFEST;
  if (!path) throw new Error("Development database manifest is required.");
  const manifest = JSON.parse(readFileSync(path, "utf8")) as { databases: Record<string, string> };
  for (const key of ["CONTROL_DB", "H001_DB"]) {
    const url = new URL(manifest.databases[key]);
    if (!["127.0.0.1", "localhost"].includes(url.hostname) || !["5432", "49152"].includes(url.port) || !/^\/erpx_dev_[a-z0-9_]+$/.test(url.pathname)) throw new Error("FINANCE_EMPTY_FIXTURE_DEV_DATABASES_ONLY");
  }
  if (proxy.env.ERPX_ENVIRONMENT !== "local") throw new Error("LOCAL_DEVELOPMENT_ONLY");
  const control = proxy.env.CONTROL_DB, db = proxy.env.H001_DB;
  const financeCounts = async () => {
    const counts: Record<string, number> = {};
    for (const table of financeTables) counts[table] = Number((await db.prepare(`SELECT COUNT(*) AS count FROM ${table} WHERE company_id=?`).bind(company).first<{ count: number }>())?.count ?? 0);
    counts.finance_journal_lines = Number((await db.prepare("SELECT COUNT(*) AS count FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id=?").bind(company).first<{ count: number }>())?.count ?? 0);
    return counts;
  };
  const state = async () => ({
    companyNode: await db.prepare("SELECT id,kind,status FROM organization_nodes WHERE id=?").bind(company).first(),
    branchNode: await db.prepare("SELECT id,kind,status FROM organization_nodes WHERE id=?").bind(branch).first(),
    nodes: Number((await db.prepare("SELECT COUNT(*) AS count FROM organization_nodes WHERE company_id=?").bind(company).first<{ count: number }>())?.count ?? 0),
    assignment: await db.prepare("SELECT id,user_id,role,company_id,branch_id,scope_kind,scope_node_id,modules_json,valid_from,valid_until,revoked_at FROM assignments WHERE id=?").bind(assignmentId).first<Record<string, unknown>>(),
    controlUser: await control.prepare('SELECT id FROM "user" WHERE id=?').bind(user.id).first(),
    financeCounts: await financeCounts(),
  });
  const verify = async () => {
    const s = await state();
    const failures: string[] = [];
    if (!s.companyNode || (s.companyNode as { kind: string; status: string }).kind !== "company" || (s.companyNode as { kind: string; status: string }).status !== "active") failures.push("company node");
    if (!s.branchNode || (s.branchNode as { kind: string; status: string }).status !== "active") failures.push("branch node");
    const a = s.assignment as Record<string, unknown> | undefined;
    if (!a) failures.push("auditor assignment missing");
    else {
      if (a.user_id !== user.id || a.role !== role || a.company_id !== company || a.branch_id !== null || a.scope_kind !== "holding" || a.scope_node_id !== null || a.modules_json !== modules || a.revoked_at !== null) failures.push("auditor assignment shape");
      if (Number(a.valid_from) > Date.now() || Number(a.valid_until) <= Date.now()) failures.push("auditor assignment validity");
    }
    if (!s.controlUser) failures.push("control user");
    for (const [table, count] of Object.entries(s.financeCounts)) if (count !== 0) failures.push(`${table}=${count}`);
    return { state: s, failures };
  };
  if (mode === "--verify") {
    const { state: s, failures } = await verify();
    console.log(JSON.stringify({ mode, company, assignmentId, userId: user.id, nodes: s.nodes, financeCounts: s.financeCounts, failures }));
    if (failures.length) throw new Error(`Empty-company fixture incomplete: ${failures.join("; ")}`);
  } else if (mode === "--preview") {
    const s = await state();
    console.log(JSON.stringify({ mode, company, assignmentId, userId: user.id, role, companyExists: Boolean(s.companyNode), nodes: s.nodes, assignmentExists: Boolean(s.assignment), controlUserExists: Boolean(s.controlUser), financeCounts: s.financeCounts }));
  } else {
    const existingUser = await control.prepare('SELECT id,email FROM "user" WHERE id=?').bind(user.id).first<{ id: string; email: string }>();
    if (existingUser && existingUser.email !== user.email) throw new Error("Login identity collision: dev user");
    const controlStatements: SqlStatement[] = [];
    if (!existingUser) {
      controlStatements.push(control.prepare('INSERT INTO "user"(id,name,email,emailVerified,createdAt,updatedAt) VALUES(?,?,?,?,?,1) ON CONFLICT(id) DO NOTHING').bind(user.id, user.name, user.email, now, now));
      controlStatements.push(control.prepare("INSERT INTO account(id,accountId,providerId,issuer,userId,password,createdAt,updatedAt) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING").bind(`acc_${user.id}`, user.id, "credential", "local:credential", user.id, await hashPassword(user.password), now, now));
    }
    controlStatements.push(control.prepare("INSERT INTO principals(id,user_id,display_name,status,created_at) VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING").bind(`pri_${user.id}`, user.id, user.name, "active", now));
    controlStatements.push(control.prepare("INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until,version) VALUES(?,?,?,?,?,?,1) ON CONFLICT DO NOTHING").bind(`platform_${user.id}`, user.id, "platform_admin", allModules, now - 1_000, validUntil));
    await control.batch(controlStatements);
    const nodes: Array<[string, string, string, string | null, string, string | null, string]> = [
      [company, "company", company, null, "Empty Fixture Company", null, "active"],
      [`${company}-hq`, "headquarters", "headquarters", company, "Empty Fixture Company Headquarters", null, "active"],
      [branch, "branch", branch, company, "Empty Main", branch, "active"],
      [`dept:${branch}:operations`, "department", reservedWorkspaceSlug("operations") ? "operations-dept" : "operations", branch, "Empty Main Operations", branch, "active"],
      [`dept:${branch}:finance`, "department", reservedWorkspaceSlug("finance") ? "finance-dept" : "finance", branch, "Empty Main Finance", branch, "active"],
      [`dept:${branch}:people`, "department", reservedWorkspaceSlug("people") ? "people-dept" : "people", branch, "Empty Main People", branch, "active"],
    ];
    const statements: SqlStatement[] = [];
    for (const [id, kind, slug, parent, name, branchId, status] of nodes) {
      const existing = await db.prepare("SELECT kind,company_id,status FROM organization_nodes WHERE id=?").bind(id).first<{ kind: string; company_id: string; status: string }>();
      if (existing && (existing.kind !== kind || existing.company_id !== company || existing.status !== "active")) throw new Error(`Organization node collision: ${id}`);
      if (!existing) statements.push(db.prepare("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES(?,?,?,?,?,?,?,?,1) ON CONFLICT DO NOTHING").bind(id, kind, slug, name, parent, company, branchId, status));
    }
    statements.push(db.prepare("INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES(?,?,?,?,?,?,?,?,1,'holding',NULL) ON CONFLICT DO NOTHING").bind(assignmentId, user.id, role, modules, company, null, now - 1_000, validUntil));
    statements.push(db.prepare("UPDATE assignments SET role=?,modules_json=?,company_id=?,branch_id=NULL,valid_from=?,valid_until=?,revoked_at=NULL,scope_kind='holding',scope_node_id=NULL WHERE id=? AND user_id=?").bind(role, modules, company, now - 1_000, validUntil, assignmentId, user.id));
    statements.push(db.prepare("INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at) VALUES(?,?,?,?,?,?,?,1,?,?) ON CONFLICT DO NOTHING").bind(`${assignmentId}-audit`, assignmentId, "local-demo-seed", "local-demo-seed", "access.role.seed", "assignment", assignmentId, "Fictional empty-company finance fixture for FINANCE-04 B2; zero finance rows.", now));
    await db.batch(statements);
    const { state: s, failures } = await verify();
    console.log(JSON.stringify({ mode, company, assignmentId, userId: user.id, role, nodes: s.nodes, financeCounts: s.financeCounts, failures }));
    if (failures.length) throw new Error(`Empty-company fixture incomplete after apply: ${failures.join("; ")}`);
  }
} finally { await proxy.dispose(); }
