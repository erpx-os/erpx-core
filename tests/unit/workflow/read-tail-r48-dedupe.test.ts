import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
// r42/r44 cut the local revision/batch reads onto native kinds; mock the bridge so
// the retained guard oracles stay deterministic without executing SQL.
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
vi.mock('@erpx/identity-access-server/public/workflow-final-owner-projections', () => ({
  workflowFinalOwnerProjections: async () => ({
    approval_participant_projection_assignments_aa_from: 'FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) aa',
    work_role_audit_assignments_from: 'FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) assignments',
  }),
}));
import { approverUnionProjectionSql } from '../../../modules/workflow/server/src/adapters/json-each-sources';
const jsonEachSql = (expr: string) => `SELECT value FROM erpx_json_each(${expr})`;
const jsonEachApproverPoolSql = (poolExpr: string) => jsonEachSql(`COALESCE(${poolExpr},'[]')`);
const workApprovalSettlementSources = { instances: "SELECT * FROM approval_instances WHERE record_type='task'", steps: 'SELECT * FROM approval_steps', decisions: 'SELECT * FROM approval_decisions', routineOutbox: "SELECT * FROM outbox_events WHERE event_type='task.generated' AND aggregate_type='staff_task'", routineAudits: "SELECT * FROM audit_events WHERE action='routine.occurrence' AND record_type='staff_task'" } as const;
import { participantSql } from '../../../modules/workflow/server/src/adapters/approval-participant-projection';
import { nativeApprovalPlanningPorts } from '../../../modules/workflow/server/src/adapters/approval-planning';
import { nativeFlowPlanningPorts } from '../../../modules/workflow/server/src/adapters/flow-planning-ports';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const srcRoot = resolve(__dirname, '../../../modules/workflow/server/src');
// Guards are built synchronously; no DB execution occurs.
const db = { batch: () => { throw new Error('unexpected batch'); } } as unknown as SqlDatabase;
const approval = nativeApprovalPlanningPorts(db).repository as unknown as {
  guard31: (...args: unknown[]) => { kind: string; values: unknown[] };
};
const flow = nativeFlowPlanningPorts(db).repository as unknown as {
  guard24: (...args: unknown[]) => { kind: string; values: unknown[] };
  guard34: (...args: unknown[]) => { kind: string; values: unknown[] };
};

// Byte oracles captured from HEAD 280a13593ebe9674fb1b46d670d73ac46c42918a before the r48 dedupe.
const stepUnion = "SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))";
const plainUnion = "SELECT approver_user_id UNION SELECT value FROM erpx_json_each(COALESCE(approver_pool_json,'[]'))";
const participantOracles: string[] = [
  "EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='expense' AND ai.record_id=d.id AND ai.company_id=d.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,?,ai.company_id)))",
  "EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=t.id AND ai.company_id=t.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,?,ai.company_id)))",
  "EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='leave' AND ai.record_id=l.id AND ai.company_id=l.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,?,ai.company_id)) AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) aa WHERE aa.id=? AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id))))",
  "EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='leave_cancellation' AND ai.record_id=workforce_native.id AND ai.company_id=workforce_native.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,?,ai.company_id)) AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) aa WHERE aa.id=? AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id))))",
  "EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='overtime' AND ai.record_id=o.id AND ai.company_id=o.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,?,ai.company_id)) AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) aa WHERE aa.id=? AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id))))",
  "EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='leave' AND ai.record_id=l.id AND ai.company_id=l.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,u,ai.company_id)))",
];

describe('approver-union projection dedupe (r48)', () => {
  it('keeps jsonEachApproverPoolSql bytes and closes the union over two variants', async () => {
    expect(jsonEachApproverPoolSql('approver_pool_json')).toBe("SELECT value FROM erpx_json_each(COALESCE(approver_pool_json,'[]'))");
    expect(jsonEachApproverPoolSql('ast.approver_pool_json')).toBe("SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))");
    expect(await approverUnionProjectionSql('step')).toBe(stepUnion);
    expect(await approverUnionProjectionSql('plain')).toBe(plainUnion);
  });

  it('emits byte-identical participantSql for every caller shape', async () => {
    expect(await participantSql('expense', 'd')).toBe(participantOracles[0]);
    expect(await participantSql('task', 't')).toBe(participantOracles[1]);
    expect(await participantSql('leave', 'l', '?', '?')).toBe(participantOracles[2]);
    expect(await participantSql('leave_cancellation', 'workforce_native', '?', '?')).toBe(participantOracles[3]);
    expect(await participantSql('overtime', 'o', '?', '?')).toBe(participantOracles[4]);
    expect(await participantSql('leave', 'l', 'u')).toBe(participantOracles[5]);
  });

  it('keeps guard31 bind order and both emitted SQL variants', () => {
    // Whole-guard kind carries the override selector; both emitted SQL
    // variants stay byte-identical in cargo (guard_kinds_render_*).
    const override = approval.guard31('key', 'approval-version', 'id', 1, 0, 'id2', 'user', true);
    const plain = approval.guard31('key', 'approval-version', 'id', 1, 0, 'id2', 'user', false);
    expect(override.kind).toBe('wf_native_guard_approval_version');
    expect(plain.kind).toBe('wf_native_guard_approval_version');
    expect(override.values).toEqual(["key","approval-version",true,"id",1,0,"id2","user"]);
    expect(plain.values).toEqual(["key","approval-version",false,"id",1,0,"id2","user"]);
  });
});

describe('flow version-guard dedupe (r48)', () => {
  it('keeps guard24 SQL and bind order', () => {
    const stmt = flow.guard24('key', 'route-version', ['co', 'kind', 'rec'], 9);
    expect(stmt.kind).toBe('wf_native_guard_flow_route');
    expect(stmt.values).toEqual(["key","route-version","co","kind","rec",9]);
  });

  it('keeps all 11 guard34 document variants and bind order', () => {
    const cases = [
      ["expense", "EXISTS(SELECT 1 FROM finance_expenses WHERE company_id=? AND id=? AND version=?)"],
      ["leave", "EXISTS(SELECT 1 FROM leave_requests WHERE company_id=? AND id=? AND version=?)"],
      ["staff_task", "EXISTS(SELECT 1 FROM staff_tasks WHERE company_id=? AND id=? AND version=?)"],
      ["request", "EXISTS(SELECT 1 FROM employee_requests WHERE company_id=? AND id=? AND version=?)"],
      ["stock_count", "EXISTS(SELECT 1 FROM inventory_counts WHERE company_id=? AND id=? AND version=?)"],
      ["transfer", "EXISTS(SELECT 1 FROM inventory_transfers WHERE company_id=? AND id=? AND version=?)"],
      ["order", "EXISTS(SELECT 1 FROM commerce_orders WHERE company_id=? AND id=? AND version=?)"],
      ["invoice", "EXISTS(SELECT 1 FROM finance_invoices WHERE company_id=? AND id=? AND version=?)"],
      ["journal", "EXISTS(SELECT 1 FROM finance_journals WHERE company_id=? AND id=? AND version=?)"],
      ["payroll", "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE company_id=? AND id=? AND version=?)"],
      ["record", "EXISTS(SELECT 1 FROM workspace_records WHERE company_id=? AND id=? AND version=?)"],
    ] as const;
    for (const [kind, sql] of cases) {
      const stmt = flow.guard34('key', 'flow-document-version', 'co', 'rec', 4, kind);
      expect(stmt.kind).toBe('wf_native_guard_flow_document');
      expect(stmt.values).toEqual(['key', 'flow-document-version', kind, 'co', 'rec', 4]);
      expect(sql).toMatch(/^EXISTS\(SELECT 1 FROM \w+ WHERE company_id=\? AND id=\? AND version=\?\)$/);
    }
    expect(cases).toHaveLength(11);
  });
});

describe('task settlement source dedupe (r48)', () => {
  it('keeps every rendered source byte-identical', () => {
    expect(workApprovalSettlementSources.instances).toBe("SELECT * FROM approval_instances WHERE record_type='task'");
    expect(workApprovalSettlementSources.steps).toBe("SELECT * FROM approval_steps");
    expect(workApprovalSettlementSources.decisions).toBe("SELECT * FROM approval_decisions");
    expect(workApprovalSettlementSources.routineOutbox).toBe("SELECT * FROM outbox_events WHERE event_type='task.generated' AND aggregate_type='staff_task'");
    expect(workApprovalSettlementSources.routineAudits).toBe("SELECT * FROM audit_events WHERE action='routine.occurrence' AND record_type='staff_task'");
  });
});

describe('r48 source retirement pins', () => {
  it('keeps one template literal per deduped family and no writes or locks', async () => {
    const [union, planning, participant, routing, settlement, shared] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/json-each-sources.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/approval-planning.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/approval-participant-projection.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/flow-planning-ports.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/work-package-obligation-sources.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/closed-projection-sources.ts', import.meta.url), 'utf8'),
    ]);
    const { tableExistsGuardSql } = await import('../../../modules/workflow/server/src/adapters/closed-projection-sources');
    expect(union.match(/export const jsonEachApproverPoolSql/g) ?? []).toHaveLength(0);
    expect(union.match(/const jsonEachApproverPoolSql =/g) ?? []).toHaveLength(0);
    expect(union.match(/export const approverUnionProjectionSql/g) ?? []).toHaveLength(1);
    expect(union.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(union).toContain("(variant: 'step' | 'plain')");
    expect(union).toContain("'wf_native_frag_approver_union'");
    expect(union).not.toContain('contract.');
    expect(planning).not.toContain('SELECT approver_user_id UNION');
    expect(planning).toContain("'wf_native_guard_approval_version'");
    expect(participant).not.toContain('SELECT ast.approver_user_id user_id UNION');
    expect(participant).toContain("approverUnionProjectionSql('step')");
    expect(await tableExistsGuardSql('{table}', '{tail}')).toBe('EXISTS(SELECT 1 FROM {table} WHERE {tail}');
    expect(shared.match(/EXISTS\(SELECT 1 FROM \$\{table\}/g) ?? []).toHaveLength(0);
    expect(routing).not.toContain('EXISTS(SELECT 1 FROM ${table}');
    expect(shared).toContain("'wf_native_frag_table_exists_guard'");
    expect(shared).not.toContain('contract.');
    expect(routing).not.toContain('flowVersionGuardSql');
    expect(routing).not.toContain('EXISTS(SELECT 1 FROM flow_routes WHERE');
    expect(routing).toContain("'wf_native_guard_flow_route'");
    expect(routing).toContain("'wf_native_guard_flow_document'");
    expect(settlement.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(settlement).not.toContain("'SELECT * FROM approval_decisions'");
    expect(settlement).not.toContain('workApprovalSettlementSources');
    expect(union).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    for (const sql of [stepUnion, plainUnion, workApprovalSettlementSources.decisions, workApprovalSettlementSources.routineOutbox, workApprovalSettlementSources.routineAudits]) {
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('retirement:ts-statements is 0 after the fam6 fragment-kind move', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBe(0);
  });
});
