import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
const notifications: { recipientSql: string; kind: string }[] = [];
vi.mock('@erpx/collaboration-server/adapters/native-workflow-notification', () => ({
  stageWorkflowNotification: vi.fn(async (_db: unknown, _actor: unknown, input: { recipientSql: string; kind: string }) => {
    notifications.push(input);
    return { sql: 'SELECT native-notification', values: [] };
  }),
}));
import { workflowFinalOwnerProjections as identityaccess } from '@erpx/identity-access-server/public/workflow-final-owner-projections';
import { workflowFinalOwnerProjections as commerce } from '@erpx/commerce-server/public/workflow-final-owner-projections';
import { workflowFinalOwnerProjections as peoplepayroll } from '@erpx/people-payroll-server/public/workflow-final-owner-projections';
import { requestAiUsageProjectionSql } from '../../../modules/records/server/src/adapters/ai-usage-projection';
import { fragments, fill } from '../../../modules/workflow/server/src/adapters/read-fragments';
import { selectHeadSql } from '../../../modules/workflow/server/src/adapters/closed-projection-sources';
import { approverUnionProjectionSql } from '../../../modules/workflow/server/src/adapters/json-each-sources';
const jsonEachSql = (expr: string) => fill(fragments.jsonEach, { expr });
const jsonEachApproverPoolSql = (poolExpr: string) => jsonEachSql(`COALESCE(${poolExpr},'[]')`);
const approvalStepsByInstanceSql = `${fragments.approvalStepsStar} WHERE instance_id=? ORDER BY ordinal`;
const approvalStepByOrdinalSql = (columns: string) => `${selectHeadSql}${columns} FROM approval_steps WHERE instance_id=? AND ordinal=?`;
import { participantSql } from '../../../modules/workflow/server/src/adapters/approval-participant-projection';
import { lockWorkApprovalSettlementSources, workTaskApprovalSourceLocks } from '../../../modules/workflow/server/src/adapters/work-package-obligation-sources';
const workApprovalSettlementSources = { instances: `${fragments.approvalInstancesStarWhere}record_type='task'`, steps: fragments.approvalStepsStar, decisions: fragments.workSettlementDecisions, routineOutbox: fragments.workSettlementRoutineOutbox, routineAudits: fragments.workSettlementRoutineAudits } as const;
import { expenseNativeEffects } from '../../../modules/workflow/server/src/adapters/expense-native-effects';
import { clearAssertionSql } from '../../../modules/workflow/server/src/adapters/native-command-assertion-sql';
import { hospitalityOwnerProjectionSources } from '../../../modules/workflow/server/src/adapters/hospitality-owner-projection-sources';
import { financeSourceRevisionSql } from '../../../modules/workflow/server/src/adapters/finance-ai-revision-sources';
import { peoplePayrollFinalOwnerProjections } from '../../../modules/workflow/server/src/adapters/people-payroll-final-owner-projections';
const financeAiRequestUsageSql = fill(fragments.financeAiRequestUsage, { from: `FROM (${requestAiUsageProjectionSql}) request_ai_usage` });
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

// Oracles captured from the retired TypeScript literals at HEAD 2c31e013 and
// re-measured before the r55 contract consumer move. The same digests are
// pinned by the Rust owner contract test in domain/read_fragments.rs.
const contractOracles: Record<string, Oracle> = {
  selectHead: ['976e3c585c9435e5846708abb0cdf6cb9cb4ce733ddfe7924fd29b6e43141ddb', 7, 0],
  tableExistsGuard: ['4e35fec929aa42bf7155c9a03e7e0632614841ba3a09b22cf40a620ba405b95e', 41, 0],
  jsonEach: ['a0dac20155c06addc155ecf0cc352a67c453256ce94c82d4a19c931bd8ad8b3d', 40, 0],
  approvalInstances: ['0ead25b9add24af95a1dbed3c02b4765ee85c4948b1e86d9c981ccce8170fbfe', 251, 0],
  approvalSteps: ['8ef0cce32ed76153265573b847df84d734e1d1cae633c5e129899479d8ed5cd0', 161, 0],
  approvalStepsStar: ['22f3316f2549b3bc73815dfccb7e0bf81594845020f5bca761421ff25f4b60a9', 28, 0],
  approvalInstancesStarWhere: ['713c174272c475236e4401bb8aa09fc19804f1c9ea2d5f5b957e5b818fec6b0e', 39, 0],
  auditEvents: ['b2cb1c386524f7cc7b2a821639165f1e3b1174b4aee3b1abf4044668b74e34bd', 161, 0],
  approvalDecisions: ['2ea420e0cfd5d4ee44a434b794bcda4eec8e536734d586c07a81e074d03c4081', 220, 0],
  projectWorkerAudit: ['89cff893905a6d02c66bba6158532fac81d8831244bf189161a14b6fc6d6cb09', 67, 0],
  projectWorkerOutbox: ['a3c74f02557852c3f6a06f01f26d29442395c6a4ae3d32d54dcc4b1357430f8c', 94, 0],
  workSettlementDecisions: ['854d3725b1f5c18276fd4591f900e3e506fae71eba79f4b18d43d21d439118c6', 32, 0],
  workSettlementRoutineOutbox: ['54abed05de6c04057ff2dc157e15999dd54dcfcff084dd5e660de50f1792fd11', 93, 0],
  workSettlementRoutineAudits: ['57ce80d075bc36cc4a389c0e2045a8840f9b3ba2c46072a4540761d6a4a481c3', 89, 0],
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
  financeAiRequestUsage: ['06cf16d1ee1bd3184d75045f923163d0ec01e956f9de51125aa90755743d31a5', 30, 0],
  payrollCancellationFlowRoutesFrom: ['2dd40b31ce9f7af5581a9ab7f6c56804c0ec11e2b01d43673da13c9bc416d2b9', 120, 0],
  peopleLifecycleCommandReceiptsFrom: ['997135dc314cc6b9702482d0a85f240c573e6906612a2bc4619f2e3e3e2a776b', 159, 0],
  projectWorkerReceipts: ['3016f19e0afb66da46057451225ff90292f486b9cbdebbba3ae1dc5358043401', 95, 0],
};

const renderedOracles: Record<string, Oracle> = {
  approvalStepsByInstance: ['0f8d3ba9d9decb60d659b143be773bb571cb370ce8d70528e00cef770c8228ec', 65, 1],
  jsonEachStep: ['7669a54f69f0be1c24e7f6520f3e0fa7b07aca9c3d9572e83df3472df465d7d6', 71, 0],
  jsonEachPlain: ['4c5e4225e21b00864c9de586ecf3e5dd59efb4a4b4d07055cfed39904aa9ed19', 67, 0],
  approverUnionStep: ['4c09727eea0919c54ccf999dd7212523b041d9de4410a7712ae92382872eacf4', 113, 0],
  approverUnionPlain: ['f999825bd2020c65d6f9ec51a144e61e83859272c7c435ec9b4a459de38f709c', 97, 0],
  participantPlain: ['5b3b0e4194bba62db74eef5f02b03810e5b505de93e03323c8c41d7a08e2c22e', 387, 1],
  participantRole: ['f62f6736097f8d0a7e5dc9b33e3816365e80765ff5a975febb98d6d1d64f534d', 1249, 1],
  settlementInstances: ['8d891268431b4110a0719db9e7c9fb4a74ce553d0dac6e73123c944a445b2b28', 57, 0],
  settlementSteps: ['22f3316f2549b3bc73815dfccb7e0bf81594845020f5bca761421ff25f4b60a9', 28, 0],
  settlementDecisions: ['854d3725b1f5c18276fd4591f900e3e506fae71eba79f4b18d43d21d439118c6', 32, 0],
  settlementRoutineOutbox: ['54abed05de6c04057ff2dc157e15999dd54dcfcff084dd5e660de50f1792fd11', 93, 0],
  settlementRoutineAudits: ['57ce80d075bc36cc4a389c0e2045a8840f9b3ba2c46072a4540761d6a4a481c3', 89, 0],
  evidenceReceipts: ['3016f19e0afb66da46057451225ff90292f486b9cbdebbba3ae1dc5358043401', 95, 0],
  evidenceAudit: ['89cff893905a6d02c66bba6158532fac81d8831244bf189161a14b6fc6d6cb09', 67, 0],
  evidenceOutbox: ['a3c74f02557852c3f6a06f01f26d29442395c6a4ae3d32d54dcc4b1357430f8c', 94, 0],
  hospitalityDecisions: ['2ea420e0cfd5d4ee44a434b794bcda4eec8e536734d586c07a81e074d03c4081', 220, 0],
  financeSourceRevision: ['42dd5c64614ccc6ffee4486464e43775ecac48015e4bba59124eccba2faeaadc', 316, 1],
  financeAiRequestUsage: ['00f3e6e24002bcfeea3bc7cbe2125c808228df5b1d86fd7b96fd411b788fd362', 179, 0],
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
  it('pins every contract fragment byte-identically to the retired TypeScript literals', () => {
    expect(Object.keys(fragments)).toHaveLength(Object.keys(contractOracles).length);
    for (const [key, oracle] of Object.entries(contractOracles)) {
      const sql = (fragments as Record<string, string>)[key];
      expect(sql, key).toBeDefined();
      check(sql!, oracle);
    }
    expect(fragments.selectHead).toBe('SELECT ');
    expect(fragments.jsonEach).toBe('SELECT value FROM erpx_json_each({expr})');
    expect(fragments.workSettlementRoutineOutbox).toContain("event_type='task.generated'");
  });

  it('keeps every retired fragment read-only and placeholder-closed', () => {
    const allowed = ['{table}', '{tail}', '{expr}', '{kind}', '{alias}', '{union}', '{user}', '{role}', '{from}', '{active}', '{index}'];
    for (const [key, sql] of Object.entries(fragments)) {
      expect(sql, key).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|RETURNING|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|;/i);
      for (const token of sql.match(/\{[a-zA-Z]+\}/g) ?? []) expect(allowed, `${key}:${token}`).toContain(token);
    }
  });

  it('keeps consumers on the contract and removes all owner TS statement literals', async () => {
    const consumers: Record<string, string[]> = {
      'adapters/approval-projection-sources.ts': ['auditEvents'],
      'adapters/hospitality-owner-projection-sources.ts': ['approvalDecisions'],
      'adapters/json-each-sources.ts': ['jsonEach'],
      'adapters/approval-participant-projection.ts': ['participant', 'participantRoleCheck'],
      'adapters/flow-planning-ports.ts': ['orderFulfilledExists', 'flowDefaultsMaxRevision', 'approvalIndex', 'expensePolicyExists', 'payrollPaymentBatch'],
      'adapters/finance-ai-revision-sources.ts': ['financeSourceRevision'],
    };
    for (const [file, keys] of Object.entries(consumers)) {
      const text = await src(file);
      for (const key of keys) expect(text, `${file}:${key}`).toContain(`fragments.${key}`);
    }
    const flowText = await src('adapters/flow-planning-ports.ts');
    expect(flowText).toContain('await financeFinalOwnerProjections()');
    expect(flowText).not.toContain('financeFinalSources');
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

  it('emits the rendered fragment family byte-identically', () => {
    const rows: [keyof typeof renderedOracles, string][] = [
      ['approvalStepsByInstance', approvalStepsByInstanceSql],
      ['jsonEachStep', jsonEachSql("COALESCE(ast.approver_pool_json,'[]')")],
      ['jsonEachPlain', jsonEachApproverPoolSql('approver_pool_json')],
      ['approverUnionStep', approverUnionProjectionSql('step')],
      ['approverUnionPlain', approverUnionProjectionSql('plain')],
      ['participantPlain', participantSql('leave', 'd')],
      ['participantRole', participantSql('leave', 'd', '?', 'aa1')],
      ['settlementInstances', workApprovalSettlementSources.instances],
      ['settlementSteps', workApprovalSettlementSources.steps],
      ['settlementDecisions', workApprovalSettlementSources.decisions],
      ['settlementRoutineOutbox', workApprovalSettlementSources.routineOutbox],
      ['settlementRoutineAudits', workApprovalSettlementSources.routineAudits],
      ['evidenceReceipts', fragments.projectWorkerReceipts],
      ['evidenceAudit', fragments.projectWorkerAudit],
      ['evidenceOutbox', fragments.projectWorkerOutbox],
      ['hospitalityDecisions', hospitalityOwnerProjectionSources.approval_decisions],
      ['financeSourceRevision', financeSourceRevisionSql],
      ['financeAiRequestUsage', financeAiRequestUsageSql],
      ['workflowApprovalsStepsFrom', peoplePayrollFinalOwnerProjections().workflow_approvals_facts_approval_steps_from],
      ['workflowApprovalsInstancesFrom', peoplePayrollFinalOwnerProjections().workflow_approvals_facts_approval_instances_from],
    ];
    for (const [key, sql] of rows) check(sql, renderedOracles[key]);
  });

  it('records genuine cross-owner projections instead of copying them', async () => {
    const contract = await src('workflow-read-fragments-sql.json');
    for (const key of ['participantRoleCheck', 'orderFulfilledExists', 'payrollPaymentBatch', 'financeAiRequestUsage']) {
      expect(fragments[key as keyof typeof fragments], key).toContain('{from}');
    }
    expect(participantSql('leave', 'd', '?', 'aa1')).toContain(identityaccess().approval_participant_projection_assignments_aa_from);
    expect(participantSql('leave', 'd', '?', 'aa1')).toContain('FROM assignments) aa');
    expect(financeAiRequestUsageSql).toContain(`FROM (${requestAiUsageProjectionSql}) request_ai_usage`);
    expect(financeAiRequestUsageSql).toContain('FROM request_ai_usage) request_ai_usage');
    for (const copied of [
      'FROM (SELECT "id","user_id","role"',
      'FROM (SELECT "id","order_id"',
      'FROM (SELECT "id","company_id","source_type"',
      'FROM (SELECT "id","company_id","actor_id"',
    ]) {
      expect(contract).not.toContain(copied);
    }
    expect(commerce().flow_routing_commerce_fulfillments_f_from).toContain('FROM commerce_fulfillments');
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

describe('native read-source contract consumers (retire.workflow.next-read-family-1)', () => {
  const readJson = async (name: string) =>
    JSON.parse(await readFile(resolve(srcRoot, `adapters/${name}`), 'utf8')) as Record<string, string>;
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

  it('pins contract bytes to the retired generators and the override-independent condition literal', async () => {
    const [contract, conditions] = await Promise.all([
      readJson('native-workflow-read-sources.json'),
      readJson('native-workflow-assertion-conditions.json'),
    ]);
    expect(contract.approvalStepsByInstance).toBe(approvalStepsByInstanceSql);
    expect(contract.approvalStepByOrdinal).toBe(approvalStepByOrdinalSql('*'));
    expect(contract.approvalStepApproverByOrdinal).toBe(approvalStepByOrdinalSql('approver_user_id'));
    expect(conditions.overrideIndependent).toBe("NOT iam_same_person(?, ?, ?) AND (?::text IS NULL OR NOT iam_same_person(?, ?, ?)) AND NOT EXISTS(SELECT 1 FROM approval_steps s WHERE s.instance_id=? AND s.ordinal<? AND s.state='approved' AND iam_same_person(s.approver_user_id,?,?))");
  });

  it('executes the settlement and task-source locks through the native transport', () => {
    const settlement = capture();
    lockWorkApprovalSettlementSources(settlement.db);
    expect(settlement.calls).toEqual([{ sql: 'LOCK TABLE approval_instances,approval_steps,approval_decisions,outbox_events IN SHARE MODE', binds: [] }]);
    const task = capture();
    const taskLocks = workTaskApprovalSourceLocks(task.db);
    expect(task.calls).toEqual([{ sql: 'LOCK TABLE approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE', binds: [] }]);
    expect(typeof taskLocks.first).toBe('function');
    expect(typeof taskLocks.all).toBe('function');
    expect(typeof taskLocks.run).toBe('function');
  });

  it('clears expense assertions through the native statement transport', () => {
    const { db, calls } = capture();
    expenseNativeEffects(db).clearAssertions({ commandId: 'cmd-3' });
    expect(calls).toEqual([{ sql: clearAssertionSql(), binds: ['cmd-3'] }]);
  });

  it('leaves no lock literals or inline condition templates in the retired adapters', async () => {
    const [settlement, expense, planning] = await Promise.all([
      src('adapters/work-package-obligation-sources.ts'),
      src('adapters/expense-native-effects.ts'),
      src('adapters/approval-planning.ts'),
    ]);
    expect(settlement).not.toContain('LOCK TABLE');
    expect(settlement).toContain('contract.workSettlementReadLock');
    expect(settlement).toContain('contract.workTaskSourceLock');
    expect(expense).toContain('nativeStatement');
    expect(planning).toContain('assertionConditions.overrideIndependent');
    expect(planning).not.toContain('iam_same_person(s.approver_user_id,?,?)');
  });
});
