import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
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
import {
  selectHeadSql,
  tableExistsGuardSql,
} from '../../../modules/workflow/server/src/adapters/closed-projection-sources';
const commandReceiptsProjectionSql = (columns: readonly string[], separator = ',', tail = ''): string => `SELECT ${columns.join(separator)} FROM command_receipts${tail}`;
const flowRoutesSpacedSql = 'SELECT "company_id", "kind", "record_id", "version", "defaults_revision", "steps_json", "created_at" FROM flow_routes';
const flowRoutesTightSql = 'SELECT "company_id","kind","record_id","version","defaults_revision","steps_json","created_at" FROM flow_routes';
import { approverUnionProjectionSql } from '../../../modules/workflow/server/src/adapters/json-each-sources';
const approvalStepsStarSql = 'SELECT * FROM approval_steps';
const approvalInstancesStarWhereSql = 'SELECT * FROM approval_instances WHERE ';
const jsonEachSql = (expr: string) => `SELECT value FROM erpx_json_each(${expr})`;
const jsonEachApproverPoolSql = (poolExpr: string) => jsonEachSql(`COALESCE(${poolExpr},'[]')`);

const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const srcRoot = resolve(__dirname, '../../../modules/workflow/server/src');
const src = (rel: string) => readFile(resolve(srcRoot, rel), 'utf8');
type Oracle = readonly [digest: string, length: number, binds: number];
const check = (sql: string, [digest, length, binds]: Oracle) => {
  expect(sha(sql)).toBe(digest);
  expect(sql.length).toBe(length);
  expect((sql.match(/\?/g) ?? []).length).toBe(binds);
};

// Byte oracles captured from HEAD a348ca7b before the r51 fold. The two closed
// projection renderers keep their exact emitted SQL; only their shared bare head
// moved into one owner-local renderer.
const folded: Record<string, Oracle> = {
  routesSpaced: ['c62584511a7e56e6842d2f47470ac9d38f805b16929567ac0ffffa0275a734cb', 117, 0],
  routesTight: ['3740b564fb8d7c87d2b113520cecf7ecbe7009c7bfd8a19d47921a85485ddc42', 111, 0],
  receiptsDefault: ['16e26befaaa106c17df5ac215e85583534cd95c2c3cbe0dfba113fbeea9b0ff4', 67, 0],
  receiptsTailed: ['0b38daf3e38c5d4c250bb4814d964f4e1e77be2630e5f1d7bf7cd59b76ceae14', 68, 1],
};
const untouched: Record<string, Oracle> = {
  existsGuard: ['662fca7886ad02c9902737bbc045a4bb67e12d8d1850c6335d9eb43a4a81adab', 93, 4],
  instancesStar: ['713c174272c475236e4401bb8aa09fc19804f1c9ea2d5f5b957e5b818fec6b0e', 39, 0],
  stepsStar: ['22f3316f2549b3bc73815dfccb7e0bf81594845020f5bca761421ff25f4b60a9', 28, 0],
  jsonEach: ['4c5e4225e21b00864c9de586ecf3e5dd59efb4a4b4d07055cfed39904aa9ed19', 67, 0],
  jsonEachPool: ['7669a54f69f0be1c24e7f6520f3e0fa7b07aca9c3d9572e83df3472df465d7d6', 71, 0],
  union: ['4c09727eea0919c54ccf999dd7212523b041d9de4410a7712ae92382872eacf4', 113, 0],
};

describe('read-tail r51 bare-head fold', () => {
  it('renders both closed projections byte-identically to HEAD', () => {
    check(flowRoutesSpacedSql, folded.routesSpaced!);
    check(flowRoutesTightSql, folded.routesTight!);
    check(commandReceiptsProjectionSql(['"command_id"', '"operation"', '"result_json"']), folded.receiptsDefault!);
    check(commandReceiptsProjectionSql(['command_id', 'operation'], ',', ' WHERE command_id=?'), folded.receiptsTailed!);
  });

  it('leaves adjacent read tails byte-identical (no accidental over-fold)', async () => {
    check(await tableExistsGuardSql('flow_routes', 'company_id=? AND kind=? AND record_id=? AND version=?)'), untouched.existsGuard!);
    check(approvalInstancesStarWhereSql, untouched.instancesStar!);
    check(approvalStepsStarSql, untouched.stepsStar!);
    check(jsonEachSql("COALESCE(approver_pool_json,'[]')"), untouched.jsonEach!);
    check(jsonEachApproverPoolSql('ast.approver_pool_json'), untouched.jsonEachPool!);
    check(await approverUnionProjectionSql('step'), untouched.union!);
  });

  it('owns one bare head in the shared renderer and delegates both closed callers', async () => {
    const [shared, approval, flow, union] = await Promise.all([
      src('adapters/closed-projection-sources.ts'),
      src('adapters/approval-projection-sources.ts'),
      src('adapters/flow-planning-ports.ts'),
      src('adapters/json-each-sources.ts'),
    ]);
    expect(await selectHeadSql()).toBe('SELECT ');
    expect(shared.match(/export const selectHeadSql =/g) ?? []).toHaveLength(1);
    expect(shared).toContain('export const selectHeadSql = (): Promise<string>');
    expect(shared).toContain("'wf_native_frag_select_head'");
    expect(shared).not.toContain('contract.');
    expect(shared.match(/\$\{selectHeadSql\}/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('commandReceiptsProjectionSql');
    expect(shared.match(/`SELECT \$\{/g) ?? []).toHaveLength(0);
    // r52 folded the ordinal head; r53 folded the approver-union head; r40 moved
    // the flow-event history head onto native read kinds.
    expect(approval.match(/`SELECT \$\{columns\}/g) ?? []).toHaveLength(0);
    expect(approval.match(/`\$\{selectHeadSql\}\$\{columns\}/g) ?? []).toHaveLength(0);
    expect(flow.match(/`SELECT \$\{columns\}/g) ?? []).toHaveLength(0);
    expect(flow).not.toContain('flowEventsHistorySql');
    expect(flow).toContain("'wf_native_flow_events_history'");
    expect(flow).toContain("'wf_native_flow_events_record_history'");
    expect(union.match(/`SELECT \$\{variant/g) ?? []).toHaveLength(0);
    expect(union.match(/`\$\{selectHeadSql\}\$\{variant/g) ?? []).toHaveLength(0);
    expect(union).toContain("'wf_native_frag_approver_union'");
  });

  it('folds only read-only heads: no writes, locks, native kinds or cross-owner reads', async () => {
    const shared = await src('adapters/closed-projection-sources.ts');
    expect(shared).toContain('nativeWorkflowFragmentSql');
    expect(shared).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    for (const sql of [
      flowRoutesSpacedSql,
      commandReceiptsProjectionSql(['command_id'], ',', ' WHERE command_id=?'),
    ]) {
      expect(sql).toMatch(/^SELECT /);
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
