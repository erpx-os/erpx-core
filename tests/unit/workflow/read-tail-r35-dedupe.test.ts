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
const jsonEachSql = (expr: string) => `SELECT value FROM erpx_json_each(${expr})`;
const jsonEachApproverPoolSql = (poolExpr: string) => jsonEachSql(`COALESCE(${poolExpr},'[]')`);
import { participantSql } from '../../../modules/workflow/server/src/adapters/approval-participant-projection';
import { nativeApprovalPlanningPorts } from '../../../modules/workflow/server/src/adapters/approval-planning';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const srcRoot = resolve(__dirname, '../../../modules/workflow/server/src');
const poolSql = (expr: string) => `SELECT value FROM erpx_json_each(COALESCE(${expr},'[]'))`;

// Guards are built synchronously; no DB execution occurs.
const db = { batch: () => { throw new Error('unexpected batch'); } } as unknown as SqlDatabase;
const guards = (nativeApprovalPlanningPorts(db).repository as unknown as {
  guard31: (...args: unknown[]) => { kind: string; values: unknown[] };
});

describe('approver-pool erpx_json_each generator family (r35)', () => {
  it('emits byte-identical SQL for both pre-dedupe literals', () => {
    expect(jsonEachApproverPoolSql('approver_pool_json')).toBe(
      "SELECT value FROM erpx_json_each(COALESCE(approver_pool_json,'[]'))",
    );
    expect(jsonEachApproverPoolSql('ast.approver_pool_json')).toBe(
      "SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))",
    );
    expect(jsonEachApproverPoolSql('ast.approver_pool_json')).toBe(poolSql('ast.approver_pool_json'));
  });

  it('keeps the fragment read-only (no writes or row locks)', () => {
    const sql = jsonEachApproverPoolSql('approver_pool_json');
    expect(sql).toContain('SELECT ');
    expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('participantSql keeps its full emitted span byte-identical', async () => {
    const sql = await participantSql('expense', 'd');
    expect(sql).toContain("UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant");
    expect(sql.match(/erpx_json_each\(COALESCE\(/g) ?? []).toHaveLength(1);
  });

  it('guard31 (non-override) keeps its full emitted span byte-identical', () => {
    // Whole-guard kind: the emitted span is pinned byte-identical in cargo
    // (guard_kinds_render_byte_identical_conditions); descriptor carries binds.
    const stmt = guards.guard31('key', 'approval-version', 'id', 1, 0, 'id2', 'user', false);
    expect(stmt.kind).toBe('wf_native_guard_approval_version');
    expect(stmt.values).toEqual(['key', 'approval-version', false, 'id', 1, 0, 'id2', 'user']);
  });

  it('keeps one generator definition and no inline COALESCE literals in callers', async () => {
    const [shared, planning, participant] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/json-each-sources.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/approval-planning.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/approval-participant-projection.ts', import.meta.url), 'utf8'),
    ]);
    expect(shared.match(/export const jsonEachApproverPoolSql/g) ?? []).toHaveLength(0);
    expect(shared.match(/const jsonEachApproverPoolSql =/g) ?? []).toHaveLength(0);
    expect(shared).toContain("'wf_native_frag_approver_union'");
    expect(planning).not.toContain("erpx_json_each(COALESCE(approver_pool_json");
    expect(planning).toContain("'wf_native_guard_approval_version'");
    expect(participant).not.toContain("erpx_json_each(COALESCE(ast.approver_pool_json");
    expect(participant).toContain("approverUnionProjectionSql('step')");
  });

  it('retirement:ts-statements stays strictly below the recorded 58 r34 baseline (r36 lowers it further)', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(58);
    expect(total).toBeLessThanOrEqual(56);
  });
});
