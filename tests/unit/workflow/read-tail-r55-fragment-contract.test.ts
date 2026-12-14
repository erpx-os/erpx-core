import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const notifications: { recipientSql: string; kind: string }[] = [];
vi.mock('@erpx/collaboration-server/adapters/native-workflow-notification', () => ({
  stageWorkflowNotification: vi.fn(async (_db: unknown, _actor: unknown, input: { recipientSql: string; kind: string }) => {
    notifications.push(input);
    return { sql: 'SELECT native-notification', values: [] };
  }),
}));
// Fragment planner stub: renders each wf_native_frag_* kind from the same
// bytes the Rust owner consts carry (proven byte-identical in cargo), so TS
// assembly and cross-owner splices stay under test without a live planner.
async function stubFragmentSql(kind: string, values: readonly unknown[] = []): Promise<string> {
  // Self-contained on purpose: adapters may plan at import time (module-level
  // final-owner snapshots) before this test file's consts initialize.
  const literals: Record<string, string> = {
    wf_native_frag_select_head: 'SELECT ',
    wf_native_frag_finance_source_revision: "(SELECT count(*) FROM command_receipts WHERE authority_json::jsonb->>'companyId'=? AND (operation LIKE 'finance.%' OR operation LIKE 'commerce.%' OR operation LIKE 'expense.%' OR operation LIKE 'pms.%' OR operation LIKE 'people.payroll.%') AND operation NOT LIKE 'finance.ai.%' AND operation NOT LIKE 'expense.ai.%')",
    wf_native_frag_approval_index: '(SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1)',
    wf_native_frag_order_fulfilled_head: "WHEN d.state='fulfilled' AND EXISTS(SELECT 1 ",
    wf_native_frag_payroll_payment_batch_head: "(SELECT CASE status WHEN 'draft' THEN 'payment_draft' WHEN 'approved' THEN 'payment_approved' WHEN 'exported' THEN 'payment_exported' WHEN 'partially_settled' THEN 'payment_partially_settled' WHEN 'settled' THEN 'payment_settled' ELSE 'posted' END ",
    wf_native_frag_payroll_cancellation_from: 'FROM (SELECT "company_id","kind","record_id","version","defaults_revision","steps_json","created_at" FROM flow_routes) f',
    wf_native_frag_people_lifecycle_from: 'FROM (SELECT "command_id","operation","actor_id","request_hash","record_id","result_json","created_at","authority_json" FROM command_receipts) command_receipts',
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
vi.mock('../../../modules/workflow/server/src/adapters/native-workflow-wave3', () => ({
  workflowWave3Statement: vi.fn(async (_db: unknown, _scope: unknown, kind: string, values: readonly unknown[]) => {
    if (kind !== 'wf_flow_flowaftereffects') throw new Error(`unstubbed wave3 kind ${kind}`);
    return { sql: `advance:${String(values[0])}`, values };
  }),
}));
vi.mock('../../../modules/workflow/server/src/adapters/native-workflow-read', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../../modules/workflow/server/src/adapters/native-workflow-read')>();
  return { ...actual, nativeWorkflowFragmentSql: stubFragmentSql };
});
const IDENTITY_ASSIGNMENTS_FROM = 'FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments)';
vi.mock('@erpx/identity-access-server/public/workflow-final-owner-projections', () => ({
  workflowFinalOwnerProjections: async () => ({
    approval_participant_projection_assignments_aa_from: `${IDENTITY_ASSIGNMENTS_FROM} aa`,
    work_role_audit_assignments_from: `${IDENTITY_ASSIGNMENTS_FROM} assignments`,
  }),
}));
vi.mock('@erpx/commerce-server/public/workflow-final-owner-projections', () => ({
  workflowFinalOwnerProjections: async () => ({
    flow_routing_commerce_fulfillments_f_from: 'FROM (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f',
  }),
}));
import { workflowFinalOwnerProjections as identityaccess } from '@erpx/identity-access-server/public/workflow-final-owner-projections';
import { workflowFinalOwnerProjections as commerce } from '@erpx/commerce-server/public/workflow-final-owner-projections';
import { workflowFinalOwnerProjections as peoplepayroll } from '@erpx/people-payroll-server/public/workflow-final-owner-projections';
import { selectHeadSql, tableExistsGuardSql } from '../../../modules/workflow/server/src/adapters/closed-projection-sources';
import { approvalDecisionsSql, approvalInstancesSql, approvalStepsSql, auditEventsSql } from '../../../modules/workflow/server/src/adapters/approval-projection-sources';
import { approverUnionProjectionSql } from '../../../modules/workflow/server/src/adapters/json-each-sources';
const jsonEachSql = (expr: string) => `SELECT value FROM erpx_json_each(${expr})`;
const jsonEachApproverPoolSql = (poolExpr: string) => jsonEachSql(`COALESCE(${poolExpr},'[]')`);
const approvalStepsByInstanceSql = 'SELECT * FROM approval_steps WHERE instance_id=? ORDER BY ordinal';
const approvalStepByOrdinalSql = async (columns: string) => `${await selectHeadSql()}${columns} FROM approval_steps WHERE instance_id=? AND ordinal=?`;
import { participantSql } from '../../../modules/workflow/server/src/adapters/approval-participant-projection';
import { lockWorkApprovalSettlementSources, workTaskApprovalSourceLocks } from '../../../modules/workflow/server/src/adapters/work-package-obligation-sources';
import { expenseNativeEffects } from '../../../modules/workflow/server/src/adapters/expense-native-effects';
import { hospitalityOwnerProjectionSources } from '../../../modules/workflow/server/src/adapters/hospitality-owner-projection-sources';
import { financeSourceRevisionSql } from '../../../modules/workflow/server/src/adapters/finance-ai-revision-sources';
import { peoplePayrollFinalOwnerProjections } from '../../../modules/workflow/server/src/adapters/people-payroll-final-owner-projections';
import { nativeFlowPlanningPorts } from '../../../modules/workflow/server/src/adapters/flow-planning-ports';
import { setNativeFinanceReadTransportForTest } from '../../../modules/finance/server/src/adapters/native-finance-read';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const srcRoot = resolve(__dirname, '../../../modules/workflow/server/src');
const src = (rel: string) => readFile(resolve(srcRoot, rel), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
type Oracle = readonly [digest: string, length: number, binds: number];
const check = (sql: string, [digest, length, binds]: Oracle) => {
  expect(sha(sql)).toBe(digest);
  expect(sql.length).toBe(length);
  expect((sql.match(/\?/g) ?? []).length).toBe(binds);
};

// Fragment values from the production successors: planned fragment kinds
// where the adapters export them, template literals for the module-private
// heads now rendered inside the Rust whole-guard kinds.
const fragmentsOf = async () => {
  const peoplePayroll = await peoplePayrollFinalOwnerProjections();
  return {
  selectHead: await selectHeadSql(),
  tableExistsGuard: await tableExistsGuardSql('{table}', '{tail}'),
  jsonEach: jsonEachSql('{expr}'),
  approvalInstances: await approvalInstancesSql(),
  approvalSteps: await approvalStepsSql(),
  auditEvents: await auditEventsSql(),
  approvalDecisions: await approvalDecisionsSql(),
  approvalInstanceStatePrefix: "EXISTS(SELECT 1 FROM approval_instances WHERE id=? AND version=? AND state='",
  pendingInstanceAndStep: "EXISTS(SELECT 1 FROM approval_instances WHERE id=? AND version=? AND state='pending' AND current_step=?) AND EXISTS(SELECT 1 FROM approval_steps WHERE id=? AND ",
  noApprovalStepExists: "NOT EXISTS(SELECT 1 FROM approval_steps",
  participant: "EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='{kind}' AND ai.record_id={alias}.id AND ai.company_id={alias}.company_id AND EXISTS(SELECT 1 FROM ({union}) participant WHERE iam_same_person(participant.user_id,{user},ai.company_id)){role})",
  participantRoleCheck: " AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 {from} WHERE aa.id={active} AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id)))",
  orderFulfilledExists: "WHEN d.state='fulfilled' AND EXISTS(SELECT 1 {from} ",
  flowDefaultsMaxRevision: "SELECT COALESCE(MAX(revision),0)",
  approvalIndex: "(SELECT current_step FROM approval_instances WHERE company_id=d.company_id AND record_id=d.id ORDER BY insertion_order DESC LIMIT 1)",
  expensePolicyExists: "EXISTS(SELECT 1 FROM approval_steps s JOIN approval_instances i ON i.id=s.instance_id WHERE i.record_type='expense' AND i.record_id=d.id AND i.company_id=d.company_id AND s.ordinal={index} AND jsonb_exists(s.route_snapshot_json::jsonb,'departmentPolicyVersion'))",
  payrollPaymentBatch: "(SELECT CASE status WHEN 'draft' THEN 'payment_draft' WHEN 'approved' THEN 'payment_approved' WHEN 'exported' THEN 'payment_exported' WHEN 'partially_settled' THEN 'payment_partially_settled' WHEN 'settled' THEN 'payment_settled' ELSE 'posted' END {from} ",
  financeSourceRevision: await financeSourceRevisionSql(),
  payrollCancellationFlowRoutesFrom: peoplePayroll.payroll_cancellation_flow_routes_f_from,
  peopleLifecycleCommandReceiptsFrom: peoplePayroll.people_lifecycle_command_receipts_from,
  };
};

// Oracles captured from the retired TypeScript literals at HEAD 2c31e013 and
// re-measured before the r55 contract consumer move. The same digests are
// pinned by the Rust owner contract test in domain/read_fragments.rs.
const contractOracles: Record<string, Oracle> = {
  selectHead: ['976e3c585c9435e5846708abb0cdf6cb9cb4ce733ddfe7924fd29b6e43141ddb', 7, 0],
  tableExistsGuard: ['4e35fec929aa42bf7155c9a03e7e0632614841ba3a09b22cf40a620ba405b95e', 41, 0],
  jsonEach: ['a0dac20155c06addc155ecf0cc352a67c453256ce94c82d4a19c931bd8ad8b3d', 40, 0],
  approvalInstances: ['0ead25b9add24af95a1dbed3c02b4765ee85c4948b1e86d9c981ccce8170fbfe', 251, 0],
  approvalSteps: ['8ef0cce32ed76153265573b847df84d734e1d1cae633c5e129899479d8ed5cd0', 161, 0],
  auditEvents: ['b2cb1c386524f7cc7b2a821639165f1e3b1174b4aee3b1abf4044668b74e34bd', 161, 0],
  approvalDecisions: ['2ea420e0cfd5d4ee44a434b794bcda4eec8e536734d586c07a81e074d03c4081', 220, 0],
  approvalInstanceStatePrefix: ['bd81d7afd58ef3e0724e31ae6b80aa63fb509332eb2e84b8a870a263737fa425', 76, 2],
  pendingInstanceAndStep: ['4ec2791843403261db2a55cb5b152f4ae22e6ffdd933bedf16178c24296a9903', 160, 4],
  noApprovalStepExists: ['229084d5029d20e74ab83d16ef5384883a2356b225c2abe78d4d6b648551baae', 39, 0],
  participant: ['76fac731a6bf439305e45d18131fbcfb30a3d752a98d33f1902dc3ad9eb183b6', 305, 0],
  participantRoleCheck: ['1eca9519dfe30f53e183c5b38fef98fc3f291f9d720a2f5963b531bbc87b0c57', 666, 0],
  orderFulfilledExists: ['8c2615e1a97bfa79530badbfde9dbb483a7dcc34611516d6538087703af5467c', 52, 0],
  flowDefaultsMaxRevision: ['347395e653aa35d75b24906ef1a31338a0e8fdaa5c3eead29ada02a3cbd16d1f', 32, 0],
  approvalIndex: ['3d7d9d3456bd774c813c84322b5168984518d187c20c19f7e8e17dbe604de721', 132, 0],
  expensePolicyExists: ['d17b321b24d006fa0cbd8c6ef036e2af42b33a5621bc683f8ac28861a7d39519', 262, 0],
  payrollPaymentBatch: ['2a8aebed131f5f41f738fd2bb9990739fc7186d7a432b33baf7918cdc5e6c4ff', 255, 0],
  financeSourceRevision: ['42dd5c64614ccc6ffee4486464e43775ecac48015e4bba59124eccba2faeaadc', 316, 1],
  payrollCancellationFlowRoutesFrom: ['2dd40b31ce9f7af5581a9ab7f6c56804c0ec11e2b01d43673da13c9bc416d2b9', 120, 0],
  peopleLifecycleCommandReceiptsFrom: ['997135dc314cc6b9702482d0a85f240c573e6906612a2bc4619f2e3e3e2a776b', 159, 0],
};

const renderedOracles: Record<string, Oracle> = {
  approvalStepsByInstance: ['0f8d3ba9d9decb60d659b143be773bb571cb370ce8d70528e00cef770c8228ec', 65, 1],
  jsonEachStep: ['7669a54f69f0be1c24e7f6520f3e0fa7b07aca9c3d9572e83df3472df465d7d6', 71, 0],
  jsonEachPlain: ['4c5e4225e21b00864c9de586ecf3e5dd59efb4a4b4d07055cfed39904aa9ed19', 67, 0],
  approverUnionStep: ['4c09727eea0919c54ccf999dd7212523b041d9de4410a7712ae92382872eacf4', 113, 0],
  approverUnionPlain: ['f999825bd2020c65d6f9ec51a144e61e83859272c7c435ec9b4a459de38f709c', 97, 0],
  participantPlain: ['5b3b0e4194bba62db74eef5f02b03810e5b505de93e03323c8c41d7a08e2c22e', 387, 1],
  participantRole: ['f62f6736097f8d0a7e5dc9b33e3816365e80765ff5a975febb98d6d1d64f534d', 1249, 1],
  hospitalityDecisions: ['2ea420e0cfd5d4ee44a434b794bcda4eec8e536734d586c07a81e074d03c4081', 220, 0],
  financeSourceRevision: ['42dd5c64614ccc6ffee4486464e43775ecac48015e4bba59124eccba2faeaadc', 316, 1],
  workflowApprovalsStepsFrom: ['910d557f97e4c40b2f3c754ae8e3518dab1b862f04e492afd135e4e974383b5c', 183, 0],
  workflowApprovalsInstancesFrom: ['c2325764446a7e07f7fc747168da877ac159a115741bf5fcfb43e6d3f16ca533', 277, 0],
};

// Full rendered recipient SQL for each flow kind, captured at HEAD 2c31e013
// before the r55 contract consumer move.
const flowOracles: Record<string, Oracle> = {
  expense: ['7ec7288830d4a9df50dd3b1bd13dd789a61945934eea428502fdd99ca22ca5a7', 882, 0],
  order: ['77e6b09f44ffd7f5078bfcb17d5956946d7190d3d8f9bfe4ec698abce1a80b71', 994, 0],
  payroll: ['cf2c371934edfac90bdc38d87009a7d1ff83635ac37bb124da3980f10b236bde', 795, 0],
  leave: ['edca0d938af1c559a5bdc6fd0c9b20b894ca67b92cb34274790cdd629b1917c8', 259, 0],
  staff_task: ['b00580a7715ce1e0741a90d1aca3a3feebae966d8e911fc2d1899979240b0df8', 513, 0],
  request: ['944ab314879f927729699e068e56b981bac0189f2c723aa4cb04f8e1ce15330c', 694, 0],
};

// Independent oracle for the native-planned finance_journals JOIN fragment
// spliced into the order recipient SQL (kind finance_rd_owner_projection_finance_journals_join).
const FINANCE_JOURNALS_JOIN_SQL = 'JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j';

const db = {
  prepare: (sql: string) => ({ bind: (...values: unknown[]) => ({ sql, values }), all: () => ({ results: [] }), first: () => null }),
  batch: () => ({}),
} as unknown as SqlDatabase;
const actor = { companyId: 'co', userId: 'u', role: 'staff', assignmentId: 'a', holdingSlug: 'h', holdingId: 'i' };

describe('r55 owner-tail read-fragment contract consumers', () => {
  it('pins every contract fragment byte-identically to the retired TypeScript literals', async () => {
    const fragments = await fragmentsOf();
    expect(Object.keys(fragments)).toHaveLength(Object.keys(contractOracles).length);
    for (const [key, oracle] of Object.entries(contractOracles)) {
      const sql = (fragments as Record<string, string>)[key];
      expect(sql, key).toBeDefined();
      check(sql!, oracle);
    }
    expect(fragments.selectHead).toBe('SELECT ');
    expect(fragments.jsonEach).toBe('SELECT value FROM erpx_json_each({expr})');
  });

  it('keeps every retired fragment read-only and placeholder-closed', async () => {
    const fragments = await fragmentsOf();
    const allowed = ['{table}', '{tail}', '{expr}', '{kind}', '{alias}', '{union}', '{user}', '{role}', '{from}', '{active}', '{index}'];
    for (const [key, sql] of Object.entries(fragments)) {
      expect(sql, key).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|RETURNING|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|;/i);
      for (const token of sql.match(/\{[a-zA-Z]+\}/g) ?? []) expect(allowed, `${key}:${token}`).toContain(token);
    }
  });

  it('keeps consumers off the retired JSON contract with byte-identical successors', async () => {
    const consumers = [
      'adapters/approval-projection-sources.ts',
      'adapters/hospitality-owner-projection-sources.ts',
      'adapters/json-each-sources.ts',
      'adapters/approval-participant-projection.ts',
      'adapters/flow-planning-ports.ts',
      'adapters/finance-ai-revision-sources.ts',
      'adapters/closed-projection-sources.ts',
      'adapters/people-payroll-final-owner-projections.ts',
      'adapters/approval-planning.ts',
    ];
    for (const file of consumers) {
      const text = await src(file);
      expect(text, file).not.toContain('contract.');
      expect(text, file).not.toContain('workflow-read-fragments-sql.json');
    }
    const flowText = await src('adapters/flow-planning-ports.ts');
    expect(flowText).toContain('await financeFinalOwnerProjections()');
    expect(flowText).not.toContain('financeFinalSources');
    await expect(src('workflow-read-fragments-sql.json')).rejects.toThrow();
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    // fam6 widened stamp: every fragment is planned by a Rust kind, so
    // owner TS carries no statement head at all (0 split SELECT).
    expect(total).toBe(0);
  });

  it('emits the rendered fragment family byte-identically', async () => {
    const hospitality = await hospitalityOwnerProjectionSources();
    const peoplePayroll = await peoplePayrollFinalOwnerProjections();
    const rows: [keyof typeof renderedOracles, string][] = [
      ['approvalStepsByInstance', approvalStepsByInstanceSql],
      ['jsonEachStep', jsonEachSql("COALESCE(ast.approver_pool_json,'[]')")],
      ['jsonEachPlain', jsonEachApproverPoolSql('approver_pool_json')],
      ['approverUnionStep', await approverUnionProjectionSql('step')],
      ['approverUnionPlain', await approverUnionProjectionSql('plain')],
      ['participantPlain', await participantSql('leave', 'd')],
      ['participantRole', await participantSql('leave', 'd', '?', 'aa1')],
      ['hospitalityDecisions', hospitality.approval_decisions],
      ['financeSourceRevision', await financeSourceRevisionSql()],
      ['workflowApprovalsStepsFrom', peoplePayroll.workflow_approvals_facts_approval_steps_from],
      ['workflowApprovalsInstancesFrom', peoplePayroll.workflow_approvals_facts_approval_instances_from],
    ];
    for (const [key, sql] of rows) check(sql, renderedOracles[key]);
  });

  it('records genuine cross-owner projections instead of copying them', async () => {
    const contract = await src('domain/read_fragments.rs');
    const fragments = await fragmentsOf();
    for (const key of ['participantRoleCheck', 'orderFulfilledExists', 'payrollPaymentBatch']) {
      expect(fragments[key as keyof typeof fragments], key).toContain('{from}');
    }
    expect(await participantSql('leave', 'd', '?', 'aa1')).toContain((await identityaccess()).approval_participant_projection_assignments_aa_from);
    expect(await participantSql('leave', 'd', '?', 'aa1')).toContain('FROM assignments) aa');
    const contractProd = contract.split('#[cfg(test)]')[0];
    for (const copied of [
      'FROM (SELECT "id","user_id","role"',
      'FROM (SELECT "id","order_id"',
      'FROM (SELECT "id","company_id","source_type"',
      'FROM (SELECT "id","company_id","actor_id"',
    ]) {
      expect(contractProd).not.toContain(copied);
    }
    expect((await commerce()).flow_routing_commerce_fulfillments_f_from).toContain('FROM commerce_fulfillments');
    expect(peoplepayroll().flow_routing_hr_payment_batches_from).toContain('FROM hr_payment_batches');
  });

  it('keeps the six flow-kind recipient SQL strings byte-identical', async () => {
    const ports = nativeFlowPlanningPorts(db);
    // Non-order kinds resolve without the native finance plan: the finance
    // splice is lazy per order branch, never planned at import or call setup.
    notifications.length = 0;
    await ports.flowAfterEffects(actor as never, 'cmd-key', 'expense' as never, 'rec-1');
    expect(notifications[0]?.recipientSql, 'expense').toBeDefined();
    check(notifications[0]!.recipientSql, flowOracles.expense);
    // The order branch awaits the native-planned finance JOIN fragment;
    // stub the planner transport to the byte oracle by kind (W587 pattern).
    const envKey = 'ERPX_NATIVE_FINANCE_READ_CONFIG';
    const original = process.env[envKey];
    process.env[envKey] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44992',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001', companyId: 'company' }],
    });
    setNativeFinanceReadTransportForTest((url, init) => fetch(url, init));
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
      if (body.kind !== 'finance_rd_owner_projection_finance_journals_join') throw new Error(`unstubbed finance kind ${body.kind}`);
      return new Response(JSON.stringify({ data: { statements: [{ sql: FINANCE_JOURNALS_JOIN_SQL, values: body.values }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    try {
      for (const [kind, oracle] of Object.entries(flowOracles)) {
        notifications.length = 0;
        await ports.flowAfterEffects(actor as never, 'cmd-key', kind as never, 'rec-1');
        const recipient = notifications[0]?.recipientSql;
        expect(recipient, kind).toBeDefined();
        check(recipient!, oracle);
      }
    } finally {
      if (original === undefined) delete process.env[envKey];
      else process.env[envKey] = original;
      vi.unstubAllGlobals();
      setNativeFinanceReadTransportForTest((url, init) => fetch(url, init));
    }
  });
});

describe('native read-source planner consumers (retire.workflow.next-read-family-4)', () => {
  const capture = () => {
    const calls: { sql: string; binds: unknown[] }[] = [];
    const stmt = (sql: string) => ({
      bind(...values: unknown[]) { calls.push({ sql, binds: values }); return this; },
      first() { return undefined; },
      all() { return { results: [] as unknown[] }; },
      run() { return { changes: 0 }; },
    });
    return { db: { prepare: (sql: string) => stmt(sql) } as unknown as SqlDatabase, calls };
  };

  // Stub the wave3 planner transport: kind -> byte-oracle SQL, echoes binds.
  // The fake db then captures the planned statement the lazy bridge prepares.
  const overrideIndependentCondition = "NOT iam_same_person(?, ?, ?) AND (?::text IS NULL OR NOT iam_same_person(?, ?, ?)) AND NOT EXISTS(SELECT 1 FROM approval_steps s WHERE s.instance_id=? AND s.ordinal<? AND s.state='approved' AND iam_same_person(s.approver_user_id,?,?))";
  const plannedSql: Record<string, string> = {
    wf_native_lock_work_settlement_sources: 'LOCK TABLE approval_instances,approval_steps,approval_decisions,outbox_events IN SHARE MODE',
    wf_native_lock_work_task_sources: 'LOCK TABLE approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE',
    wf_native_command_assertion_clear: 'DELETE FROM command_assertions WHERE command_id=?',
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

  it('pins planner-kind bytes to the retired generators and the override-independent condition literal', async () => {
    check(approvalStepsByInstanceSql, renderedOracles.approvalStepsByInstance);
    check(await approvalStepByOrdinalSql('*'), ['486aaec0293b28eb016fb3a8901ba98c001005bfb64ad76d8e195aa3b4297d1c', 62, 2]);
    check(await approvalStepByOrdinalSql('approver_user_id'), ['79304a2a36a5065f6ddcc8776269d468a556948fe1043efe16e69d62ee112204', 77, 2]);
    check(overrideIndependentCondition, ['fff7b1f0a451b59c51edf63cac7f2aaab30b05d7536d803aa455f7146828a3d0', 234, 11]);
    const [legal, planning] = await Promise.all([
      src('adapters/legal-approval-facts.ts'),
      src('adapters/approval-planning.ts'),
    ]);
    expect(legal).toContain("'wf_native_approval_steps_by_instance'");
    expect(legal).toContain("'wf_native_read_approval_step_by_ordinal'");
    expect(legal).toContain("'wf_native_read_approval_step_approver_by_ordinal'");
    expect(planning).toContain("'wf_native_override_independent_assertion'");
  });

  it('executes the settlement and task-source held statements through the native transport', async () => {
    const settlement = capture();
    await lockWorkApprovalSettlementSources(settlement.db);
    expect(settlement.calls).toEqual([{ sql: 'LOCK TABLE approval_instances,approval_steps,approval_decisions,outbox_events IN SHARE MODE', binds: [] }]);
    const task = capture();
    const taskLocks = await workTaskApprovalSourceLocks(task.db);
    expect(task.calls).toEqual([{ sql: 'LOCK TABLE approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE', binds: [] }]);
    expect(typeof taskLocks.first).toBe('function');
    expect(typeof taskLocks.all).toBe('function');
    expect(typeof taskLocks.run).toBe('function');
  });

  it('clears expense assertions through the db-bound planned statement', async () => {
    const { db, calls } = capture();
    await expenseNativeEffects(db).clearAssertions({ commandId: 'cmd-3' }).run();
    expect(calls).toEqual([{ sql: 'DELETE FROM command_assertions WHERE command_id=?', binds: ['cmd-3'] }]);
  });

  it('leaves no held literals or inline condition templates in the retired adapters', async () => {
    const [settlement, expense, planning] = await Promise.all([
      src('adapters/work-package-obligation-sources.ts'),
      src('adapters/expense-native-effects.ts'),
      src('adapters/approval-planning.ts'),
    ]);
    expect(settlement).not.toContain('LOCK TABLE');
    expect(settlement).toContain("'wf_native_lock_work_settlement_sources'");
    expect(settlement).toContain("'wf_native_lock_work_task_sources'");
    expect(expense).toContain('nativePlannedClear');
    expect(expense).not.toContain('nativeStatement');
    expect(planning).toContain("'wf_native_override_independent_assertion'");
    expect(planning).not.toContain('assertionConditions');
    expect(planning).not.toContain('iam_same_person(s.approver_user_id,?,?)');
  });
});
