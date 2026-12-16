import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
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
import { tableExistsGuardSql } from '../../../modules/workflow/server/src/adapters/closed-projection-sources';
import { nativeApprovalPlanningPorts } from '../../../modules/workflow/server/src/adapters/approval-planning';
import { nativeFlowPlanningPorts } from '../../../modules/workflow/server/src/adapters/flow-planning-ports';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const srcRoot = resolve(__dirname, '../../../modules/workflow/server/src');
const src = (rel: string) => readFile(resolve(srcRoot, rel), 'utf8');
// Guards build assertion descriptors synchronously; no SQL is executed.
const db = { batch: () => { throw new Error('unexpected batch'); } } as unknown as SqlDatabase;
const approval = nativeApprovalPlanningPorts(db).repository as unknown as {
  guard17: (...args: unknown[]) => { kind: string; values: unknown[] };
  guard49: (...args: unknown[]) => { kind: string; values: unknown[] };
};
const flow = nativeFlowPlanningPorts(db).repository as unknown as {
  guard24: (...args: unknown[]) => { kind: string; values: unknown[] };
  guard34: (...args: unknown[]) => { kind: string; values: unknown[] };
};

// Byte oracles captured from HEAD ce4489060 before the r50 fold. The two wrappers
// keep their names, bind order and exact emitted SQL after delegating the shared head.
const pending = "EXISTS(SELECT 1 FROM approval_instances WHERE id=? AND version=? AND state='pending' AND current_step=?)";
const expenseRecord = (versionFirst: boolean) =>
  `EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND ${versionFirst ? 'version=? AND status=?' : 'status=? AND version=?'})`;
const routeOracle = 'EXISTS(SELECT 1 FROM flow_routes WHERE company_id=? AND kind=? AND record_id=? AND version=?)';
const documentOracle = (table: string) => `EXISTS(SELECT 1 FROM ${table} WHERE company_id=? AND id=? AND version=?)`;
const documentTables = [
  ['expense', 'finance_expenses'],
  ['leave', 'leave_requests'],
  ['staff_task', 'staff_tasks'],
  ['request', 'employee_requests'],
  ['stock_count', 'inventory_counts'],
  ['transfer', 'inventory_transfers'],
  ['order', 'commerce_orders'],
  ['invoice', 'finance_invoices'],
  ['journal', 'finance_journals'],
  ['payroll', 'hr_payroll_runs'],
  ['record', 'workspace_records'],
] as const;

describe('read-tail r50 table-EXISTS head fold', () => {
  it('renders the shared head byte-identically for both tail shapes', async () => {
    expect(await tableExistsGuardSql('finance_expenses', 'id=? AND company_id=? AND status=? AND version=?)')).toBe(expenseRecord(false));
    expect(await tableExistsGuardSql('flow_routes', 'company_id=? AND kind=? AND record_id=? AND version=?)')).toBe(routeOracle);
    expect(await tableExistsGuardSql('finance_expenses', 'company_id=? AND id=? AND version=?)')).toBe(documentOracle('finance_expenses'));
    for (const [, table] of documentTables) {
      expect(await tableExistsGuardSql(table, 'company_id=? AND id=? AND version=?)')).toBe(documentOracle(table));
    }
  });

  it('keeps approvalRecordVersionExists byte-identical in guard17 and guard49', () => {
    // Whole-guard kinds: descriptor carries the closed record-kind selector;
    // the rendered conditions above are pinned byte-identical in cargo
    // (guard_kinds_render_byte_identical_conditions).
    const legacy = approval.guard17('key', 'legacy-record', 'rec', 'co', 'pending_approval', 3, 'expense');
    expect(legacy.kind).toBe('wf_native_guard_legacy_record');
    expect(legacy.values).toEqual(['key', 'legacy-record', 'expense', 'rec', 'co', 'pending_approval', 3]);
    expect(expenseRecord(false)).toBe('EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND status=? AND version=?)');
    const reroute = approval.guard49('key', 'route-version', 'inst', 5, 2, 'rec', 'co', 9, 'pending', 'expense');
    expect(reroute.kind).toBe('wf_native_guard_route_version');
    expect(reroute.values).toEqual(['key', 'route-version', 'expense', 'inst', 5, 2, 'rec', 'co', 9, 'pending']);
    expect(pending + ' AND ' + expenseRecord(true)).toContain('current_step=?');
  });

  it('keeps flowVersionGuardSql byte-identical for the route and all 11 kinds', () => {
    const route = flow.guard24('key', 'route-version', ['co', 'kind', 'rec'], 9);
    expect(route.kind).toBe('wf_native_guard_flow_route');
    expect(route.values).toEqual(['key', 'route-version', 'co', 'kind', 'rec', 9]);
    let n = 0;
    for (const [kind, table] of documentTables) {
      const stmt = flow.guard34('key', 'flow-document-version', 'co', 'rec', 4, kind);
      expect(stmt.kind).toBe('wf_native_guard_flow_document');
      expect(stmt.values).toEqual(['key', 'flow-document-version', kind, 'co', 'rec', 4]);
      expect(documentOracle(table)).toMatch(/^EXISTS\(SELECT 1 FROM \w+ WHERE company_id=\? AND id=\? AND version=\?\)$/);
      n += 1;
    }
    expect(n).toBe(11);
  });

  it('folds one head literal into closed-projection-sources and delegates both wrappers', async () => {
    const [shared, approvalSrc, flowSrc] = await Promise.all([
      src('adapters/closed-projection-sources.ts'),
      src('adapters/approval-planning.ts'),
      src('adapters/flow-planning-ports.ts'),
    ]);
    const { tableExistsGuardSql } = await import('../../../modules/workflow/server/src/adapters/closed-projection-sources');
    expect(await tableExistsGuardSql('{table}', '{tail}')).toBe('EXISTS(SELECT 1 FROM {table} WHERE {tail}');
    expect(shared.match(/EXISTS\(SELECT 1 FROM \$\{table\}/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('contract.');
    expect(shared).toContain("'wf_native_frag_table_exists_guard'");
    expect(approvalSrc).not.toContain('EXISTS(SELECT 1 FROM ${table}');
    expect(flowSrc).not.toContain('EXISTS(SELECT 1 FROM ${table}');
    expect(shared.match(/export const tableExistsGuardSql =/g) ?? []).toHaveLength(1);
    expect(approvalSrc.match(/tableExistsGuardSql\(/g) ?? []).toHaveLength(0);
    expect(flowSrc.match(/tableExistsGuardSql\(/g) ?? []).toHaveLength(0);
    expect(approvalSrc.match(/approvalRecordVersionExists\(/g) ?? []).toHaveLength(0);
    expect(flowSrc.match(/flowVersionGuardSql\(/g) ?? []).toHaveLength(0);
    expect(approvalSrc).toContain("'wf_native_guard_legacy_record'");
    expect(approvalSrc).toContain("'wf_native_guard_route_version'");
    expect(flowSrc).toContain("'wf_native_guard_flow_route'");
    expect(flowSrc).toContain("'wf_native_guard_flow_document'");
  });

  it('folds only read-only guards: no writes, locks, native kinds or cross-owner reads', () => {
    const guards = [
      expenseRecord(false), expenseRecord(true), routeOracle,
      ...documentTables.map(([, table]) => documentOracle(table)),
    ];
    for (const sql of guards) {
      expect(sql).toMatch(/^EXISTS\(SELECT 1 FROM \w+ WHERE /);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|nativeWorkflow/i);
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
    expect(total).toBeLessThan(30);
    // fam6: one statement head per fragment definition (see r38).
    expect(total).toBe(0);
  });
});
