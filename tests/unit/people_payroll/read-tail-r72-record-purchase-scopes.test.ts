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
import { expensePaymentCancellations, expensePaymentTreasurySql } from '../../../modules/people-payroll/server/src/adapters/expense-payment-cancellation-sources';
import { commercialOwnerProjectionSources } from '../../../modules/people-payroll/server/src/adapters/commercial-owner-projection-sources';
import { organizationChannelEngagementSql } from '../../../modules/people-payroll/server/src/adapters/organization-channel-member-projection';
import { technologyRestorationAssignmentProjection } from '../../../modules/people-payroll/server/src/adapters/technology-provisioning-projection';
import { recordAttachmentVersionSteps } from '@erpx/files-server/public/record-version-receipts';
import { hospitalityOwnerProjectionSources as identityAssignSources } from '@erpx/identity-access-server/public/hospitality-owner-projection-sources';
import { hospitalityOwnerProjectionSources as workflowAssignSources } from '@erpx/workflow-server/public/hospitality-owner-projection-sources';
import { organizationChannelAssignmentSql } from '@erpx/identity-access-server/public/organization-channel-assignment-projection';

type Actor = Parameters<typeof payrollSourceReadScope>[1];
type Frag = { where: string; args: unknown[] };
const cap: { kind: string; values: unknown[]; predicate?: string }[] = [];
const handler = vi.hoisted(() => ({ fn: (_k: string, _v: unknown[], _p?: string) => ({ results: [] as unknown[] }) }));
async function stubFragmentSql(kind: string, values: readonly unknown[] = []): Promise<string> {
  const literals: Record<string, string> = {
    wf_native_frag_select_head: 'SELECT ',
    wf_native_frag_approval_index: '(SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1)',
    wf_native_frag_order_fulfilled_head: "WHEN d.state='fulfilled' AND EXISTS(SELECT 1 ",
    wf_native_frag_payroll_payment_batch_head: "(SELECT CASE status WHEN 'draft' THEN 'payment_draft' WHEN 'approved' THEN 'payment_approved' WHEN 'exported' THEN 'payment_exported' WHEN 'partially_settled' THEN 'payment_partially_settled' WHEN 'settled' THEN 'payment_settled' ELSE 'posted' END ",
    wf_native_frag_payroll_cancellation_from: 'FROM (SELECT "company_id","kind","record_id","version","defaults_revision","steps_json","created_at" FROM flow_routes) f',
    wf_native_frag_people_lifecycle_from: 'FROM (SELECT "command_id","operation","actor_id","request_hash","record_id","result_json","created_at","authority_json" FROM command_receipts) command_receipts',
    wf_native_frag_finance_source_revision: "(SELECT count(*) FROM command_receipts WHERE authority_json::jsonb->>'companyId'=? AND (operation LIKE 'finance.%' OR operation LIKE 'commerce.%' OR operation LIKE 'expense.%' OR operation LIKE 'pms.%' OR operation LIKE 'people.payroll.%') AND operation NOT LIKE 'finance.ai.%' AND operation NOT LIKE 'expense.ai.%')",
  };
  const projections: Record<string, string> = {
    approval_decisions: 'SELECT "id","instance_id","step_id","action","actor_user_id","previous_approver_user_id","approver_user_id","reason","reviewed_version","command_id","created_at","authority_json","insertion_order" FROM approval_decisions',
    approval_instances: 'SELECT "id","company_id","branch_id","department_id","record_type","record_id","phase","cycle","requester_user_id","assignee_user_id","state","current_step","blocked_reason","version","created_at","updated_at","insertion_order" FROM approval_instances',
    approval_steps: 'SELECT "id","instance_id","ordinal","approver_user_id","authority","state","approver_pool_json","required_role","stage","route_snapshot_json" FROM approval_steps',
    audit_events: 'SELECT "id","command_id","actor_id","assignment_id","action","record_type","record_id","record_version","purpose","created_at","authority_json" FROM audit_events',
  };
  const [a, b, c, d, e] = values as string[];
  switch (kind) {
    case 'wf_native_frag_projection': return projections[a];
    case 'wf_native_frag_approver_union': return a === 'step'
      ? "SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))"
      : "SELECT approver_user_id UNION SELECT value FROM erpx_json_each(COALESCE(approver_pool_json,'[]'))";
    case 'wf_native_frag_table_exists_guard': return `EXISTS(SELECT 1 FROM ${a} WHERE ${b}`;
    case 'wf_native_frag_expense_policy_exists': return `EXISTS(SELECT 1 FROM approval_steps s JOIN approval_instances i ON i.id=s.instance_id WHERE i.record_type='expense' AND i.record_id=d.id AND i.company_id=d.company_id AND s.ordinal=${literals.wf_native_frag_approval_index} AND jsonb_exists(s.route_snapshot_json::jsonb,'departmentPolicyVersion'))`;
    case 'wf_native_frag_participant': return `EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='${a}' AND ai.record_id=${b}.id AND ai.company_id=${b}.company_id AND EXISTS(SELECT 1 FROM (${d}) participant WHERE iam_same_person(participant.user_id,${c},ai.company_id))${e})`;
    case 'wf_native_frag_participant_role_check': return ` AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 ${a} WHERE aa.id=${b} AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id)))`;
    default: {
      const literal = literals[kind];
      if (!literal) throw new Error(`unstubbed fragment kind ${kind}`);
      return literal;
    }
  }
}
vi.mock('../../../modules/workflow/server/src/adapters/native-workflow-read', () => ({
  nativeWorkflowReadAll: vi.fn(async () => []),
  nativeWorkflowReadFirst: vi.fn(async () => null),
  nativeWorkflowFragmentSql: stubFragmentSql,
}));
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
// FU-C3 people-payroll cutover: live scopes now plan predicates through the
// async native client; answer it with the frozen sync builder so this
// oracle keeps asserting byte-identical composition (finance precedent).
vi.mock('@erpx/commercial-server/adapters/native-owner-read', async () => {
  const builder = await import('@erpx/commercial-server/adapters/purchased-capability-sql');
  return {
    nativeCommercialCapabilityPredicate: async (company: string, capability: string, purpose: Parameters<typeof builder.purchasedCapabilityPredicate>[2], now: string) =>
      builder.purchasedCapabilityPredicate(company, capability, purpose, now),
  };
});

// Retired TS composition oracle for the three record-purchase scope builders,
// kept here so the Rust-owned JSON contracts stay byte-identical to the
// builders they froze. Borrowed fragments stay live helper calls on both sides.
async function expAuthority(actor: Actor, company: string, branch = 'NULL::text', department = 'NULL::text', permission?: string): Promise<Frag> {
  if (permission && !hasPermission(actor, permission)) return { where: 'FALSE', args: [] };
  const scope = `(SELECT ${company} company_id,${branch} branch_id,${department} department_id) payroll_actor_scope`;
  const assignment = permission ? await assignmentReadSql('payroll_actor_scope', permission) : `EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=payroll_actor_scope.company_id AND iam_assignment_active(g.id,${packageClockSql}) AND iam_principal_active(g.user_id,g.company_id,${packageClockSql}) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=payroll_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=payroll_actor_scope.department_id))`;
  return { where: `(SELECT ${assignment} FROM ${scope}) AND (?::text IS NULL OR ${branch}=?) AND (?::text IS NULL OR ${department}=?)`, args: [actor.assignmentId, actor.userId, actor.role, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId] };
}
async function expCompanyAuthority(actor: Actor, company: string, permission: string): Promise<Frag> {
  return actor.branchId || actor.departmentId ? { where: 'FALSE', args: [] } : expAuthority(actor, company, 'NULL::text', 'NULL::text', permission);
}
const payTables = { run: 'hr_payroll_runs', correction: 'hr_payroll_corrections', advance: 'hr_payroll_advances', 'final-pay': 'hr_payroll_final_pay_preparations', payment: 'hr_payment_batches' } as const;
type PayKind = keyof typeof payTables;
const payKinds = Object.keys(payTables) as PayKind[];
async function expPayrollSource(actor: Actor, kind: PayKind, id: string, company: string, purchased: boolean) {
  const purchase = purchased ? purchasedCapabilityPredicate('s.company_id', 'people.payroll', 'history', 'payroll_source_clock.now_ms') : 'TRUE';
  let from = `${payTables[kind]} s`, target = 's.id', policy: Frag;
  if (kind === 'advance') {
    from += ' JOIN hr_engagements payroll_engagement ON payroll_engagement.id=s.engagement_id AND payroll_engagement.company_id=s.company_id JOIN hr_people p ON p.id=s.person_id AND p.id=payroll_engagement.person_id AND p.company_id=s.company_id';
    const self = await expAuthority(actor, 's.company_id', 'payroll_engagement.branch_id', 'payroll_engagement.department_id'), privileged = await expCompanyAuthority(actor, 's.company_id', 'payroll.read');
    policy = { where: `((p.user_id=? AND ${self.where}) OR (${privileged.where}))`, args: [actor.userId, ...self.args, ...privileged.args] };
  } else if (kind === 'final-pay') {
    from += ' JOIN people_preparation_tasks t ON t.id=s.task_id AND t.company_id=s.company_id JOIN hr_engagements e ON e.id=s.engagement_id AND e.company_id=s.company_id JOIN hr_payroll_runs r ON r.id=s.run_id AND r.company_id=s.company_id';
    const documents = await expCompanyAuthority(actor, 's.company_id', 'payroll.documents.read'), preparer = await expCompanyAuthority(actor, 's.company_id', 'payroll.prepare');
    policy = { where: `t.clearance_type='payroll' AND (t.assignee_id=? OR t.completed_by=?) AND ${documents.where} AND ${preparer.where}`, args: [actor.userId, actor.userId, ...documents.args, ...preparer.args] };
  } else {
    if (kind === 'correction') { from += ' JOIN hr_payroll_runs r ON r.id=s.run_id AND r.company_id=s.company_id'; target = 's.run_id'; }
    if (kind === 'payment') from += ' JOIN hr_payroll_runs r ON r.id=s.source_id AND r.company_id=s.company_id';
    policy = await expCompanyAuthority(actor, 's.company_id', kind === 'payment' ? 'payroll.payment.read' : 'payroll.read');
  }
  return { sql: `SELECT ${target} target_id FROM ${from} CROSS JOIN payroll_source_clock WHERE s.id=${id} AND s.company_id=${company}${kind === 'payment' ? " AND s.source_type='payroll'" : ''} AND (${policy.where}) AND ${purchase}`, args: policy.args };
}
async function expPayrollVisible(actor: Actor, kinds: readonly PayKind[], id: string, company: string, purchased: boolean) {
  const queries = await Promise.all(kinds.map((kind) => expPayrollSource(actor, kind, id, company, purchased)));
  return { sql: `WITH payroll_source_clock AS MATERIALIZED ${PP_RD21_CLOCK_NOW_MS_SQL} ${queries.map((q) => q.sql).join(' UNION ALL ')}`, args: queries.flatMap((q) => q.args) };
}
const expActualSource = (id: string) => payKinds.map((kind) => ppRd28SourceExistsByIdSql(payTables[kind], id, kind === 'payment' ? " AND s.source_type='payroll'" : '')).join(' OR ');
async function expPayrollBase(actor: Actor, surface: 'records' | 'staff' | 'inbox'): Promise<Frag> {
  if (surface === 'records') {
    const query = await expPayrollVisible(actor, payKinds, 'workspace_records.id', 'workspace_records.company_id', true);
    return { where: `(NOT (module_id='people_payroll' AND (${expActualSource('workspace_records.id')})) OR EXISTS(${query.sql}))`, args: query.args };
  }
  const type = surface === 'staff' ? 'staff_notifications.record_type' : 'e.source_type', id = surface === 'staff' ? 'staff_notifications.record_id' : 'e.source_id', company = surface === 'staff' ? 'staff_notifications.company_id' : 'e.company_id';
  const correction = await expPayrollVisible(actor, ['correction'], id, company, true), advance = await expPayrollVisible(actor, ['advance'], id, company, true);
  return { where: `(${type} NOT IN ('payroll_correction','payroll_advance') OR (${type}='payroll_correction' AND EXISTS(${correction.sql})) OR (${type}='payroll_advance' AND EXISTS(${advance.sql})))`, args: [...correction.args, ...advance.args] };
}
async function expExpense(actor: Actor, surface: 'records' | 'staff' | 'inbox'): Promise<Frag> {
  const id = surface === 'records' ? 'workspace_records.id' : surface === 'staff' ? 'staff_notifications.record_id' : 'e.source_id', company = surface === 'records' ? 'workspace_records.company_id' : surface === 'staff' ? 'staff_notifications.company_id' : 'e.company_id';
  const actual = (i: string, c: string) => `SELECT claim.* FROM finance_expenses claim WHERE claim.company_id=${c} AND (claim.id=${i} OR EXISTS(SELECT 1 FROM expense_payment_drafts payment WHERE payment.id=${i} AND payment.expense_id=claim.id AND payment.company_id=claim.company_id))`;
  const recordScope: Frag = surface === 'records' ? { where: 'FALSE', args: [] } : { where: 'TRUE', args: [] };
  const current = await currentAssignmentReadScope(actor, 'workforce_actor_scope'), purchase = purchasedCapabilityPredicate('expense_source.company_id', 'people.expenses', 'history', 'expense_source_clock.now_ms');
  return { where: `(NOT EXISTS(${actual(id, company)}) OR EXISTS(WITH expense_source_clock AS MATERIALIZED${PP_RD21_CLOCK_NOW_MS_SQL} SELECT 1 FROM (${actual(id, company)}) expense_source CROSS JOIN expense_source_clock CROSS JOIN LATERAL(SELECT expense_source.company_id,expense_source.branch_id,expense_source.department_id) workforce_actor_scope WHERE ${purchase} AND ${current.where} AND ${recordScope.where}))`, args: [...current.args, ...recordScope.args] };
}
async function expPayrollScope(actor: Actor, surface: 'records' | 'staff' | 'inbox'): Promise<Frag> {
  const payroll = await expPayrollBase(actor, surface), expenses = await expExpense(actor, surface);
  return { where: `(${payroll.where}) AND (${expenses.where})`, args: [...payroll.args, ...expenses.args] };
}
const peopleTables = { person: 'hr_people', engagement: 'hr_engagements', compensation: 'hr_compensation_revisions', lifecycle: 'people_lifecycle_cases', clearance: 'people_preparation_tasks' } as const;
type PeopleKind = keyof typeof peopleTables;
const peopleKinds = Object.keys(peopleTables) as PeopleKind[];
function expBaseActual(id: string) { return peopleKinds.map((kind) => ppRd28SourceExistsByIdSql(peopleTables[kind], id, kind === 'clearance' ? ' AND s.clearance_type IS NOT NULL' : '')).join(' OR '); }
async function expBaseSource(actor: Actor, kind: PeopleKind, id: string, company: string, purchased: boolean, work = false) {
  const capability = kind === 'lifecycle' || kind === 'clearance' ? 'people.lifecycle' : 'people.directory';
  let from = `${peopleTables[kind]} s`, branch = 'NULL::text', department = 'NULL::text', policy: Frag;
  if (kind === 'person') from += ' LEFT JOIN LATERAL(SELECT x.branch_id,x.department_id FROM hr_engagements x WHERE x.person_id=s.id AND x.company_id=s.company_id ORDER BY CASE WHEN x.status IN (\'active\',\'onboarding\',\'suspended\') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) people_engagement ON TRUE';
  else if (kind === 'compensation') from += ' JOIN hr_engagements people_engagement ON people_engagement.id=s.engagement_id';
  else if (kind === 'lifecycle') from += ' JOIN hr_engagements people_engagement ON people_engagement.id=s.engagement_id AND people_engagement.company_id=s.company_id';
  else if (kind === 'clearance') from += ' JOIN people_lifecycle_cases c ON c.id=s.case_id AND c.company_id=s.company_id JOIN hr_engagements people_engagement ON people_engagement.id=c.engagement_id AND people_engagement.company_id=c.company_id';
  if (kind === 'engagement') { branch = 's.branch_id'; department = 's.department_id'; } else { branch = 'people_engagement.branch_id'; department = 'people_engagement.department_id'; }
  const ownerCompany = kind === 'compensation' ? 'people_engagement.company_id' : 's.company_id';
  if (kind === 'compensation') {
    const reader = await expAuthority(actor, ownerCompany, branch, department, 'people.compensation.read'), payroll = await expAuthority(actor, ownerCompany, branch, department, 'people.compensation.payroll');
    policy = { where: `((${reader.where}) OR (${payroll.where}))`, args: [...reader.args, ...payroll.args] };
  } else if (kind === 'clearance') {
    const required: Record<string, string | undefined> = { hr: 'people.manage', handover: undefined, equipment: undefined, directory: 'iam.directory.manage', payroll: 'payroll.prepare', finance: 'finance.write' };
    const scopes = await Promise.all(Object.entries(required).map(async ([k, permission]) => { const access = ['payroll', 'finance', 'directory'].includes(k) && Boolean(actor.branchId || actor.departmentId) ? { where: 'FALSE', args: [] } : await expAuthority(actor, ownerCompany, branch, department, permission); return { where: `(s.clearance_type='${k}' AND ${access.where})`, args: access.args }; }));
    const hr = await expAuthority(actor, ownerCompany, branch, department, 'people.manage');
    policy = work ? { where: `s.clearance_type IS NOT NULL AND ((s.assignee_id=? AND (${scopes.map((s) => s.where).join(' OR ')})) OR (${hr.where}) OR (${scopes.filter((_s, index) => Object.values(required)[index] !== undefined).map((s) => s.where).join(' OR ')}))`, args: [actor.userId, ...scopes.flatMap((s) => s.args), ...hr.args, ...scopes.filter((_s, index) => Object.values(required)[index] !== undefined).flatMap((s) => s.args)] } : { where: `s.clearance_type IS NOT NULL AND (s.assignee_id=? OR s.completed_by=?) AND (${scopes.map((s) => s.where).join(' OR ')})`, args: [actor.userId, actor.userId, ...scopes.flatMap((s) => s.args)] };
  } else if (work && kind === 'lifecycle') {
    const hr = await expAuthority(actor, ownerCompany, branch, department, 'people.manage'), it = await expAuthority(actor, ownerCompany, branch, department, 'iam.read');
    policy = { where: `((${hr.where}) OR (${it.where}))`, args: [...hr.args, ...it.args] };
  } else policy = await expAuthority(actor, ownerCompany, branch, department, 'people.manage');
  const purchase = purchased ? purchasedCapabilityPredicate(ownerCompany, capability, 'history', 'people_source_clock.now_ms') : 'TRUE';
  return { sql: `SELECT s.id target_id FROM ${from} CROSS JOIN people_source_clock WHERE s.id=${id} AND ${ownerCompany}=${company} AND (${policy.where}) AND ${purchase}`, args: policy.args, policy };
}
async function expBaseVisible(actor: Actor, kinds: readonly PeopleKind[], id: string, company: string, purchased: boolean, work = false) {
  const queries = await Promise.all(kinds.map((kind) => expBaseSource(actor, kind, id, company, purchased, work)));
  return { sql: `WITH people_source_clock AS MATERIALIZED${PP_RD21_CLOCK_NOW_MS_SQL} ${queries.map((q) => q.sql).join(' UNION ALL ')}`, args: queries.flatMap((q) => q.args) };
}
async function expPeopleScope(actor: Actor, surface: 'records' | 'staff' | 'inbox'): Promise<Frag> {
  if (surface === 'records') {
    const visible = await expBaseVisible(actor, peopleKinds, 'workspace_records.id', 'workspace_records.company_id', true);
    return { where: `(NOT(module_id='people_payroll' AND (${expBaseActual('workspace_records.id')})) OR EXISTS(${visible.sql}))`, args: visible.args };
  }
  const type = surface === 'staff' ? 'staff_notifications.record_type' : 'e.source_type', id = surface === 'staff' ? 'staff_notifications.record_id' : 'e.source_id', company = surface === 'staff' ? 'staff_notifications.company_id' : 'e.company_id', visible = await expBaseVisible(actor, ['clearance'], id, company, true);
  return { where: `(${type}<>'retirement_clearance' OR EXISTS(${visible.sql}))`, args: visible.args };
}
async function expPeopleWork(actor: Actor, ids: readonly string[]) {
  const now = 'people_source_clock.now_ms';
  const lifecycle = await expBaseSource(actor, 'lifecycle', 'people_work_input.id', 'people_work_input.company_id', true, true);
  const clearance = await expBaseSource(actor, 'clearance', 'people_work_input.id', 'people_work_input.company_id', true, true);
  lifecycle.sql = lifecycle.sql.replace('SELECT s.id target_id', `SELECT s.id target_id,CASE WHEN s.kind IN ('offboarding','suspend') THEN ${purchasedCapabilityPredicate('s.company_id', 'people.lifecycle', 'settle-existing', now)} ELSE ${purchasedCapabilityPredicate('s.company_id', 'people.lifecycle', 'new-work', now)} END can_act`);
  clearance.sql = clearance.sql.replace('SELECT s.id target_id', `SELECT s.id target_id,${purchasedCapabilityPredicate('s.company_id', 'people.lifecycle', 'settle-existing', now)} can_act`);
  const foundation = await expAuthority(actor, 's.company_id', 'COALESCE(p.branch_id,ce.branch_id)', 'COALESCE(p.department_id,ce.department_id)', 'iam.read'), hr = await expAuthority(actor, 's.company_id', 'COALESCE(p.branch_id,ce.branch_id)', 'COALESCE(p.department_id,ce.department_id)', 'people.manage'), organization = await expAuthority(actor, 's.company_id', 'COALESCE(p.branch_id,ce.branch_id)', 'COALESCE(p.department_id,ce.department_id)', 'organization.manage'), review = await expCompanyAuthority(actor, 's.company_id', 'iam.review'), directory = await expCompanyAuthority(actor, 's.company_id', 'iam.read');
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
async function expWfSource(actor: Actor, kind: WfKind, id: string, company: string, purchased = true) {
  const leave = kind === 'leave', time = kind === 'time', scope = time ? 'workforce_engagement' : 'workforce_native', current = await currentAssignmentReadScope(actor, 'workforce_actor_scope');
  let policy: Frag;
  if (time) {
    const permissions = await Promise.all((['people.time.manage', 'people.compensation.read', 'people.compensation.payroll'] as const).map((permission) => currentAssignmentReadScope(actor, 'workforce_actor_scope', permission)));
    policy = { where: `(workforce_person.user_id=? OR workforce_native.submitted_by=? OR ${permissions.map((p) => `(${p.where})`).join(' OR ')})`, args: [actor.userId, actor.userId, ...permissions.flatMap((p) => p.args)] };
  } else if (leave) {
    const evidence = await currentAssignmentReadScope(actor, 'workforce_actor_scope', 'leave.evidence.read');
    const leaveParticipant = await participantSql('leave', 'workforce_native', '?', '?'), leaveCancellationParticipant = await participantSql('leave_cancellation', 'workforce_native', '?', '?');
    policy = { where: `(workforce_native.created_by=? OR workforce_native.decided_by=? OR ${leaveParticipant} OR ${leaveCancellationParticipant} OR (${evidence.where}))`, args: [actor.userId, actor.userId, actor.userId, actor.assignmentId, actor.userId, actor.assignmentId, ...evidence.args] };
  } else { const overtimeParticipant = await participantSql('overtime', 'workforce_native', '?', '?'); policy = { where: `(workforce_native.created_by=? OR ${overtimeParticipant})`, args: [actor.userId, actor.userId, actor.assignmentId] }; }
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
async function expWfQueries(actor: Actor, selected: WfKind[], id: string, company: string, purchased = true) {
  const values = await Promise.all(selected.map((kind) => expWfSource(actor, kind, id, company, purchased)));
  return { sql: `WITH workforce_source_clock AS MATERIALIZED${PP_RD21_CLOCK_NOW_MS_SQL} ${values.map((v) => v.sql).join(' UNION ALL ')}`, args: values.flatMap((v) => v.args) };
}
function expWfActual(id: string) { return wfKinds.map((kind) => `EXISTS(SELECT 1 FROM ${wfTables[kind]} actual_workforce WHERE actual_workforce.id=${id})`).join(' OR '); }
async function expWfScope(actor: Actor, surface: 'records' | 'staff' | 'inbox'): Promise<Frag> {
  const { rosterNotificationReadScope } = await import('../../../modules/people-payroll/server/src/adapters/roster-notification-purchases');
  const id = surface === 'records' ? 'workspace_records.id' : surface === 'staff' ? 'staff_notifications.record_id' : 'e.source_id', company = surface === 'records' ? 'workspace_records.company_id' : surface === 'staff' ? 'staff_notifications.company_id' : 'e.company_id';
  if (surface === 'records') {
    const visible = await expWfQueries(actor, wfKinds, id, company);
    return { where: `(NOT(module_id='people_payroll' AND (${expWfActual(id)})) OR EXISTS(${visible.sql}))`, args: visible.args };
  }
  const roster = await rosterNotificationReadScope(actor, surface);
  const type = surface === 'staff' ? 'staff_notifications.record_type' : 'e.source_type', leave = await expWfQueries(actor, ['leave'], id, company), overtime = await expWfQueries(actor, ['overtime'], id, company), time = await expWfQueries(actor, ['time'], id, company);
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
        expect(await payrollSourceReadScope(DB, actor, surface), `payroll ${surface}`).toEqual(await expPayrollScope(actor, surface));
        expect(await peopleSourceReadScope(DB, actor, surface), `people ${surface}`).toEqual(await expPeopleScope(actor, surface));
        expect(await expenseSourceReadScope(DB, actor, surface), `expense ${surface}`).toEqual(await expExpense(actor, surface));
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
        expect(cap[0]!.values).toEqual(['pid1', actor.companyId, ...(await expPayrollVisible(actor, [kind], 'payroll_input.id', 'payroll_input.company_id', true)).args]);
      }
    }
  });
  test('people work source predicate and binds stay byte-identical', async () => {
    handler.fn = () => ({ results: [] });
    for (const actor of ACTORS) {
      cap.length = 0;
      await filterPeopleLifecycleWork(DB, actor, [{ type: 'people_lifecycle', id: 'w1' } as never]);
      const exp = await expPeopleWork(actor, ['w1']);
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
        const src0 = await expWfSource(actor, kind, 'workforce_input.id', 'workforce_input.company_id', true);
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

  // Family B oracle: retired composition of the projection/cancellation
  // fragments, rebuilt here with the same live borrowed helpers the adapters
  // splice. Borrowed fragments stay caller-fed slots on both sides.
  const expCancellations = `SELECT d.id,d.expense_id,d.company_id,d.version,c.actor_id,
 c.result_json::jsonb->>'reason' reason,(c.result_json::jsonb->>'version')::bigint cancelled_version
 FROM expense_payment_drafts d JOIN finance_expenses e ON e.id=d.expense_id AND e.company_id=d.company_id
 JOIN command_receipts c ON c.operation='expense.payment.cancel' AND c.record_id=d.id
  AND c.authority_json::jsonb->>'companyId'=d.company_id
  AND c.result_json::jsonb->>'id'=d.id AND c.result_json::jsonb->>'expenseId'=d.expense_id
  AND c.result_json::jsonb->>'status'='cancelled' AND c.result_json::jsonb->>'paymentNotExecuted'='true'
 WHERE d.status='cancelled' AND d.payment_id IS NULL
  AND c.result_json::jsonb->>'version'~'^[1-9][0-9]*$'
  AND c.result_json::jsonb->>'expenseVersion'~'^[1-9][0-9]*$'
  AND (c.result_json::jsonb->>'expenseVersion')::bigint<=e.version
  AND length(trim(c.result_json::jsonb->>'reason')) BETWEEN 3 AND 2000
  AND EXISTS(SELECT 1 FROM command_receipts prepared WHERE prepared.operation='expense.payment.prepare'
   AND prepared.record_id=e.id AND prepared.authority_json::jsonb->>'companyId'=e.company_id
   AND prepared.actor_id=d.created_by AND d.id='expense-payment-'||prepared.command_id
   AND prepared.result_json::jsonb->>'id'=e.id AND prepared.result_json::jsonb->>'draftId'=d.id)
  AND NOT EXISTS(SELECT 1 FROM command_receipts confirmed WHERE confirmed.operation='expense.payment.confirm' AND confirmed.record_id=d.id)
  AND EXISTS(WITH RECURSIVE versions(version) AS(SELECT (c.result_json::jsonb->>'version')::bigint
   UNION SELECT binding.next_version FROM versions JOIN (${recordAttachmentVersionSteps}) binding
    ON binding.previous_version=versions.version AND binding.company_id=d.company_id
    AND binding.target_type='expense_payment' AND binding.target_id=d.id WHERE binding.next_version<=d.version)
   SELECT 1 FROM versions WHERE version=d.version)`;
  const expTreasury = async (alias: string) => { const [assignments, workflow] = await Promise.all([identityAssignSources.assignments(), workflowAssignSources()]); return `EXISTS(SELECT 1 FROM (${assignments}) a WHERE a.id=? AND a.user_id=? AND a.company_id=${alias}.company_id
  AND iam_role_allows(a.role,a.company_id,'expense.pay') AND iam_role_allows(a.role,a.company_id,'workflow.treasury')
  AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
  AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=${alias}.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=${alias}.department_id))
  AND NOT COALESCE(iam_same_person(${alias}.claimant_user_id,a.user_id,a.company_id),false) AND NOT COALESCE(iam_same_person(${alias}.created_by,a.user_id,a.company_id),false)
  AND NOT COALESCE(iam_same_person(${alias}.prepared_by,a.user_id,a.company_id),false) AND NOT COALESCE(iam_same_person(COALESCE(${alias}.accounting_json::jsonb->>'preparedBy',''),a.user_id,a.company_id),false)
  AND NOT EXISTS(SELECT 1 FROM (${workflow.approval_instances}) i JOIN (${workflow.approval_steps}) s ON s.instance_id=i.id
   WHERE i.record_type='expense' AND i.record_id=${alias}.id AND i.company_id=${alias}.company_id AND s.state='approved' AND iam_same_person(s.approver_user_id,a.user_id,a.company_id)
    AND i.cycle=(SELECT MAX(cycle) FROM (${workflow.approval_instances}) WHERE record_type='expense' AND record_id=${alias}.id AND company_id=${alias}.company_id)))`; };
  const expOrgChannel = async (node: string, user: string) => `EXISTS(SELECT 1 FROM hr_people op JOIN hr_engagements oe ON oe.person_id=op.id AND oe.company_id=op.company_id
    WHERE op.company_id=${node}.company_id AND op.user_id=${user} AND op.status='active' AND op.merged_into_id IS NULL
    AND oe.status='active' AND oe.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (oe.end_date IS NULL OR oe.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
    AND (SELECT count(*) FROM hr_engagements other WHERE other.person_id=op.id AND other.company_id=op.company_id AND other.status='active' AND other.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (other.end_date IS NULL OR other.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1
    AND (${node}.kind='company' OR (${node}.kind='branch' AND oe.branch_id=${node}.id) OR (${node}.kind='department' AND oe.department_id=${node}.id))
    AND ${await organizationChannelAssignmentSql})`;
  test('expense payment cancellation and treasury fragments render byte-identical to the retired composition', async () => {
    expect(expensePaymentCancellations).toBe(expCancellations);
    expect(expensePaymentCancellations).toContain(`JOIN (${recordAttachmentVersionSteps}) binding`);
    for (const alias of ['x', 'e'] as const) {
      const treasury = await expensePaymentTreasurySql(alias);
      expect(treasury, `treasury ${alias}`).toBe(await expTreasury(alias));
      expect(treasury.match(/\?/g)).toHaveLength(2);
    }
    expect(await expTreasury('x')).not.toBe(await expTreasury('e'));
    await expect(expensePaymentTreasurySql('z' as never)).rejects.toThrow('EXPENSE_OWNER_ALIAS_REQUIRED');
    await expect(expensePaymentTreasurySql('' as never)).rejects.toThrow('EXPENSE_OWNER_ALIAS_REQUIRED');
  });
  test('owner projection fragments render byte-identical to the retired composition', async () => {
    expect(commercialOwnerProjectionSources.finance_expenses).toBe('SELECT "id","company_id","employee_id","expense_date","merchant","currency","amount_minor","tax_minor","category_account_id","status","journal_id","evidence_json","version","created_by","approved_by","created_at","updated_at","branch_id","department_id","engagement_id","business_purpose","receipt_reference","rejection_reason","prepared_by","submitted_at","posted_at","reimbursed_at","cancelled_at","invoice_id","reversal_journal_id","claimant_user_id","claimant_name","workflow_version","workflow_stage","accounting_json","request_kind","payee_party_id" FROM finance_expenses');
    expect(Object.keys(commercialOwnerProjectionSources).sort()).toEqual(['finance_expenses', 'hr_engagements', 'hr_people']);
    const assignmentSql = await organizationChannelAssignmentSql;
    for (const [node, user] of [['n', 'u'], ['organization_nodes', 'op.user_id'], ['sentinel_node', 'sentinel_user'], ['x', '?']] as const) {
      const got = await organizationChannelEngagementSql(node, user);
      expect(got, `org ${node}/${user}`).toBe(await expOrgChannel(node, user));
      expect(got).toContain(`AND ${assignmentSql})`);
      expect(got).not.toContain('{node}');
      expect(got).not.toContain('{user}');
      expect(got).not.toContain('{assignment}');
    }
    expect(technologyRestorationAssignmentProjection()).toBe('people_person_user($1,$2,user_id) AND revoked_at IS NULL AND NOT EXISTS(SELECT 1 FROM people_provision_grants g WHERE g.operation_id=$4 AND g.assignment_id=assignments.id)');
  });
  test('Family B adapters carry no statement token and import their JSON contracts', () => {
    for (const [file, contract] of [['expense-payment-cancellation-sources.ts', 'expense-payment-cancellation-sources.json'], ['commercial-owner-projection-sources.ts', 'owner-projection-sources.json'], ['organization-channel-member-projection.ts', 'owner-projection-sources.json'], ['technology-provisioning-projection.ts', 'owner-projection-sources.json']] as const) {
      expect(src(file), file).not.toContain('SELECT ');
      expect(src(file), file).toContain(`from './${contract}'`);
    }
    expect(src('attachment-read.ts'), 'attachment-read.ts').not.toContain('SELECT ');
  });
});
