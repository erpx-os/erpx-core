import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi, beforeEach } from 'vitest';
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
vi.mock('@erpx/commerce-server/public/workflow-final-owner-projections', () => ({
  workflowFinalOwnerProjections: async () => ({
    flow_routing_commerce_fulfillments_f_from: 'FROM (SELECT "id","order_id","number","fulfillment_date","created_by","created_at","journal_id","invoice_id","version","evidence_note" FROM commerce_fulfillments) f',
  }),
}));
vi.mock('@erpx/collaboration-server/adapters/native-workflow-notification', () => ({
  stageWorkflowNotification: vi.fn(async () => ({ sql: 'SELECT native-notification', values: [] })),
}));
vi.mock('@erpx/collaboration-server/adapters/native-workflow-invoicing-notification', () => ({
  stageWorkflowInvoicingNotification: vi.fn(async () => ({ sql: 'SELECT native-invoicing-notification', values: [] })),
}));
vi.mock('@erpx/platform-runtime-server/public/native/owner-write', () => ({
  nativeOwnerWriteStatement: vi.fn(() => ({ sql: 'SELECT native-owner-write', values: [] })),
}));
import { nativeWorkflowReadAll, nativeWorkflowReadFirst } from '../../../modules/workflow/server/src/adapters/native-workflow-read';
import { nativeApprovalPlanningPorts, expenseApprovalReadBatch } from '../../../modules/workflow/server/src/adapters/approval-planning';
import { nativeFlowPlanningPorts } from '../../../modules/workflow/server/src/adapters/flow-planning-ports';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { setNativeFinanceReadTransportForTest } from '../../../modules/finance/server/src/adapters/native-finance-read';

const readAll = vi.mocked(nativeWorkflowReadAll);
const readFirst = vi.mocked(nativeWorkflowReadFirst);

/** The retired TypeScript owner projection, reconstructed here so byte
 * identity is checked against an independent literal, not the registry copy. */
const hr = '"id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone"';
const nameLookup = (column: string) =>
  `(SELECT legal_name FROM (SELECT ${hr} FROM hr_people) hr_people WHERE company_id=i.company_id AND iam_same_person(user_id,d.${column},company_id) AND merged_into_id IS NULL LIMIT 1)`;
const historyProjection =
  `COALESCE(p.legal_name,d.actor_user_id) actor_name,${nameLookup('previous_approver_user_id')} previous_approver_name,${nameLookup('approver_user_id')} approver_name FROM approval_decisions d JOIN approval_instances i ON i.id=d.instance_id LEFT JOIN (SELECT ${hr} FROM hr_people) p ON p.user_id=d.actor_user_id AND p.company_id=i.company_id AND p.merged_into_id IS NULL`;
const singleHistorySql =
  `SELECT d.*,${historyProjection} WHERE i.record_type=? AND i.record_id=? AND i.company_id=? ORDER BY d.created_at,d.insertion_order`;
const batchHistorySql =
  `SELECT i.record_id batch_record_id,d.*,${historyProjection} WHERE i.record_type='expense' AND i.record_id IN(SELECT value FROM erpx_json_each(?)) AND i.company_id=? ORDER BY d.created_at,d.insertion_order`;
const previousCycleSql =
  'SELECT COALESCE(MAX(cycle),0) cycle FROM approval_instances WHERE record_type=? AND record_id=? AND phase=?';
const currentInstanceSql =
  'SELECT * FROM approval_instances WHERE record_type=? AND record_id=? AND company_id=? ORDER BY insertion_order DESC LIMIT 1';
const instanceByIdSql = 'SELECT * FROM approval_instances WHERE id=? AND company_id=?';
const stepsByInstanceSql = 'SELECT * FROM approval_steps WHERE instance_id=? ORDER BY ordinal';
const rustLiteral = (sql: string) => sql.replaceAll('"', '\\"');
/** Genuine finance journal join bytes, as pinned by the r55 recipient oracle. */
const FINANCE_JOURNALS_JOIN_SQL = 'JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j';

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

beforeEach(() => {
  readAll.mockClear();
  readFirst.mockClear();
  readAll.mockResolvedValue([]);
  readFirst.mockResolvedValue(null);
});

describe('approval point-read native cutover (r44)', () => {
  it('registers byte-identical, SELECT-only SQL with unchanged binds', async () => {
    const src = await readFile(new URL('../../../modules/workflow/server/src/domain/workflow_wave3.rs', import.meta.url), 'utf8');
    for (const [sql, binds] of [
      [previousCycleSql, 3],
      [singleHistorySql, 3],
      [batchHistorySql, 2],
    ] as const) {
      expect(src).toContain(rustLiteral(sql));
      expect(sql.startsWith('SELECT ')).toBe(true);
      expect((sql.match(/\?/g) ?? []).length).toBe(binds);
      expect(sql).toMatch(/approval_instances|approval_decisions/);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|RETURNING|;|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
  });

  it('readOpenApprovalPrevious emits no local SQL and keeps its exact binds', async () => {
    const { db, calls } = capture();
    const repo = nativeApprovalPlanningPorts(db).repository as unknown as {
      readOpenApprovalPrevious: (kind: string, id: string, phase: string, companyId: string) => Promise<unknown>;
    };
    await expect(repo.readOpenApprovalPrevious('expense', 'rec-1', 'start', 'co-1')).resolves.toBeNull();
    expect(calls).toEqual([]);
    expect(readFirst).toHaveBeenCalledWith('wf_native_open_approval_previous', ['expense', 'rec-1', 'start'], 'co-1', db);
    expect(readAll).not.toHaveBeenCalled();
  });

  it('readApprovalViewHistory emits no local SQL and keeps its exact binds', async () => {
    const { db, calls } = capture();
    const repo = nativeApprovalPlanningPorts(db).repository as unknown as {
      readApprovalViewHistory: (kind: string, id: string, companyId: string) => Promise<unknown>;
    };
    await expect(repo.readApprovalViewHistory('leave', 'rec-2', 'co-2')).resolves.toEqual({ results: [] });
    expect(calls).toEqual([]);
    expect(readAll).toHaveBeenCalledWith('wf_native_approval_view_history', ['leave', 'rec-2', 'co-2'], 'co-2', db);
    expect(readFirst).not.toHaveBeenCalled();
  });

  it('expense batch history uses the native batch kind with unchanged binds', async () => {
    const { db } = capture();
    const views = await expenseApprovalReadBatch(db, { companyId: 'co-3', userId: 'u', role: 'staff', assignmentId: 'a' }, ['rec-3']);
    expect(typeof views).toBe('function');
    expect(readAll).toHaveBeenCalledWith('wf_native_approval_view_history_batch', ['["rec-3"]', 'co-3'], 'co-3', db);
  });

  it('removes all three retired point-read SELECT literals from the adapter', async () => {
    const src = await readFile(new URL('../../../modules/workflow/server/src/adapters/approval-planning.ts', import.meta.url), 'utf8');
    expect(src).not.toContain('SELECT COALESCE(MAX(cycle),0) cycle FROM approval_instances');
    expect(src).not.toContain('COALESCE(p.legal_name,d.actor_user_id) actor_name');
    expect(src).not.toContain('batch_record_id,d.*');
    expect(src).toContain("'wf_native_open_approval_previous'");
    expect(src).toContain("'wf_native_approval_view_history'");
    expect(src).toContain("'wf_native_approval_view_history_batch'");
  });
});

describe('approval instance and step-list native cutover (r56)', () => {
  it('registers the three complete SELECTs byte-identically in the owner Rust registry', async () => {
    const rust = await readFile(new URL('../../../modules/workflow/server/src/domain/workflow_wave3.rs', import.meta.url), 'utf8');
    for (const [kind, sql, binds] of [
      ['wf_native_approval_instance_current', currentInstanceSql, 3],
      ['wf_native_approval_instance_by_id', instanceByIdSql, 2],
      ['wf_native_approval_steps_by_instance', stepsByInstanceSql, 1],
    ] as const) {
      expect(rust).toContain(sql);
      expect(rust).toContain(`pub const ${kind.toUpperCase()}: &str = "${kind}";`);
      expect(sql.startsWith('SELECT ')).toBe(true);
      expect((sql.match(/\?/g) ?? []).length).toBe(binds);
      expect(sql).toMatch(/approval_instances|approval_steps/);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|RETURNING|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|;/i);
    }
  });

  it('plans both approval instance point reads with unchanged binds and no local SQL', async () => {
    const { db, calls } = capture();
    const repo = nativeApprovalPlanningPorts(db).repository as unknown as {
      readCurrentApprovalEffect: (kind: string, id: string, companyId: string) => Promise<unknown>;
      readRerouteApprovalInstance: (id: string, companyId: string) => Promise<unknown>;
    };
    await expect(repo.readCurrentApprovalEffect('expense', 'rec-1', 'co-1')).resolves.toBeNull();
    await expect(repo.readRerouteApprovalInstance('inst-1', 'co-2')).resolves.toBeNull();
    expect(calls).toEqual([]);
    expect(readFirst.mock.calls).toEqual([
      ['wf_native_approval_instance_current', ['expense', 'rec-1', 'co-1'], 'co-1', db],
      ['wf_native_approval_instance_by_id', ['inst-1', 'co-2'], 'co-2', db],
    ]);
  });

  it('plans the flow definitions step list with the exact company and instance binds', async () => {
    const rows = [{ id: 'step-1', instance_id: 'inst-1', ordinal: 0 }];
    readAll.mockResolvedValueOnce(rows);
    const { db, calls } = capture();
    const repo = nativeFlowPlanningPorts(db).repository as unknown as {
      readDefinitionsApprovalSteps: (companyId: string, id: string) => Promise<{ results: unknown[] }>;
    };
    await expect(repo.readDefinitionsApprovalSteps('co-1', 'inst-1')).resolves.toEqual({ results: rows });
    expect(calls).toEqual([]);
    expect(readAll).toHaveBeenCalledWith('wf_native_approval_steps_by_instance', ['inst-1'], 'co-1', db);
  });

  it('binds the Rust flow-advance statement through nativeStatement', async () => {
    const contract = JSON.parse(
      await readFile(new URL('../../../modules/workflow/server/src/flow-advance-sql.json', import.meta.url), 'utf8'),
    ) as Record<string, string>;
    const { db, calls } = capture();
    const actor = { companyId: 'co-1', userId: 'u-1' } as never;
    const effects = await nativeFlowPlanningPorts(db).flowAfterEffects(actor, 'cmd-1', 'expense', 'rec-1');
    expect(effects).toHaveLength(2);
    expect(calls).toEqual([{ sql: contract.expense, binds: ['expense', 'cmd-1', 'co-1', 'rec-1'] }]);
  });

  it('binds every other flow-kind advance statement with unchanged binds', async () => {
    const contract = JSON.parse(
      await readFile(new URL('../../../modules/workflow/server/src/flow-advance-sql.json', import.meta.url), 'utf8'),
    ) as Record<string, string>;
    const actor = { companyId: 'co-1', userId: 'u-1' } as never;
    // Kinds without the lazy finance join or journal owner-write effects.
    for (const kind of ['leave', 'staff_task', 'request', 'stock_count', 'transfer', 'invoice', 'payroll', 'record']) {
      const { db, calls } = capture();
      const effects = await nativeFlowPlanningPorts(db).flowAfterEffects(actor, 'cmd-1', kind as never, 'rec-1');
      expect(effects, kind).toHaveLength(2);
      expect(calls, kind).toEqual([{ sql: contract[kind], binds: [kind, 'cmd-1', 'co-1', 'rec-1'] }]);
    }
    // Journal adds the commerce owner-write and invoicing notice effects;
    // the advance bind itself stays identical.
    {
      const { db, calls } = capture();
      const effects = await nativeFlowPlanningPorts(db).flowAfterEffects(actor, 'cmd-1', 'journal' as never, 'rec-1');
      expect(effects).toHaveLength(4);
      expect(calls).toEqual([{ sql: contract.journal, binds: ['journal', 'cmd-1', 'co-1', 'rec-1'] }]);
    }
    // Order resolves the finance journal join lazily through its planner.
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
      const { db, calls } = capture();
      const effects = await nativeFlowPlanningPorts(db).flowAfterEffects(actor, 'cmd-1', 'order' as never, 'rec-1');
      expect(effects).toHaveLength(2);
      expect(calls).toEqual([{ sql: contract.order, binds: ['order', 'cmd-1', 'co-1', 'rec-1'] }]);
    } finally {
      if (original === undefined) delete process.env[envKey];
      else process.env[envKey] = original;
      vi.unstubAllGlobals();
      setNativeFinanceReadTransportForTest((url, init) => fetch(url, init));
    }
  });
});

describe('task_route native kind census (task_route slice dedupe pins)', () => {
  const srcRoot = resolve(__dirname, '../../../modules/workflow/server/src');
  const count = (s: string, p: string) => s.split(p).length - 1;
  // Census counts production code only: drop doc/line comments and the
  // inline #[cfg(test)] module so oracle literals in tests stay free.
  const codeOnly = (s: string) =>
    s.split('#[cfg(test)]')[0].split('\n').filter(line => !line.trimStart().startsWith('//')).join('\n');
  const read = (rel: string) => readFile(resolve(srcRoot, rel), 'utf8');

  it('pins the public task_route contract census and both module registrations', async () => {
    const [pub, adapters, mods] = await Promise.all([
      read('public/task_route.rs'),
      read('adapters/mod.rs'),
      read('public/mod.rs'),
    ]);
    expect(count(pub, 'pub const CONTRACT_VERSION: &str = "workflow.task-route.v1";')).toBe(1);
    expect(pub).toContain('pub use crate::adapters::task_route::{');
    for (const name of ['TaskDepartmentRouteFact', 'TaskDepartmentRoutePort', 'TaskRoute', 'TaskRouteScope', 'task_route']) {
      expect(pub, name).toContain(name);
    }
    expect(count(adapters, 'pub mod task_route;')).toBe(1);
    expect(count(mods, 'pub mod task_route;')).toBe(1);
  });

  it('censuses the new task_route error kinds once, byte-identical to the retained TS messages', async () => {
    const [route, flow, ts] = await Promise.all([
      read('adapters/task_route.rs'),
      read('adapters/flow_resolution.rs'),
      read('application/approvals.ts'),
    ]);
    const code = codeOnly(route);
    const flowCode = codeOnly(flow);
    for (const kind of ['STAFF_LINK_REQUIRED', 'APPROVAL_STEPS_INVALID', 'SELF_APPROVAL', 'TASK_ROUTE_DEPARTMENT_PORT_UNAVAILABLE']) {
      expect(count(code, kind), kind).toBe(1);
    }
    // DEPARTMENT_FLOW_REQUIRED stays a TS-only code; Rust surfaces its text verbatim.
    expect(count(code, 'DEPARTMENT_FLOW_REQUIRED')).toBe(0);
    expect(ts).toContain('"DEPARTMENT_FLOW_REQUIRED", department.blockedReason');
    for (const msg of [
      'Choose up to twenty different ordered approvers per phase.',
      'Assignees cannot approve their work; creators cannot approve their own start request.',
    ]) {
      expect(count(code, msg), msg).toBe(1);
      expect(ts, msg).toContain(msg);
    }
    expect(code).toContain('FailureKind::Conflict, "STAFF_LINK_REQUIRED", message');
    expect(code).toContain('"TASK_ROUTE_DEPARTMENT_PORT_UNAVAILABLE"');
    expect(count(code, 'The department route port is not bound.')).toBe(1);
    // The two STAFF_LINK_REQUIRED messages are shared with flow_resolution:
    // helper (route) + both arms (flow) = three code sites, two per message.
    const both = code + flowCode;
    expect(count(both, 'STAFF_LINK_REQUIRED')).toBe(3);
    for (const msg of [
      'Multiple active engagements need correction before this action.',
      'An active employee or contractor engagement and account are required in this company.',
    ]) {
      expect(count(both, msg), msg).toBe(2);
    }
  });

  it('keeps one shared active-staff SQL definition with task_route as a consumer, binds unchanged', async () => {
    const files = (await readdir(srcRoot, { recursive: true })).filter(name => typeof name === 'string' && name.endsWith('.rs'));
    let definitions = 0;
    const consumers: string[] = [];
    for (const file of files) {
      const text = await readFile(resolve(srcRoot, file), 'utf8');
      definitions += count(text, 'pub(crate) const SQL_STAFF_ACTIVE_PERSON');
      if (text.includes('sqlx::query(SQL_STAFF_ACTIVE_PERSON)')) consumers.push(file.split('\\').join('/'));
    }
    expect(definitions).toBe(1);
    expect(consumers.sort()).toEqual([
      'adapters/flow_resolution.rs',
      'adapters/staff_override.rs',
      'adapters/task_route.rs',
    ]);
    const code = codeOnly(await read('adapters/task_route.rs'));
    expect(code.match(/\.bind\([a-z_]+\)/g)).toEqual(['.bind(company_id)', '.bind(now)', '.bind(now)', '.bind(user_id)']);
  });

  it('pins the task_route route-shape kinds: named authority, start-phase gate, department arm, blocked shape', async () => {
    const code = codeOnly(await read('adapters/task_route.rs'));
    expect(count(code, 'pub async fn task_route<')).toBe(1);
    expect(count(code, 'pub trait TaskDepartmentRoutePort')).toBe(1);
    expect(count(code, 'impl TaskDepartmentRoutePort for ()')).toBe(1);
    expect(count(code, '"named"')).toBe(1);
    expect(count(code, 'phase == "start"')).toBe(1);
    expect(count(code, 'users.len() > 20')).toBe(1);
    for (const frag of ['creator == assignee', 'scope.department_id.is_some()', '!service_task']) {
      expect(count(code, frag), frag).toBe(1);
    }
    expect(count(code, 'steps: Vec::new()')).toBe(1);
    expect(count(code, 'checks: Vec::new()')).toBe(1);
    expect(count(code, 'blocked_reason: Some(reason)')).toBe(1);
  });

  it('pins the decision-guard executor kinds added in the same slice', async () => {
    const [guards, pub] = await Promise.all([
      read('adapters/approval_decision_guards.rs'),
      read('public/approval_decision_guards.rs'),
    ]);
    const code = codeOnly(guards);
    expect(count(code, 'pub async fn execute_decision_notifications')).toBe(1);
    expect(count(code, 'pub async fn plan_and_execute_decision_notifications')).toBe(1);
    expect(count(code, 'execute_approval_open_statements')).toBe(1);
    expect(count(code, 'plan_decision_notifications(facts')).toBe(1);
    for (const msg of [
      'Approval complete',
      'Approval needs your decision',
      'Step approved; awaiting the next decision',
      'Rejected: correction required',
    ]) {
      expect(count(code, msg), msg).toBe(1);
    }
    expect(count(pub, 'pub const CONTRACT_VERSION: &str = "workflow.approval-decision-guards.v1";')).toBe(1);
    expect(pub).toContain('execute_decision_notifications');
    expect(pub).toContain('plan_and_execute_decision_notifications');
  });

  it('pins the remaining task_route envelope, duplicate-gate, and department-arm kinds from the same slice', async () => {
    const [code, planning] = await Promise.all([
      read('adapters/task_route.rs').then(text => codeOnly(text)),
      read('public/approval_planning.rs'),
    ]);
    // Steps-invalid and self-approval refuse via ::invalid; the
    // staff-link helper above owns the Conflict envelope.
    expect(count(code, 'BusinessError::invalid(')).toBe(2);
    expect(count(code, 'FailureKind::Unavailable')).toBe(1);
    expect(count(code, 'users.iter().collect::<std::collections::HashSet<_>>().len() != users.len()')).toBe(1);
    expect(count(code, '!users.is_empty()')).toBe(1);
    expect(count(code, 'if let Some(reason) = department.blocked_reason')).toBe(1);
    expect(count(code, 'steps.extend(department.steps)')).toBe(1);
    expect(count(code, 'checks = department.checks')).toBe(1);
    expect(count(code, 'blocked_reason: None')).toBe(1);
    expect(count(code, 'candidate_user_ids: Vec::new()')).toBe(1);
    expect(count(code, 'Err(PgTransactionError::Business(error))')).toBe(1);
    expect(count(code, 'async fn task_route_inner<')).toBe(1);
    // Second registration of the same five names beside the
    // dedicated public/task_route.rs census above.
    const block = 'pub use crate::adapters::task_route::{\n    TaskDepartmentRouteFact, TaskDepartmentRoutePort, TaskRoute, TaskRouteScope, task_route,\n};';
    expect(count(planning, block)).toBe(1);
  });

  it('censuses the approval-decision-guard error kinds and remaining public names from the same slice', async () => {
    const [guards, pub] = await Promise.all([
      read('adapters/approval_decision_guards.rs'),
      read('public/approval_decision_guards.rs'),
    ]);
    const code = codeOnly(guards);
    expect(count(code, 'APPROVAL_DECISION_GUARD_INPUT_INVALID')).toBe(1);
    expect(count(code, 'APPROVAL_DECISION_GUARD_UNAVAILABLE')).toBe(3);
    expect(count(code, 'fn input_invalid(message')).toBe(1);
    expect(count(code, 'FailureKind::Unavailable')).toBe(3);
    for (const decl of [
      'pub struct ApprovalDecisionGuardConditions',
      'pub struct ApprovalDecisionGuardFacts',
      'pub trait ApprovalDecisionGuardPort',
      'pub fn plan_decision_guards',
      'pub fn plan_decision_notifications',
      'pub async fn stage_decision_guards',
      'pub async fn stage_and_execute_decision_guards',
    ]) {
      expect(count(code, decl), decl).toBe(1);
      expect(pub, decl).toContain(decl.split(' ').at(-1));
    }
  });
});
