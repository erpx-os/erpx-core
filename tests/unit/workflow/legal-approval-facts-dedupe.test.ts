import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest';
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
vi.mock('../../../modules/workflow/server/src/adapters/native-workflow-read', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../../modules/workflow/server/src/adapters/native-workflow-read')>();
  return { ...actual, nativeWorkflowFragmentSql: stubFragmentSql };
});
import { selectHeadSql } from '../../../modules/workflow/server/src/adapters/closed-projection-sources';
const approvalStepByOrdinalSql = async (columns: string) => `${await selectHeadSql()}${columns} FROM approval_steps WHERE instance_id=? AND ordinal=?`;
import { legalApprovalFacts } from '../../../modules/workflow/server/src/adapters/legal-approval-facts';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const pointReadSql = (columns: string) => `SELECT ${columns} FROM approval_steps WHERE instance_id=? AND ordinal=?`;

// Stub the wave3 planner transport: kind -> byte-oracle SQL, echoes binds.
const plannedSql: Record<string, string> = {
  wf_native_approval_steps_by_instance: 'SELECT * FROM approval_steps WHERE instance_id=? ORDER BY ordinal',
  wf_native_read_approval_step_by_ordinal: pointReadSql('*'),
  wf_native_read_approval_step_approver_by_ordinal: pointReadSql('approver_user_id'),
};
const envKey = 'ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG';
let savedEnv: string | undefined;
beforeEach(() => {
  savedEnv = process.env[envKey];
  process.env[envKey] = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44992', timeoutMs: 1000,
    systemHoldingId: 'h001', holdings: [{ holdingId: 'h001', origin: 'https://acme.example.com' }],
  });
  vi.stubGlobal('fetch', vi.fn(async (_url: unknown, init: RequestInit) => {
    const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
    const sql = plannedSql[body.kind];
    if (!sql) throw new Error(`unstubbed kind ${body.kind}`);
    return new Response(JSON.stringify({ data: { sql, values: body.values } }), { status: 200, headers: { 'content-type': 'application/json' } });
  }));
});
afterEach(() => {
  if (savedEnv === undefined) delete process.env[envKey];
  else process.env[envKey] = savedEnv;
  vi.unstubAllGlobals();
});

function capture() {
  const calls: { sql: string; binds: unknown[] }[] = [];
  const stmt = (sql: string) => ({
    bind(...values: unknown[]) { calls.push({ sql, binds: values }); return this; },
    first() { return undefined; },
    all() { return { results: [] as unknown[] }; },
  });
  const db = { prepare: (sql: string) => stmt(sql) } as unknown as SqlDatabase;
  return { db, calls };
}

describe('legal approval ordinal point-read generator family (r30)', () => {
  it('emits byte-identical SQL for both projections', async () => {
    expect(await approvalStepByOrdinalSql('*')).toBe(pointReadSql('*'));
    expect(await approvalStepByOrdinalSql('approver_user_id')).toBe(pointReadSql('approver_user_id'));
  });
  it('routeSteps prepares the instance-ordered star read with unchanged binds', async () => {
    const { db, calls } = capture();
    await legalApprovalFacts(db).routeSteps({ instanceId: 'inst-0' });
    expect(calls).toEqual([{ sql: 'SELECT * FROM approval_steps WHERE instance_id=? ORDER BY ordinal', binds: ['inst-0'] }]);
  });
  it('currentStep prepares the * projection with unchanged binds', async () => {
    const { db, calls } = capture();
    await legalApprovalFacts(db).currentStep({ instanceId: 'inst-1', currentStep: 3 });
    expect(calls).toEqual([{ sql: pointReadSql('*'), binds: ['inst-1', 3] }]);
  });
  it('nextReviewer prepares the approver_user_id projection with unchanged binds', async () => {
    const { db, calls } = capture();
    await legalApprovalFacts(db).nextReviewer({ instanceId: 'inst-2', nextStep: 4 });
    expect(calls).toEqual([{ sql: pointReadSql('approver_user_id'), binds: ['inst-2', 4] }]);
  });
  it('keeps one generator definition and moves the point reads onto the native planner kinds (r52)', async () => {
    const { readFile } = await import('node:fs/promises');
    const [sources, facts] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/approval-projection-sources.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/legal-approval-facts.ts', import.meta.url), 'utf8'),
    ]);
    expect(sources.match(/`SELECT \$\{columns\} FROM approval_steps WHERE instance_id=\? AND ordinal=\?`/g) ?? []).toHaveLength(0);
    expect(sources.match(/`\$\{selectHeadSql\}\$\{columns\} FROM approval_steps WHERE instance_id=\? AND ordinal=\?`/g) ?? []).toHaveLength(0);
    expect(facts).not.toContain('FROM approval_steps WHERE instance_id=? AND ordinal=?');
    expect(facts).not.toContain('approvalStepByOrdinalSql(');
    expect(facts).not.toContain('native-workflow-read-sources.json');
    expect(facts).toContain("'wf_native_approval_steps_by_instance'");
    expect(facts).toContain("'wf_native_read_approval_step_by_ordinal'");
    expect(facts).toContain("'wf_native_read_approval_step_approver_by_ordinal'");
    expect(plannedSql.wf_native_approval_steps_by_instance).toBe('SELECT * FROM approval_steps WHERE instance_id=? ORDER BY ordinal');
    expect(plannedSql.wf_native_read_approval_step_by_ordinal).toBe(pointReadSql('*'));
    expect(plannedSql.wf_native_read_approval_step_approver_by_ordinal).toBe(pointReadSql('approver_user_id'));
  });
});
