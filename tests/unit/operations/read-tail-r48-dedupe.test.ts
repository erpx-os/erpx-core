import { readFile } from 'node:fs/promises';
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
import { finalRootOwnerProjectionSources as collaborationProjectionSources } from '@erpx/collaboration-server/public/final-root-owner-projection-sources';
import { projectHandoverSourceSql, projectTaskOwnerSql, projectTaskMemberSql } from '@erpx/projects-server/public/project-read-projections';
import { participantSql } from '@erpx/workflow-server/public/approval-participant-projection';
import { approverJsonExistsSql } from '../../../modules/operations/server/src/adapters/task-approver-access-source';
import { operationsActiveDelegationSql } from '../../../modules/operations/server/src/adapters/task-delegation-source';
import { operationsTableExists, operationsOwnerVersionExists } from '../../../modules/operations/server/src/adapters/identity-policy-version-guard';
import { operationsSocialTaskOriginExists } from '../../../modules/operations/server/src/adapters/social-task-origin-exists';
import { handoverSourcesReadableSql } from '../../../modules/operations/server/src/adapters/handover-policy';
import { setNativeProjectReadTransportForTest } from '../../../modules/projects/server/src/adapters/native-projects-read';
process.env.ERPX_NATIVE_PROJECTS_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 1000, holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }] });
const FRAG_ORACLE: Record<string, string> = {
  projects_rd_fragment_task_owner_ht: "EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))",
  projects_rd_fragment_task_member_ht: "EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)",
  projects_rd_fragment_handover_hp: "SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=hp.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))",
};
setNativeProjectReadTransportForTest(async (_url, init) => {
  const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
  const sql = FRAG_ORACLE[body.kind];
  if (!sql) throw new Error(`unstubbed fragment kind ${body.kind}`);
  return new Response(JSON.stringify({ data: { statements: [{ sql, values: body.values }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
});

const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('operations read-tail r48 thin-alias retirement', () => {
  it('operationsTableExists renders both handbook_articles probes byte-identically', () => {
    // (R1-a) retired original-handbook probe.
    expect(operationsTableExists('handbook_articles original_handbook', 'original_handbook.id=workspace_records.id'))
      .toBe('EXISTS(SELECT 1 FROM handbook_articles original_handbook WHERE original_handbook.id=workspace_records.id)');
    // (R1-b) retired visible probe: the embedded handbook_editors EXISTS stays verbatim in the predicate.
    const predicate = `a.id=workspace_records.id AND a.company_id=workspace_records.company_id AND SCOPE AND ((a.archived=0 AND a.published_revision IS NOT NULL) OR ?::text='holding_owner' OR EXISTS(SELECT 1 FROM handbook_editors editor WHERE editor.company_id=a.company_id AND editor.user_id=?))`;
    const expected = `EXISTS(SELECT 1 FROM handbook_articles a WHERE ${predicate})`;
    expect(operationsTableExists('handbook_articles a', predicate)).toBe(expected);
    // Zero new definition: the alias delegates straight to the existing guard.
    expect(operationsTableExists('handbook_articles a', predicate))
      .toBe(operationsOwnerVersionExists('handbook_articles a', '', predicate));
  });

  it('the Rust work-record project-exists kind keeps the r44 caller byte-identical', async () => {
    const [native, purchases] = await Promise.all([src('native_operations_read_sql.rs'), src('record-purchases.ts')]);
    const frag = native.match(/const SQL_WORK_RECORD_PROJECT_EXISTS_RECORDS: &str = r#"([^"]*)"#;/)?.[1] ?? '';
    expect(frag).toBe('EXISTS(SELECT 1 FROM staff_tasks work_record_project WHERE work_record_project.id=workspace_records.id AND work_record_project.company_id=workspace_records.company_id AND work_record_project.project_id IS NOT NULL)');
    expect(purchases).toContain("nativeOperationsReadSql('operations_rd_work_record_project_exists_records')");
    expect(purchases).not.toContain('operationsStaffTaskExists(');
  });

  it('renders the r48 handover probe and the full readability literal byte-identically', async () => {
    const handover = await src('handover-policy.ts');
    expect(handover).not.toContain('SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=${post}.company_id');
    expect(handover).toContain('OPERATIONS_FRAGMENT_HANDOVER_STAFF_TASK_HEAD_P');
    expect(handover).not.toContain('operationsStaffTaskExists(');
    // Exact retired literal from before r48; only the widened inner probe changed.
    const taskOwner = await projectTaskOwnerSql('ht', 'a.user_id');
    const taskMember = await projectTaskMemberSql('ht', 'a.user_id');
    const handoverSource = await projectHandoverSourceSql('hp', 'a.user_id');
    const participant = await participantSql('task', 'ht', 'a.user_id');
    const access = `(iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)
    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)
    OR EXISTS(${operationsActiveDelegationSql('1', 'hd', 'ht.id', 'ht.company_id', 'floor(extract(epoch FROM clock_timestamp())*1000)::bigint', `\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id)`, ' ', '\n      AND ')})
    OR ${taskOwner}
    OR ${taskMember}
    OR ${approverJsonExistsSql('ht', 'start', 'a.user_id')}
    OR ${approverJsonExistsSql('ht', 'completion', 'a.user_id')}
    OR ${participant})`;
    const expected = `(hp.purpose<>'handover' OR NOT EXISTS(
    SELECT 1 FROM (${collaborationProjectionSources.social_post_sources}) hs WHERE hs.post_id=hp.id AND (
      (hs.source_kind='staff_task' AND NOT EXISTS(
        SELECT 1 FROM staff_tasks ht WHERE ht.id=hs.source_id AND ht.company_id=hp.company_id
          AND NOT ${operationsSocialTaskOriginExists('ho','ht.id')}
          AND ${access}))
      OR (hs.source_kind='staff_project' AND NOT EXISTS(${handoverSource}))
    )))`;
    const rendered = await handoverSourcesReadableSql('hp', 'a.user_id');
    expect(rendered).toBe(expected);
    expect(rendered).not.toContain('[object Promise]');
  });

  it('retires every inline copy and leaves LOCK TABLE / command_receipts untouched', async () => {
    const [purchases, obligations, handover, guard] = await Promise.all([
      src('record-purchases.ts'), src('work-package-obligations.ts'),
      src('handover-policy.ts'),
      src('identity-policy-version-guard.ts'),
    ]);
    expect(purchases.match(/operationsTableExists\(/g)).toHaveLength(4); // r49 added the embedded handbook_editors probe
    expect(purchases).not.toContain('EXISTS(SELECT 1 FROM handbook_articles');
    expect(obligations).not.toContain('MATERIALIZED(SELECT t.* FROM (${operations.tasks})t');
    expect(obligations).not.toContain('MATERIALIZED(SELECT t.* FROM (${operations.templates}) t');
    expect(obligations).not.toContain('MATERIALIZED(SELECT s.* FROM (${operations.schedules})s');
    expect(obligations).not.toContain('obligationSourceHead');
    expect(handover.match(/operationsStaffTaskExists\(/g) ?? []).toHaveLength(0);
    expect(handover).not.toContain('SELECT 1 FROM staff_tasks ht WHERE');
    expect(purchases).toContain("nativeOperationsReadSql('operations_rd_work_record_project_exists_records')");
    await expect(src('operations-staff-task-exists.ts')).rejects.toThrow();
    expect(guard.match(/export const operationsOwnerVersionExists/g)).toHaveLength(1);
    expect(obligations).toContain("nativeOperationsLock('operations_lock_command_receipts'");
    expect(obligations).not.toContain('OPERATIONS_LOCK_COMMAND_RECEIPTS');
    expect(obligations).toContain('operations_rd_work_operations_package_obligations');
  });
});
