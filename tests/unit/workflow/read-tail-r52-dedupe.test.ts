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
  auditEventsSql,
} from '../../../modules/workflow/server/src/adapters/approval-projection-sources';
const approvalInstancesSql = 'SELECT "id","company_id","branch_id","department_id","record_type","record_id","phase","cycle","requester_user_id","assignee_user_id","state","current_step","blocked_reason","version","created_at","updated_at","insertion_order" FROM approval_instances';
const approvalStepsSql = 'SELECT "id","instance_id","ordinal","approver_user_id","authority","state","approver_pool_json","required_role","stage","route_snapshot_json" FROM approval_steps';
const approvalStepByOrdinalSql = async (columns: string) => `${await selectHeadSql()}${columns} FROM approval_steps WHERE instance_id=? AND ordinal=?`;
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
const approvalStepsByInstanceSql = `${approvalStepsStarSql} WHERE instance_id=? ORDER BY ordinal`;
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

// Byte oracles captured from HEAD 6d08598b3c2af7d5bbebc8cbce2503ac80c91bfb
// before the r52 fold. The ordinal point-read renderer keeps its exact emitted
// SQL for every projection; only its shared bare head moved into selectHeadSql.
const folded: Record<string, Oracle> = {
  star: ['486aaec0293b28eb016fb3a8901ba98c001005bfb64ad76d8e195aa3b4297d1c', 62, 2],
  user: ['79304a2a36a5065f6ddcc8776269d468a556948fe1043efe16e69d62ee112204', 77, 2],
  cols: ['c6a0dafa5162d108ef05ba6f17d0066e921b3b398667ecbca8e039c28063fb78', 75, 2],
};
const untouched: Record<string, Oracle> = {
  stepsStar: ['22f3316f2549b3bc73815dfccb7e0bf81594845020f5bca761421ff25f4b60a9', 28, 0],
  stepsByInstance: ['0f8d3ba9d9decb60d659b143be773bb571cb370ce8d70528e00cef770c8228ec', 65, 1],
  instancesStar: ['713c174272c475236e4401bb8aa09fc19804f1c9ea2d5f5b957e5b818fec6b0e', 39, 0],
  instances: ['0ead25b9add24af95a1dbed3c02b4765ee85c4948b1e86d9c981ccce8170fbfe', 251, 0],
  steps: ['8ef0cce32ed76153265573b847df84d734e1d1cae633c5e129899479d8ed5cd0', 161, 0],
  audits: ['b2cb1c386524f7cc7b2a821639165f1e3b1174b4aee3b1abf4044668b74e34bd', 161, 0],
  routesSpaced: ['c62584511a7e56e6842d2f47470ac9d38f805b16929567ac0ffffa0275a734cb', 117, 0],
  routesTight: ['3740b564fb8d7c87d2b113520cecf7ecbe7009c7bfd8a19d47921a85485ddc42', 111, 0],
  receipts: ['16e26befaaa106c17df5ac215e85583534cd95c2c3cbe0dfba113fbeea9b0ff4', 67, 0],
  receiptsTailed: ['0b38daf3e38c5d4c250bb4814d964f4e1e77be2630e5f1d7bf7cd59b76ceae14', 68, 1],
  existsGuard: ['79cfdd4bbd3f80239ceedb322d141bc6bad839d865526151e5917ed183a03a98', 92, 4],
  jsonEach: ['4c5e4225e21b00864c9de586ecf3e5dd59efb4a4b4d07055cfed39904aa9ed19', 67, 0],
  jsonEachPool: ['7669a54f69f0be1c24e7f6520f3e0fa7b07aca9c3d9572e83df3472df465d7d6', 71, 0],
  unionStep: ['4c09727eea0919c54ccf999dd7212523b041d9de4410a7712ae92382872eacf4', 113, 0],
  unionPlain: ['f999825bd2020c65d6f9ec51a144e61e83859272c7c435ec9b4a459de38f709c', 97, 0],
};

describe('read-tail r52 ordinal point-read bare-head fold', () => {
  it('renders every ordinal point-read projection byte-identically to HEAD', async () => {
    check(await approvalStepByOrdinalSql('*'), folded.star!);
    check(await approvalStepByOrdinalSql('approver_user_id'), folded.user!);
    check(await approvalStepByOrdinalSql('"id","ordinal"'), folded.cols!);
  });

  it('leaves adjacent read tails byte-identical (no accidental over-fold)', async () => {
    check(approvalStepsStarSql, untouched.stepsStar!);
    check(approvalStepsByInstanceSql, untouched.stepsByInstance!);
    check(approvalInstancesStarWhereSql, untouched.instancesStar!);
    check(approvalInstancesSql, untouched.instances!);
    check(approvalStepsSql, untouched.steps!);
    check(await auditEventsSql(), untouched.audits!);
    check(flowRoutesSpacedSql, untouched.routesSpaced!);
    check(flowRoutesTightSql, untouched.routesTight!);
    check(commandReceiptsProjectionSql(['"command_id"', '"operation"', '"result_json"']), untouched.receipts!);
    check(commandReceiptsProjectionSql(['command_id', 'operation'], ',', ' WHERE command_id=?'), untouched.receiptsTailed!);
    check(await tableExistsGuardSql('flow_routes', 'company_id=? AND kind=? AND record_id=? AND version=?'), untouched.existsGuard!);
    check(jsonEachSql("COALESCE(approver_pool_json,'[]')"), untouched.jsonEach!);
    check(jsonEachApproverPoolSql('ast.approver_pool_json'), untouched.jsonEachPool!);
    check(await approverUnionProjectionSql('step'), untouched.unionStep!);
    check(await approverUnionProjectionSql('plain'), untouched.unionPlain!);
  });

  it('owns one bare head in the shared renderer and delegates the ordinal caller', async () => {
    const [approval, shared, flow, union] = await Promise.all([
      src('adapters/approval-projection-sources.ts'),
      src('adapters/closed-projection-sources.ts'),
      src('adapters/flow-planning-ports.ts'),
      src('adapters/json-each-sources.ts'),
    ]);
    expect(await selectHeadSql()).toBe('SELECT ');
    expect(shared.match(/export const selectHeadSql =/g) ?? []).toHaveLength(1);
    expect(shared).toContain('export const selectHeadSql = (): Promise<string>');
    expect(shared).not.toContain('contract.');
    expect(approval.match(/export const approvalInstancesSql =/g) ?? []).toHaveLength(1);
    expect(approval.match(/export const approvalStepsSql =/g) ?? []).toHaveLength(1);
    expect(shared.match(/export const commandReceiptsProjectionSql =/g) ?? []).toHaveLength(0);
    expect(approval).not.toContain("import { selectHeadSql } from './closed-projection-sources'");
    expect(approval.match(/`\$\{selectHeadSql\}\$\{columns\}/g) ?? []).toHaveLength(0);
    expect(approval.match(/`SELECT \$\{columns\}/g) ?? []).toHaveLength(0);
    // r40 moved the flow-event history bare head onto native read kinds; r53
    // folded the approver union.
    expect(flow.match(/`SELECT \$\{columns\}/g) ?? []).toHaveLength(0);
    expect(flow).not.toContain('flowEventsHistorySql');
    expect(flow).toContain("'wf_native_flow_events_history'");
    expect(flow).toContain("'wf_native_flow_events_record_history'");
    expect(union.match(/`SELECT \$\{variant/g) ?? []).toHaveLength(0);
    expect(union.match(/`\$\{selectHeadSql\}\$\{variant/g) ?? []).toHaveLength(0);
    expect(union).toContain("'wf_native_frag_approver_union'");
  });

  it('folds only read-only heads: no writes, locks, native kinds or cross-owner reads', async () => {
    const [approval, shared] = await Promise.all([
      src('adapters/approval-projection-sources.ts'),
      src('adapters/closed-projection-sources.ts'),
    ]);
    const forbidden = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|@erpx\/server-/i;
    expect(approval).not.toMatch(forbidden);
    expect(shared).toContain('nativeWorkflowFragmentSql');
    expect(shared).not.toMatch(forbidden);
    for (const sql of [
      await approvalStepByOrdinalSql('*'),
      await approvalStepByOrdinalSql('approver_user_id'),
      approvalStepsStarSql,
      approvalInstancesStarWhereSql,
      flowRoutesTightSql,
    ]) {
      expect(sql).toMatch(/^SELECT /);
      expect(sql).not.toMatch(forbidden);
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
