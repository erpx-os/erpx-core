import { beforeAll, describe, expect, test, vi } from 'vitest';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { PP_RD21_CLOCK_NOW_MS_SQL } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r21-sources';
import { ppRd28SourceExistsByIdSql } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r28-sources';
import { payrollSourceReadScope, peopleSourceReadScope, payrollNotificationTarget, filterPeopleLifecycleWork } from '../../../modules/people-payroll/server/src/adapters/record-purchases';
import { expenseSourceReadScope } from '../../../modules/people-payroll/server/src/adapters/expense-record-purchases';
import { workforceSourceReadScope, filterWorkforceWork } from '../../../modules/people-payroll/server/src/adapters/workforce-record-purchases';
import { assignmentReadSql, currentAssignmentReadScope } from '@erpx/identity-access-server/public/record-source-authority';
import { participantSql } from '@erpx/workflow-server/public/approval-participant-projection';
import { hasPermission } from '@erpx/platform-contracts/permissions';
import { packageClockSql, purchasedCapabilityPredicate } from '@erpx/commercial-server/public/purchased-capability-sql';
import type { CapabilityPurpose } from '@erpx/commercial-server/public/rules/packages';

type Actor = Parameters<typeof payrollSourceReadScope>[1];
type Frag = { where: string; args: unknown[] };
const cap: { kind: string; values: unknown[]; predicate?: string }[] = [];
const handler = vi.hoisted(() => ({ fn: (_k: string, _v: unknown[], _p?: string) => ({ results: [] as unknown[] }) }));
// The participant/source projections borrow the identity control read plan at
// module load; pin that seam to a fixed projection so both the live builders
// and this oracle compose the same borrowed bytes without a native fixture.
vi.mock('../../../modules/identity-access/server/src/adapters/native-control-read-plan', async (importOriginal) => {
  const orig = await importOriginal() as Record<string, unknown>;
  return {
    ...orig,
    identitySourceSql: () => '(SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments)',
    planIdentityControlRead: () => new Promise(() => {}),
  };
});
vi.mock('../../../modules/people-payroll/server/src/adapters/native-people-payroll-read', () => ({
  nativePeoplePayrollReadAll: async (kind: string, values: unknown[], _db: unknown, predicate?: string) => {
    cap.push({ kind, values, predicate });
    return handler.fn(kind, values, predicate);
  },
}));

// Retired TS composition oracle for the three record-purchase scope builders,
// kept here so the Rust-owned JSON contracts stay byte-identical to the
// builders they froze. Borrowed fragments stay live helper calls on both sides.
function expAuthority(actor: Actor, company: string, branch = 'NULL::text', department = 'NULL::text', permission?: string): Frag {
  if (permission && !hasPermission(actor, permission)) return { where: 'FALSE', args: [] };
  const scope = `(SELECT ${company} company_id,${branch} branch_id,${department} department_id) payroll_actor_scope`;
  const assignment = permission ? assignmentReadSql('payroll_actor_scope', permission) : `EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=payroll_actor_scope.company_id AND iam_assignment_active(g.id,${packageClockSql}) AND iam_principal_active(g.user_id,g.company_id,${packageClockSql}) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=payroll_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=payroll_actor_scope.department_id))`;
  return { where: `(SELECT ${assignment} FROM ${scope}) AND (?::text IS NULL OR ${branch}=?) AND (?::text IS NULL OR ${department}=?)`, args: [actor.assignmentId, actor.userId, actor.role, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId] };
}
function expCompanyAuthority(actor: Actor, company: string, permission: string): Frag {
  return actor.branchId || actor.departmentId ? { where: 'FALSE', args: [] } : expAuthority(actor, company, 'NULL::text', 'NULL::text', permission);
}
const payTables = { run: 'hr_payroll_runs', correction: 'hr_payroll_corrections', advance: 'hr_payroll_advances', 'final-pay': 'hr_payroll_final_pay_preparations', payment: 'hr_payment_batches' } as const;
type PayKind = keyof typeof payTables;
const payKinds = Object.keys(payTables) as PayKind[];
function expPayrollSource(actor: Actor, kind: PayKind, id: string, company: string, purchased: boolean) {
  const purchase = purchased ? purchasedCapabilityPredicate('s.company_id', 'people.payroll', 'history', 'payroll_source_clock.now_ms') : 'TRUE';
  let from = `${payTables[kind]} s`, target = 's.id', policy: Frag;
  if (kind === 'advance') {
    from += ' JOIN hr_engagements payroll_engagement ON payroll_engagement.id=s.engagement_id AND payroll_engagement.company_id=s.company_id JOIN hr_people p ON p.id=s.person_id AND p.id=payroll_engagement.person_id AND p.company_id=s.company_id';
    const self = expAuthority(actor, 's.company_id', 'payroll_engagement.branch_id', 'payroll_engagement.department_id'), privileged = expCompanyAuthority(actor, 's.company_id', 'payroll.read');
    policy = { where: `((p.user_id=? AND ${self.where}) OR (${privileged.where}))`, args: [actor.userId, ...self.args, ...privileged.args] };
  } else if (kind === 'final-pay') {
    from += ' JOIN people_preparation_tasks t ON t.id=s.task_id AND t.company_id=s.company_id JOIN hr_engagements e ON e.id=s.engagement_id AND e.company_id=s.company_id JOIN hr_payroll_runs r ON r.id=s.run_id AND r.company_id=s.company_id';
    const documents = expCompanyAuthority(actor, 's.company_id', 'payroll.documents.read'), preparer = expCompanyAuthority(actor, 's.company_id', 'payroll.prepare');
    policy = { where: `t.clearance_type='payroll' AND (t.assignee_id=? OR t.completed_by=?) AND ${documents.where} AND ${preparer.where}`, args: [actor.userId, actor.userId, ...documents.args, ...preparer.args] };
  } else {
    if (kind === 'correction') { from += ' JOIN hr_payroll_runs r ON r.id=s.run_id AND r.company_id=s.company_id'; target = 's.run_id'; }
    if (kind === 'payment') from += ' JOIN hr_payroll_runs r ON r.id=s.source_id AND r.company_id=s.company_id';
    policy = expCompanyAuthority(actor, 's.company_id', kind === 'payment' ? 'payroll.payment.read' : 'payroll.read');
  }
  return { sql: `SELECT ${target} target_id FROM ${from} CROSS JOIN payroll_source_clock WHERE s.id=${id} AND s.company_id=${company}${kind === 'payment' ? " AND s.source_type='payroll'" : ''} AND (${policy.where}) AND ${purchase}`, args: policy.args };
}
function expPayrollVisible(actor: Actor, kinds: readonly PayKind[], id: string, company: string, purchased: boolean) {
  const queries = kinds.map((kind) => expPayrollSource(actor, kind, id, company, purchased));
  return { sql: `WITH payroll_source_clock AS MATERIALIZED ${PP_RD21_CLOCK_NOW_MS_SQL} ${queries.map((q) => q.sql).join(' UNION ALL ')}`, args: queries.flatMap((q) => q.args) };
}
const expActualSource = (id: string) => payKinds.map((kind) => ppRd28SourceExistsByIdSql(payTables[kind], id, kind === 'payment' ? " AND s.source_type='payroll'" : '')).join(' OR ');
function expPayrollBase(actor: Actor, surface: 'records' | 'staff' | 'inbox'): Frag {
  if (surface === 'records') {
    const query = expPayrollVisible(actor, payKinds, 'workspace_records.id', 'workspace_records.company_id', true);
    return { where: `(NOT (module_id='people_payroll' AND (${expActualSource('workspace_records.id')})) OR EXISTS(${query.sql}))`, args: query.args };
  }
  const type = surface === 'staff' ? 'staff_notifications.record_type' : 'e.source_type', id = surface === 'staff' ? 'staff_notifications.record_id' : 'e.source_id', company = surface === 'staff' ? 'staff_notifications.company_id' : 'e.company_id';
  const correction = expPayrollVisible(actor, ['correction'], id, company, true), advance = expPayrollVisible(actor, ['advance'], id, company, true);
  return { where: `(${type} NOT IN ('payroll_correction','payroll_advance') OR (${type}='payroll_correction' AND EXISTS(${correction.sql})) OR (${type}='payroll_advance' AND EXISTS(${advance.sql})))`, args: [...correction.args, ...advance.args] };
}
function expExpense(actor: Actor, surface: 'records' | 'staff' | 'inbox'): Frag {
  const id = surface === 'records' ? 'workspace_records.id' : surface === 'staff' ? 'staff_notifications.record_id' : 'e.source_id', company = surface === 'records' ? 'workspace_records.company_id' : surface === 'staff' ? 'staff_notifications.company_id' : 'e.company_id';
  const actual = (i: string, c: string) => `SELECT claim.* FROM finance_expenses claim WHERE claim.company_id=${c} AND (claim.id=${i} OR EXISTS(SELECT 1 FROM expense_payment_drafts payment WHERE payment.id=${i} AND payment.expense_id=claim.id AND payment.company_id=claim.company_id))`;
  const recordScope: Frag = surface === 'records' ? { where: 'FALSE', args: [] } : { where: 'TRUE', args: [] };
  const current = currentAssignmentReadScope(actor, 'workforce_actor_scope'), purchase = purchasedCapabilityPredicate('expense_source.company_id', 'people.expenses', 'history', 'expense_source_clock.now_ms');
  return { where: `(NOT EXISTS(${actual(id, company)}) OR EXISTS(WITH expense_source_clock AS MATERIALIZED${PP_RD21_CLOCK_NOW_MS_SQL} SELECT 1 FROM (${actual(id, company)}) expense_source CROSS JOIN expense_source_clock CROSS JOIN LATERAL(SELECT expense_source.company_id,expense_source.branch_id,expense_source.department_id) workforce_actor_scope WHERE ${purchase} AND ${current.where} AND ${recordScope.where}))`, args: [...current.args, ...recordScope.args] };
}
function expPayrollScope(actor: Actor, surface: 'records' | 'staff' | 'inbox'): Frag {
  const payroll = expPayrollBase(actor, surface), expenses = expExpense(actor, surface);
  return { where: `(${payroll.where}) AND (${expenses.where})`, args: [...payroll.args, ...expenses.args] };
}
const peopleTables = { person: 'hr_people', engagement: 'hr_engagements', compensation: 'hr_compensation_revisions', lifecycle: 'people_lifecycle_cases', clearance: 'people_preparation_tasks' } as const;
type PeopleKind = keyof typeof peopleTables;
const peopleKinds = Object.keys(peopleTables) as PeopleKind[];
function expBaseActual(id: string) { return peopleKinds.map((kind) => ppRd28SourceExistsByIdSql(peopleTables[kind], id, kind === 'clearance' ? ' AND s.clearance_type IS NOT NULL' : '')).join(' OR '); }
function expBaseSource(actor: Actor, kind: PeopleKind, id: string, company: string, purchased: boolean, work = false) {
  const capability = kind === 'lifecycle' || kind === 'clearance' ? 'people.lifecycle' : 'people.directory';
  let from = `${peopleTables[kind]} s`, branch = 'NULL::text', department = 'NULL::text', policy: Frag;
  if (kind === 'person') from += ' LEFT JOIN LATERAL(SELECT x.branch_id,x.department_id FROM hr_engagements x WHERE x.person_id=s.id AND x.company_id=s.company_id ORDER BY CASE WHEN x.status IN (\'active\',\'onboarding\',\'suspended\') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) people_engagement ON TRUE';
  else if (kind === 'compensation') from += ' JOIN hr_engagements people_engagement ON people_engagement.id=s.engagement_id';
  else if (kind === 'lifecycle') from += ' JOIN hr_engagements people_engagement ON people_engagement.id=s.engagement_id AND people_engagement.company_id=s.company_id';
  else if (kind === 'clearance') from += ' JOIN people_lifecycle_cases c ON c.id=s.case_id AND c.company_id=s.company_id JOIN hr_engagements people_engagement ON people_engagement.id=c.engagement_id AND people_engagement.company_id=c.company_id';
  if (kind === 'engagement') { branch = 's.branch_id'; department = 's.department_id'; } else { branch = 'people_engagement.branch_id'; department = 'people_engagement.department_id'; }
  const ownerCompany = kind === 'compensation' ? 'people_engagement.company_id' : 's.company_id';
  if (kind === 'compensation') {
    const reader = expAuthority(actor, ownerCompany, branch, department, 'people.compensation.read'), payroll = expAuthority(actor, ownerCompany, branch, department, 'people.compensation.payroll');
    policy = { where: `((${reader.where}) OR (${payroll.where}))`, args: [...reader.args, ...payroll.args] };
  } else if (kind === 'clearance') {
    const required: Record<string, string | undefined> = { hr: 'people.manage', handover: undefined, equipment: undefined, directory: 'iam.directory.manage', payroll: 'payroll.prepare', finance: 'finance.write' };
    const scopes = Object.entries(required).map(([k, permission]) => { const access = ['payroll', 'finance', 'directory'].includes(k) && Boolean(actor.branchId || actor.departmentId) ? { where: 'FALSE', args: [] } : expAuthority(actor, ownerCompany, branch, department, permission); return { where: `(s.clearance_type='${k}' AND ${access.where})`, args: access.args }; });
    const hr = expAuthority(actor, ownerCompany, branch, department, 'people.manage');
    policy = work ? { where: `s.clearance_type IS NOT NULL AND ((s.assignee_id=? AND (${scopes.map((s) => s.where).join(' OR ')})) OR (${hr.where}) OR (${scopes.filter((_s, index) => Object.values(required)[index] !== undefined).map((s) => s.where).join(' OR ')}))`, args: [actor.userId, ...scopes.flatMap((s) => s.args), ...hr.args, ...scopes.filter((_s, index) => Object.values(required)[index] !== undefined).flatMap((s) => s.args)] } : { where: `s.clearance_type IS NOT NULL AND (s.assignee_id=? OR s.completed_by=?) AND (${scopes.map((s) => s.where).join(' OR ')})`, args: [actor.userId, actor.userId, ...scopes.flatMap((s) => s.args)] };
  } else if (work && kind === 'lifecycle') {
    const hr = expAuthority(actor, ownerCompany, branch, department, 'people.manage'), it = expAuthority(actor, ownerCompany, branch, department, 'iam.read');
    policy = { where: `((${hr.where}) OR (${it.where}))`, args: [...hr.args, ...it.args] };
  } else policy = expAuthority(actor, ownerCompany, branch, department, 'people.manage');
  const purchase = purchased ? purchasedCapabilityPredicate(ownerCompany, capability, 'history', 'people_source_clock.now_ms') : 'TRUE';
  return { sql: `SELECT s.id target_id FROM ${from} CROSS JOIN people_source_clock WHERE s.id=${id} AND ${ownerCompany}=${company} AND (${policy.where}) AND ${purchase}`, args: policy.args, policy };
}
function expBaseVisible(actor: Actor, kinds: readonly PeopleKind[], id: string, company: string, purchased: boolean, work = false) {
  const queries = kinds.map((kind) => expBaseSource(actor, kind, id, company, purchased, work));
  return { sql: `WITH people_source_clock AS MATERIALIZED${PP_RD21_CLOCK_NOW_MS_SQL} ${queries.map((q) => q.sql).join(' UNION ALL ')}`, args: queries.flatMap((q) => q.args) };
}
function expPeopleScope(actor: Actor, surface: 'records' | 'staff' | 'inbox'): Frag {
  if (surface === 'records') {
    const visible = expBaseVisible(actor, peopleKinds, 'workspace_records.id', 'workspace_records.company_id', true);
    return { where: `(NOT(module_id='people_payroll' AND (${expBaseActual('workspace_records.id')})) OR EXISTS(${visible.sql}))`, args: visible.args };
  }
  const type = surface === 'staff' ? 'staff_notifications.record_type' : 'e.source_type', id = surface === 'staff' ? 'staff_notifications.record_id' : 'e.source_id', company = surface === 'staff' ? 'staff_notifications.company_id' : 'e.company_id', visible = expBaseVisible(actor, ['clearance'], id, company, true);
  return { where: `(${type}<>'retirement_clearance' OR EXISTS(${visible.sql}))`, args: visible.args };
}
function expPeopleWork(actor: Actor, ids: readonly string[]) {
  const now = 'people_source_clock.now_ms';
  const lifecycle = expBaseSource(actor, 'lifecycle', 'people_work_input.id', 'people_work_input.company_id', true, true);
  const clearance = expBaseSource(actor, 'clearance', 'people_work_input.id', 'people_work_input.company_id', true, true);
  lifecycle.sql = lifecycle.sql.replace('SELECT s.id target_id', `SELECT s.id target_id,CASE WHEN s.kind IN ('offboarding','suspend') THEN ${purchasedCapabilityPredicate('s.company_id', 'people.lifecycle', 'settle-existing', now)} ELSE ${purchasedCapabilityPredicate('s.company_id', 'people.lifecycle', 'new-work', now)} END can_act`);
  clearance.sql = clearance.sql.replace('SELECT s.id target_id', `SELECT s.id target_id,${purchasedCapabilityPredicate('s.company_id', 'people.lifecycle', 'settle-existing', now)} can_act`);
  const foundation = expAuthority(actor, 's.company_id', 'COALESCE(p.branch_id,ce.branch_id)', 'COALESCE(p.department_id,ce.department_id)', 'iam.read'), hr = expAuthority(actor, 's.company_id', 'COALESCE(p.branch_id,ce.branch_id)', 'COALESCE(p.department_id,ce.department_id)', 'people.manage'), organization = expAuthority(actor, 's.company_id', 'COALESCE(p.branch_id,ce.branch_id)', 'COALESCE(p.department_id,ce.department_id)', 'organization.manage'), review = expCompanyAuthority(actor, 's.company_id', 'iam.review'), directory = expCompanyAuthority(actor, 's.company_id', 'iam.read');
  const foundationHistory = purchasedCapabilityPredicate('s.company_id', 'foundation.identity', 'history', now), foundationSettle = purchasedCapabilityPredicate('s.company_id', 'foundation.identity', 'settle-existing', now), lifecycleHistory = purchasedCapabilityPredicate('s.company_id', 'people.lifecycle', 'history', now), lifecycleNew = purchasedCapabilityPredicate('s.company_id', 'people.lifecycle', 'new-work', now);
  const preparation = `SELECT s.id target_id,CASE WHEN s.case_id IS NULL THEN ${foundationSettle} WHEN c.kind IN ('offboarding','suspend') THEN ${purchasedCapabilityPredicate('s.company_id', 'people.lifecycle', 'settle-existing', now)} ELSE ${lifecycleNew} END can_act FROM people_preparation_tasks s LEFT JOIN people_lifecycle_cases c ON c.id=s.case_id AND c.company_id=s.company_id LEFT JOIN organization_positions p ON p.id=s.position_id AND p.company_id=s.company_id LEFT JOIN hr_engagements ce ON ce.id=c.engagement_id AND ce.company_id=c.company_id CROSS JOIN people_source_clock WHERE s.id=people_work_input.id AND s.company_id=people_work_input.company_id AND s.clearance_type IS NULL AND ((s.case_id IS NULL AND ${foundationHistory}) OR (c.id IS NOT NULL AND ${lifecycleHistory})) AND ((${foundation.where}) OR (${hr.where}) OR (${organization.where}))`;
  const reviews = `SELECT s.id target_id,CASE WHEN c.kind IN ('offboarding','suspend') THEN ${purchasedCapabilityPredicate('s.company_id', 'people.lifecycle', 'settle-existing', now)} ELSE ${lifecycleNew} END can_act FROM iam_reviews s JOIN people_lifecycle_cases c ON c.id=s.payload->>'caseId' AND c.company_id=s.company_id CROSS JOIN people_source_clock WHERE s.id=people_work_input.id AND s.company_id=people_work_input.company_id AND s.kind LIKE 'people.lifecycle.%' AND ${review.where} AND ${lifecycleHistory}`;
  const operations = `SELECT s.id target_id,${foundationSettle} can_act FROM people_directory_operations s CROSS JOIN people_source_clock WHERE s.id=people_work_input.id AND s.company_id=people_work_input.company_id AND ${directory.where} AND ${foundationHistory}`;
  const manageWork = hasPermission(actor, 'people.manage'), iamWork = hasPermission(actor, 'iam.read');
  const kind = manageWork ? (iamWork ? 'people_payroll_rd_people_work_source_manage_auth_iam_auth_frag' : 'people_payroll_rd_people_work_source_manage_auth_iam_denied_frag') : (iamWork ? 'people_payroll_rd_people_work_source_manage_denied_iam_auth_frag' : 'people_payroll_rd_people_work_source_manage_denied_iam_denied_frag');
  return {
    kind,
    values: [JSON.stringify([...new Set(ids)]), actor.companyId, ...lifecycle.args, ...clearance.args, ...foundation.args, ...hr.args, ...organization.args, ...review.args, ...directory.args],
    predicate: [clearance.sql, preparation, reviews, operations].join(' UNION ALL '),
  };
}
const wfTables = { time: 'hr_time_entries', leave: 'leave_requests', overtime: 'overtime_requests' } as const;
type WfKind = keyof typeof wfTables;
const wfKinds = Object.keys(wfTables) as WfKind[];
function expWfSource(actor: Actor, kind: WfKind, id: string, company: string, purchased = true) {
  const leave = kind === 'leave', time = kind === 'time', scope = time ? 'workforce_engagement' : 'workforce_native', current = currentAssignmentReadScope(actor, 'workforce_actor_scope');
  let policy: Frag;
  if (time) {
    const permissions = (['people.time.manage', 'people.compensation.read', 'people.compensation.payroll'] as const).map((permission) => currentAssignmentReadScope(actor, 'workforce_actor_scope', permission));
    policy = { where: `(workforce_person.user_id=? OR workforce_native.submitted_by=? OR ${permissions.map((p) => `(${p.where})`).join(' OR ')})`, args: [actor.userId, actor.userId, ...permissions.flatMap((p) => p.args)] };
  } else if (leave) {
    const evidence = currentAssignmentReadScope(actor, 'workforce_actor_scope', 'leave.evidence.read');
    policy = { where: `(workforce_native.created_by=? OR workforce_native.decided_by=? OR ${participantSql('leave', 'workforce_native', '?', '?')} OR ${participantSql('leave_cancellation', 'workforce_native', '?', '?')} OR (${evidence.where}))`, args: [actor.userId, actor.userId, actor.userId, actor.assignmentId, actor.userId, actor.assignmentId, ...evidence.args] };
  } else policy = { where: `(workforce_native.created_by=? OR ${participantSql('overtime', 'workforce_native', '?', '?')})`, args: [actor.userId, actor.userId, actor.assignmentId] };
  const state = time ? 'workforce_native.status' : 'workforce_native.state';
  const purchase = (purpose: CapabilityPurpose) => purchased ? purchasedCapabilityPredicate('workforce_native.company_id', 'people.workforce', purpose, 'workforce_source_clock.now_ms') : 'TRUE';
  const canAct = time ? `CASE WHEN workforce_native.status='submitted' AND workforce_native.submitted_by<>? AND workforce_person.user_id<>? THEN ${purchase('settle-existing')} ELSE ${purchase('new-work')} END` : `CASE WHEN workforce_native.state IN ('draft','rejected') THEN ${purchase('new-work')} ELSE ${purchase('settle-existing')} END`;
  return {
    sql: `SELECT workforce_native.id,workforce_native.company_id,${scope}.branch_id,${scope}.department_id,${state} state,${canAct} can_act,jsonb_build_object('source',to_jsonb(workforce_native),'engagement',to_jsonb(workforce_engagement),'person',jsonb_build_object('id',workforce_person.id,'companyId',workforce_person.company_id,'userId',workforce_person.user_id,'status',workforce_person.status,'mergedIntoId',workforce_person.merged_into_id))::text image
 FROM ${wfTables[kind]} workforce_native ${leave ? 'LEFT JOIN employees legacy ON legacy.id=workforce_native.employee_id AND legacy.company_id=workforce_native.company_id' : ''}
 LEFT JOIN hr_engagements workforce_engagement ON workforce_engagement.id=workforce_native.engagement_id AND workforce_engagement.company_id=workforce_native.company_id
 LEFT JOIN hr_people workforce_person ON workforce_person.id=${leave ? 'COALESCE(workforce_native.person_id,workforce_engagement.person_id,legacy.person_id)' : 'workforce_engagement.person_id'} AND workforce_person.company_id=workforce_native.company_id
 CROSS JOIN workforce_source_clock CROSS JOIN LATERAL(SELECT workforce_native.company_id,${scope}.branch_id,${scope}.department_id)workforce_actor_scope
 WHERE workforce_native.id=${id} AND workforce_native.company_id=${company} AND ${leave ? '(workforce_native.engagement_id IS NULL OR workforce_engagement.id IS NOT NULL) AND (workforce_person.id IS NOT NULL OR legacy.id IS NOT NULL)' : 'workforce_engagement.id IS NOT NULL AND workforce_person.id IS NOT NULL'}
 AND (?::text IS NULL OR ${scope}.branch_id=?) AND (?::text IS NULL OR ${scope}.department_id=?) AND (${current.where}) AND (${policy.where}) AND ${purchase('history')}`,
    args: [...(time ? [actor.userId, actor.userId] : []), actor.branchId, actor.branchId, actor.departmentId, actor.departmentId, ...current.args, ...policy.args],
    purpose: time ? `CASE WHEN workforce_native.status='submitted' AND workforce_native.submitted_by<>? AND workforce_person.user_id<>? THEN 'settle-existing' ELSE 'new-work' END` : `CASE WHEN workforce_native.state IN ('draft','rejected') THEN 'new-work' ELSE 'settle-existing' END`,
    current, policy,
  };
}
function expWfQueries(actor: Actor, selected: WfKind[], id: string, company: string, purchased = true) {
  const values = selected.map((kind) => expWfSource(actor, kind, id, company, purchased));
  return { sql: `WITH workforce_source_clock AS MATERIALIZED${PP_RD21_CLOCK_NOW_MS_SQL} ${values.map((v) => v.sql).join(' UNION ALL ')}`, args: values.flatMap((v) => v.args) };
}
function expWfActual(id: string) { return wfKinds.map((kind) => `EXISTS(SELECT 1 FROM ${wfTables[kind]} actual_workforce WHERE actual_workforce.id=${id})`).join(' OR '); }
async function expWfScope(actor: Actor, surface: 'records' | 'staff' | 'inbox'): Promise<Frag> {
  const { rosterNotificationReadScope } = await import('../../../modules/people-payroll/server/src/adapters/roster-notification-purchases');
  const id = surface === 'records' ? 'workspace_records.id' : surface === 'staff' ? 'staff_notifications.record_id' : 'e.source_id', company = surface === 'records' ? 'workspace_records.company_id' : surface === 'staff' ? 'staff_notifications.company_id' : 'e.company_id';
  if (surface === 'records') {
    const visible = expWfQueries(actor, wfKinds, id, company);
    return { where: `(NOT(module_id='people_payroll' AND (${expWfActual(id)})) OR EXISTS(${visible.sql}))`, args: visible.args };
  }
  const roster = rosterNotificationReadScope(actor, surface);
  const type = surface === 'staff' ? 'staff_notifications.record_type' : 'e.source_type', leave = expWfQueries(actor, ['leave'], id, company), overtime = expWfQueries(actor, ['overtime'], id, company), time = expWfQueries(actor, ['time'], id, company);
  return { where: `(${type} NOT IN ('leave','leave_cancellation','overtime','time_entry') OR (${type} IN ('leave','leave_cancellation') AND EXISTS(${leave.sql})) OR (${type}='overtime' AND EXISTS(${overtime.sql})) OR (${type}='time_entry' AND EXISTS(${time.sql}))) AND ${roster.where}`, args: [...leave.args, ...overtime.args, ...time.args, ...roster.args] };
}
const ALL_PERMS = ['payroll.read', 'payroll.documents.read', 'payroll.prepare', 'payroll.payment.read', 'people.compensation.read', 'people.compensation.payroll', 'people.manage', 'iam.read', 'iam.review', 'iam.directory.manage', 'organization.manage', 'people.time.manage', 'leave.evidence.read', 'finance.write'];
const AUTH = { sessionId: 's1', assignmentId: 'a1', companyId: 'co1', userId: 'u1', revision: 3, assignmentVersion: 7 };
const IAM = { hrAppointmentVersion: 5, roleRevision: 11, queuedAssignmentVersion: 9, identityVersion: 13, emergencyUntil: 99 };
const BASE = { companyId: 'co1', userId: 'u1', branchId: 'b1', departmentId: 'd1', assignmentId: 'a1', role: 'manager', holdingId: 'h1' };
const ACTORS = [
  { ...BASE },
  { ...BASE, departmentId: null },
  { ...BASE, branchId: null },
  { ...BASE, branchId: null, departmentId: null },
  { ...BASE, branchId: '', departmentId: '' },
  { ...BASE, authority: AUTH },
  { ...BASE, iam: IAM },
  { ...BASE, authority: AUTH, iam: IAM },
  { ...BASE, branchId: null, departmentId: null, authority: AUTH, iam: IAM },
  { ...BASE, permissions: ALL_PERMS },
  { ...BASE, iam: { permissions: [] } },
  { ...BASE, branchId: null, departmentId: null, authority: AUTH, iam: IAM, permissions: ALL_PERMS },
  { ...BASE, role: 'admin' },
  { ...BASE, role: 'employee' },
] as unknown as Actor[];
const DB = {} as never;
const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('People Payroll read-tail r72 record purchase scopes', () => {
  beforeAll(() => {
    process.env.ERPX_PEOPLE_PACKAGE_ENFORCEMENT = 'enforced';
    process.env.ERPX_ENVIRONMENT = 'local';
    if (!process.env.ERPX_DATABASE_MANIFEST) {
      const manifest = join(mkdtempSync(join(tmpdir(), 'erpx-r72-')), 'databases.json');
      writeFileSync(manifest, JSON.stringify({ version: 1, databases: { CONTROL_DB: 'postgresql://control_app:secret@127.0.0.1:5432/erpx_dev_control', CONTROL_READ_DB: 'postgresql://control_read:secret@127.0.0.1:5432/erpx_dev_control', H001_DB: 'postgresql://h001_app:secret@127.0.0.1:5432/erpx_dev_h001', H001_READ_DB: 'postgresql://h001_read:secret@127.0.0.1:5432/erpx_dev_h001' }, slots: [{ id: 'h001', write: 'H001_DB', read: 'H001_READ_DB', files: 'H001_FILES' }] }));
      process.env.ERPX_DATABASE_MANIFEST = manifest;
    }
    process.env.BETTER_AUTH_SECRET ??= 'test-secret-private-local-fixtures-only-2026';
  });
  test('payroll, people, expense and workforce scopes render byte-identical to the retired composition', async () => {
    for (const actor of ACTORS) {
      for (const surface of ['records', 'staff', 'inbox'] as const) {
        expect(await payrollSourceReadScope(DB, actor, surface), `payroll ${surface}`).toEqual(expPayrollScope(actor, surface));
        expect(await peopleSourceReadScope(DB, actor, surface), `people ${surface}`).toEqual(expPeopleScope(actor, surface));
        expect(await expenseSourceReadScope(DB, actor, surface), `expense ${surface}`).toEqual(expExpense(actor, surface));
        expect(await workforceSourceReadScope(DB, actor, surface), `workforce ${surface}`).toEqual(await expWfScope(actor, surface));
      }
    }
  });
  test('payroll notification target keeps its native kind and bind order', async () => {
    handler.fn = () => ({ results: [{ target: 't1' }] });
    for (const actor of ACTORS) {
      for (const kind of ['correction', 'advance'] as const) {
        cap.length = 0;
        await payrollNotificationTarget(DB, actor, kind, 'pid1');
        const privileged = !actor.branchId && !actor.departmentId && hasPermission(actor, 'payroll.read');
        const readKind = kind === 'correction' ? (privileged ? 'people_payroll_rd_payroll_notification_correction_authorized' : 'people_payroll_rd_payroll_notification_correction_denied') : (privileged ? 'people_payroll_rd_payroll_notification_advance_authorized' : 'people_payroll_rd_payroll_notification_advance_denied');
        expect(cap).toHaveLength(1);
        expect(cap[0]!.kind).toBe(readKind);
        expect(cap[0]!.values).toEqual(['pid1', actor.companyId, ...expPayrollVisible(actor, [kind], 'payroll_input.id', 'payroll_input.company_id', true).args]);
      }
    }
  });
  test('people work source predicate and binds stay byte-identical', async () => {
    handler.fn = () => ({ results: [] });
    for (const actor of ACTORS) {
      cap.length = 0;
      await filterPeopleLifecycleWork(DB, actor, [{ type: 'people_lifecycle', id: 'w1' } as never]);
      const exp = expPeopleWork(actor, ['w1']);
      expect(cap, 'peoplework').toHaveLength(1);
      expect(cap[0]!.kind).toBe(exp.kind);
      expect(cap[0]!.values).toEqual(exp.values);
      expect(cap[0]!.predicate).toBe(exp.predicate);
    }
  });
  test('workforce fragment reads keep their native kinds and bind order', async () => {
    handler.fn = () => ({ results: [null] });
    for (const actor of ACTORS) {
      for (const kind of ['leave', 'overtime'] as const) {
        cap.length = 0;
        await filterWorkforceWork(DB, actor, [{ type: kind, id: 'f1' } as never]).catch(() => []);
        const src0 = expWfSource(actor, kind, 'workforce_input.id', 'workforce_input.company_id', true);
        const call = cap.find((c) => c.values[0] === 'f1' && (c.values as unknown[]).length === 1 + 1 + src0.args.length && JSON.stringify(c.values.slice(2)) === JSON.stringify(src0.args));
        expect(call, `workforce ${kind}`).toBeDefined();
        expect(call!.predicate).toBe(`${src0.current.where}) AND (${src0.policy.where}`);
      }
    }
  });
  test('adapters carry no statement token and import their JSON contracts', () => {
    for (const [file, contract] of [['record-purchases.ts', 'record-purchase-sources.json'], ['expense-record-purchases.ts', 'expense-record-purchase-sources.json'], ['workforce-record-purchases.ts', 'workforce-record-purchase-sources.json']] as const) {
      expect(src(file), file).not.toContain('SELECT ');
      expect(src(file), file).toContain(`from './${contract}'`);
      expect(src(file), file).not.toContain('PP_RD21_CLOCK_NOW_MS_SQL');
    }
    expect(src('record-purchases.ts')).not.toContain('PP_RD24_TARGET_ID_SQL');
    expect(src('expense-record-purchases.ts')).toContain('expenseRecordScopeIds');
  });
});
