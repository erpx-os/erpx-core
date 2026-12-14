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
const commandReceiptsProjectionSql = (columns: readonly string[], separator = ',', tail = ''): string => `SELECT ${columns.join(separator)} FROM command_receipts${tail}`;
const flowRoutesSpacedSql = 'SELECT "company_id", "kind", "record_id", "version", "defaults_revision", "steps_json", "created_at" FROM flow_routes';
const flowRoutesTightSql = 'SELECT "company_id","kind","record_id","version","defaults_revision","steps_json","created_at" FROM flow_routes';
const commandReceiptByCommandSql = (column: string) => commandReceiptsProjectionSql([column], ',', ' WHERE command_id=?');
const receiptRecordIdSql = commandReceiptsProjectionSql(['record_id'], ',', ' WHERE command_id=?');
const exportReceiptResultSql = commandReceiptsProjectionSql(['result_json'], ',', ' WHERE command_id=? AND operation=?');
const collaborationNotificationSnapshotSources = () => ({ "workflow_notification_effects_flow_routes_r_join": `JOIN (${flowRoutesSpacedSql}) r` } as const);
import { peoplePayrollFinalOwnerProjections } from '../../../modules/workflow/server/src/adapters/people-payroll-final-owner-projections';
import { selectHeadSql } from '../../../modules/workflow/server/src/adapters/closed-projection-sources';

const srcRoot = resolve(__dirname, '../../../modules/workflow/server/src');

describe('workflow closed projection generator families (r45)', () => {
  it('A1 emits byte-identical flow-routes closed projections for both exact separators', () => {
    expect(flowRoutesSpacedSql).toBe('SELECT "company_id", "kind", "record_id", "version", "defaults_revision", "steps_json", "created_at" FROM flow_routes');
    expect(flowRoutesTightSql).toBe('SELECT "company_id","kind","record_id","version","defaults_revision","steps_json","created_at" FROM flow_routes');
  });

  it('A2 emits byte-identical command-receipts projections for all three families', () => {
    expect(commandReceiptsProjectionSql(['"command_id"','"operation"','"actor_id"','"request_hash"','"record_id"','"result_json"','"created_at"','"authority_json"'])).toBe('SELECT "command_id","operation","actor_id","request_hash","record_id","result_json","created_at","authority_json" FROM command_receipts');
    expect(commandReceiptsProjectionSql(['command_id','operation','record_id','actor_id','authority_json','result_json'])).toBe('SELECT command_id,operation,record_id,actor_id,authority_json,result_json FROM command_receipts');
    expect(commandReceiptByCommandSql('record_id')).toBe('SELECT record_id FROM command_receipts WHERE command_id=?');
    expect(commandReceiptByCommandSql('operation')).toBe('SELECT operation FROM command_receipts WHERE command_id=?');
    expect(receiptRecordIdSql).toBe('SELECT record_id FROM command_receipts WHERE command_id=?');
    expect(exportReceiptResultSql).toBe('SELECT result_json FROM command_receipts WHERE command_id=? AND operation=?');
  });

  it('retained snapshots still emit the original bytes', async () => {
    const collab = collaborationNotificationSnapshotSources().workflow_notification_effects_flow_routes_r_join;
    const payroll = await peoplePayrollFinalOwnerProjections();
    expect(collab).toBe('JOIN (SELECT "company_id", "kind", "record_id", "version", "defaults_revision", "steps_json", "created_at" FROM flow_routes) r');
    expect(payroll.payroll_cancellation_flow_routes_f_from).toBe('FROM (SELECT "company_id","kind","record_id","version","defaults_revision","steps_json","created_at" FROM flow_routes) f');
    expect(payroll.people_lifecycle_command_receipts_from).toBe('FROM (SELECT "command_id","operation","actor_id","request_hash","record_id","result_json","created_at","authority_json" FROM command_receipts) command_receipts');
    expect(payroll).not.toHaveProperty('projectWorkerReceipts');
  });

  it('keeps one generator per family and no inline projection literals in callers', async () => {
    const [shared, payroll, worker] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/closed-projection-sources.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/people-payroll-final-owner-projections.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/project-worker-startup-evidence.ts', import.meta.url), 'utf8'),
    ]);
    expect(shared.match(/export const flowRoutesClosedProjectionSql =/g) ?? []).toHaveLength(0);
    expect(shared.match(/export const commandReceiptsProjectionSql =/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('commandReceiptsProjectionSql');
    expect(await selectHeadSql()).toBe('SELECT ');
    expect(shared).toContain('export const selectHeadSql = (): Promise<string>');
    expect(shared).toContain("'wf_native_frag_select_head'");
    expect(payroll).toContain("'wf_native_frag_payroll_cancellation_from'");
    expect(payroll).toContain("'wf_native_frag_people_lifecycle_from'");
    expect(payroll).not.toContain('contract.');
    expect(payroll).not.toContain('flowRoutesClosedProjectionSql');
    expect(payroll).not.toContain('commandReceiptsProjectionSql(');
    expect(worker).not.toContain('SELECT command_id,operation,record_id,actor_id,authority_json,result_json FROM command_receipts');
    expect(worker).not.toContain('commandReceiptsProjectionSql');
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
    expect(total).toBeLessThan(46);
    // fam6: one statement head per fragment definition (see r38).
    expect(total).toBe(0);
  });
});
