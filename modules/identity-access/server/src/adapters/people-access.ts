import "server-only";
import {planIdentityControlRead, planIdentityStatement} from "./native-control-read-plan";
import { createHash } from "node:crypto";
import type { PoolClient } from "pg";
import type { PeopleAccessSnapshot, AccessSubject, AccessOrganization, ExternalTeam, PeopleRelationshipsSnapshot } from "@erpx/identity-access-ui/lib/people-access";
import { permissionCatalog, hasPermission } from "@erpx/platform-contracts/permissions";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { transactionDatabase, type PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import { executeNativeQuery } from "@erpx/platform-runtime-server/public/native-plan";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { runtimeEnv } from "../../../../../platform/runtime/server/src/public/runtime";
import { internalAccessPeople } from "@erpx/people-payroll-server/public/iam-subject-facts";
import { accessUnitFacts } from "@erpx/organization-server/public/iam-unit-facts";
import type { IamActor } from "@erpx/identity-access-server/domain/iam-actor";
import { assertCompanyScope } from "@erpx/identity-access-server/public/iam-context";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";

/**
 * People access reads plus the direct-invitation acceptance guard.
 *
 * Preview/apply writes for relationships, accounts, roles, grants, invitations
 * and withdrawal are owned by the native Rust Identity Access service
 * (`public/people_grants.ts` and `public/people_access.ts`); this module keeps
 * only the snapshot readers still called by the SSR presenters
 * (`presentation-context-queries.ts`). Delete it when those presenters read
 * through the native snapshot route instead.
 */
const hash = (value: unknown) => createHash("sha256").update(JSON.stringify(value)).digest("hex");
const json = <T,>(value: T | string): T => typeof value === "string" ? JSON.parse(value) : value;
function authorize(actor: IamActor, write = false, relationships = false) {
  if (actor.platform) throw new ApiError(403, "COMPANY_SCOPE_REQUIRED", "Select a Company workspace for People access.");
  assertCompanyScope(actor);
  requirePermission(actor, relationships ? write ? "people.relationships.manage" : "people.relationships.read" : write ? "iam.access.apply" : "iam.read");
}
type ExternalSubjectRow = Omit<AccessSubject, "expiresAt"> & { expiresAt: number | string | null };
type RoleRow = { id: string; name: string; builtIn: boolean; revision: number; permissions: string | string[]; grantable: string | string[]; scopes: string | string[] };
type AssignmentRow = { id: string; userId: string; roleId: string; scopeKind: string; scopeNodeId: string | null; validUntil: number | string; version: number; active: boolean };
type ParentAssignmentRow = { valid_until: number | string | null };
type MemberRow = { person_id: string | null; user_id: string; login_policy: string | null };
type InternalSubjectRow = { id: string; status: string; user_id: string; name: string; email: string; person_id: string | null; version: number };
async function snapshot(client: PoolClient, actor: IamActor): Promise<PeopleAccessSnapshot> {
  const db = transactionDatabase(client), company = actor.companyId;
  const [internal, units, organizations, teams, external, roles, assignments, parent, members, internalSubjects] = await Promise.all([
    internalAccessPeople(db, company), accessUnitFacts(db, company),
    planIdentityStatement(db,'pc_people_access_external_orgs',[company]).all<AccessOrganization>().then(r=>({rows:r.results})),
    planIdentityStatement(db,'pc_people_access_external_teams',[company]).all<ExternalTeam>().then(r=>({rows:r.results})),
    planIdentityStatement(db,'pc_people_access_external_subjects',[company]).all<ExternalSubjectRow>().then(r=>({rows:r.results})),
    planIdentityStatement(db,'pc_people_access_roles',[company]).all<RoleRow>().then(r=>({rows:r.results})),
    planIdentityStatement(db,'pc_people_access_assignments',[Date.now(), company]).all<AssignmentRow>().then(r=>({rows:r.results})),
    planIdentityStatement(db,'pc_people_access_parent_assignment',[actor.assignmentId, company]).all<ParentAssignmentRow>().then(r=>({rows:r.results})),
    planIdentityStatement(db,'pc_people_access_members',[company]).all<MemberRow>().then(r=>({rows:r.results})),
    planIdentityStatement(db,'pc_people_access_internal_subjects',[company]).all<InternalSubjectRow>().then(r=>({rows:r.results})),
  ]);
  const ceiling = actor.iam?.grantablePermissions ?? [];
  const availableRoles = roles.rows.map(r => ({ ...r, permissions:json<string[]>(r.permissions),grantable:json<string[]>(r.grantable),scopes:json<string[]>(r.scopes) }));
  const employees: AccessSubject[] = internal.map(p => ({ ...p, id: `employee:${p.personId}`, kind: "internal", organizationId: null, teamId: null, sponsorPersonId: null, expiresAt: null, version: 0, status: internalSubjects.rows.find(s => s.id === `employee:${p.personId}`)?.status ?? p.status }));
  const subjects: AccessSubject[] = [...employees, ...external.rows.map(p => ({ ...p, expiresAt: p.expiresAt == null ? null : Number(p.expiresAt) }))];
  for (const account of internalSubjects.rows.filter(s => !s.person_id && !subjects.some(p => p.userId && p.userId === s.user_id))) {
    subjects.push({ id: account.id, name: account.name, email: account.email, kind: "unclassified", userId: account.user_id, personId: null, departmentId: null, organizationId: null, teamId: null, sponsorPersonId: null, expiresAt: null, status: account.status, version: account.version });
  }
  for (const subject of subjects) {
    subject.classification = subject.kind === "internal" ? "employee" : subject.kind;
    subject.linkedUserIds = [...new Set([...(subject.userId ? [subject.userId] : []), ...internal.filter(p => subject.personId && p.personId === subject.personId && p.userId).map(p => p.userId!), ...members.rows.filter(m => subject.personId && m.person_id === subject.personId).map(m => m.user_id)])].sort();
    subject.accountSource = subject.userId ? members.rows.find(m => m.user_id === subject.userId)?.login_policy === "directory" ? "directory" : "local" : null;
  }
  const missingUsers = [...new Set([...assignments.rows.map(a => a.userId), ...members.rows.map(m => m.user_id)])].filter(userId => !subjects.some(s => s.linkedUserIds?.includes(userId)));
  if (missingUsers.length) {
    const env = await runtimeEnv();
    const accounts = (await planIdentityStatement(env.CONTROL_DB, 'pc_user_ids_name_email_json', [JSON.stringify(missingUsers)]).all<{id:string;name:string;email:string}>()).results;
    for (const account of accounts) {
      const personId = members.rows.find(m => m.user_id === account.id)?.person_id ?? null, employee = employees.find(p => p.personId === personId);
      subjects.push({ id: `account:${hash([company, account.id]).slice(0, 40)}`, name: account.name, email: account.email, userId: account.id, personId, kind: employee ? "internal" : "unclassified", classification: employee ? "employee" : "unclassified", linkedUserIds: [account.id], accountSource: members.rows.find(m => m.user_id === account.id)?.login_policy === "directory" ? "directory" : "local", departmentId: employee?.departmentId ?? null, organizationId: null, teamId: null, sponsorPersonId: null, expiresAt: null, status: "active", version: 0 });
    }
  }
  return {
    subjects,
    organizations: organizations.rows, teams: teams.rows, units,
    roles: availableRoles.filter(r => [...r.permissions, ...r.grantable].every(p => ceiling.includes(p)) && !r.permissions.includes("company.owner") && !r.permissions.includes("iam.recovery")).map(r => ({ id:r.id,name:r.name,builtIn:r.builtIn,revision:r.revision,permissions:r.permissions,grantablePermissions:r.grantable,scopes:r.scopes })),
    permissions: permissionCatalog.filter(p => p.availability === "live" && p.namespace === "customer" && ceiling.includes(p.id) && !["company.owner", "iam.recovery"].includes(p.id)).map(p => ({ id: p.id, label: p.label })),
    assignments: assignments.rows.map(a => ({ ...a, validUntil: Number(a.validUntil) })),
    canApply: hasPermission(actor, "iam.access.apply"), authorizingUntil: Number(parent.rows[0]?.valid_until ?? 0),
  };
}
function relationshipsOnly(data: PeopleAccessSnapshot, actor: IamActor): PeopleRelationshipsSnapshot {
  return { subjects: data.subjects, organizations: data.organizations, teams: data.teams, units: data.units, canManage: hasPermission(actor, "people.relationships.manage") };
}
export async function peopleRelationshipsSnapshot(db: PostgresDatabase, actor: IamActor) {
  authorize(actor, false, true);
  return relationshipsOnly(await readSnapshot(db, actor), actor);
}
export async function peopleAccessSnapshot(db: PostgresDatabase, actor: IamActor) {
  authorize(actor);
  return readSnapshot(db, actor);
}
async function readSnapshot(db: PostgresDatabase, actor: IamActor) {
  const client = await db.pool.connect();
  const control = async (kind: string) => executeNativeQuery(client, await planIdentityControlRead(kind, []));
  try { await control("pc_begin_repeatable_read_only"); const result = await snapshot(client, actor); await control("pc_commit"); return result; }
  catch (error) { await control("pc_rollback").catch(() => {}); throw error; } finally { client.release(); }
}
