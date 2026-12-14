import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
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
import { finalRootOwnerProjectionSources as collaborationProjectionSources } from '@erpx/collaboration-server/public/final-root-owner-projection-sources';
import { projectHandoverSourceSql, projectTaskOwnerSql, projectTaskMemberSql } from '@erpx/projects-server/public/project-read-projections';
import { participantSql } from '@erpx/workflow-server/public/approval-participant-projection';
import { approverJsonExistsSql } from '../../../modules/operations/server/src/adapters/task-approver-access-source';
import { finalRootOwnerProjectionSources as organizationProjectionSources } from '@erpx/organization-server/public/final-root-owner-projection-sources';
import { operationsProjectSourceExists } from '../../../modules/operations/server/src/adapters/project-source-exists';
import { operationsJoinSourceExists } from '../../../modules/operations/server/src/adapters/join-source-exists';
import { operationsActiveDelegationSql } from '../../../modules/operations/server/src/adapters/task-delegation-source';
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

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');

const clock = 'floor(extract(epoch FROM clock_timestamp())*1000)::bigint';

describe('operations read-tail r47 EXISTS-family dedupe', () => {
  it('widen project-source probe renders byte-identically for every separator variant', () => {
    // (A1) work-package-obligations social-origin probe, space join.
    expect(operationsProjectSourceExists('§origins', 'o', 'o.task_id=t.id'))
      .toBe('EXISTS(SELECT 1 FROM (§origins) o WHERE o.task_id=t.id)');
    // (A2/A3/A4) no-space joins: retired literals glued the alias to `)`.
    expect(operationsProjectSourceExists('§templates', 'template', 'template.id=t.template_id AND template.company_id=t.company_id AND template.project_id IS NULL AND template.version>=t.template_version', ''))
      .toBe('EXISTS(SELECT 1 FROM (§templates)template WHERE template.id=t.template_id AND template.company_id=t.company_id AND template.project_id IS NULL AND template.version>=t.template_version)');
    expect(operationsProjectSourceExists('§tasks', 't', 't.id=a.record_id AND t.company_id=a.company_id', ''))
      .toBe('EXISTS(SELECT 1 FROM (§tasks)t WHERE t.id=a.record_id AND t.company_id=a.company_id)');
    expect(operationsProjectSourceExists('§exceptionEvents', 'event', 'event.exception_id=e.id AND event.status=e.status AND event.version<=e.version', ''))
      .toBe('EXISTS(SELECT 1 FROM (§exceptionEvents)event WHERE event.exception_id=e.id AND event.status=e.status AND event.version<=e.version)');
    // (A5) staff-policy assignment probe keeps its embedded newline and binds.
    expect(operationsProjectSourceExists('§assignments', 'a', `a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,${clock}) AND iam_principal_active(a.user_id,a.company_id,${clock}) AND a.valid_from<=? AND a.valid_until>?`))
      .toBe(`EXISTS(SELECT 1 FROM (§assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,${clock}) AND iam_principal_active(a.user_id,a.company_id,${clock}) AND a.valid_from<=? AND a.valid_until>?)`);
    // (A6) routine-source project probe.
    expect(operationsProjectSourceExists('§staff_projects', 'routine_project', "routine_project.id=t.project_id AND routine_project.company_id=t.company_id"))
      .toBe('EXISTS(SELECT 1 FROM (§staff_projects) routine_project WHERE routine_project.id=t.project_id AND routine_project.company_id=t.company_id)');
    // (A7) handover source probe carries the newline gap after `EXISTS(`.
    expect(operationsProjectSourceExists('§social_post_sources', 'hs', 'hs.post_id=hp.id', ' ', '\n    '))
      .toBe('EXISTS(\n    SELECT 1 FROM (§social_post_sources) hs WHERE hs.post_id=hp.id)');
    // (A8) social-task-origin delegate keeps the exact retired rendering.
    expect(operationsSocialTaskOriginExists('ox', 't.id'))
      .toBe(`EXISTS(SELECT 1 FROM (${collaborationProjectionSources.social_task_origins}) ox WHERE ox.task_id=t.id)`);
    expect(operationsProjectSourceExists('s', 'a', 'p').match(/SELECT /g)).toHaveLength(1);
  });

  it('renders byte-identical handover source readability with the widened probe', async () => {
    // Exact retired literal from before the r47 extraction; only `post`/`user` vary.
    const taskOwner = await projectTaskOwnerSql('ht', 'a.user_id');
    const taskMember = await projectTaskMemberSql('ht', 'a.user_id');
    const handoverSource = await projectHandoverSourceSql('hp', 'a.user_id');
    expect(taskOwner).toBe("EXISTS(SELECT 1 FROM staff_projects hp WHERE hp.id=ht.project_id\n      AND hp.company_id=ht.company_id AND iam_same_person(hp.owner_user_id,a.user_id,ht.company_id))");
    expect(taskMember).toBe("EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)");
    expect(handoverSource).toBe("SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=hp.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))");
    const participant = await participantSql('task', 'ht', 'a.user_id');
    const access = `(iam_same_person(ht.creator_user_id,a.user_id,ht.company_id)
    OR iam_same_person(ht.assignee_user_id,a.user_id,ht.company_id)
    OR EXISTS(${operationsActiveDelegationSql('1', 'hd', 'ht.id', 'ht.company_id', clock, `\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id)`, ' ', '\n      AND ')})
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

  it('renders the three JOIN probes byte-identically', async () => {
    // (B1) executive cohort visibility bytes are fenced in the Rust successor.
    const rust = await src('native_operations_read_sql.rs');
    expect(rust).toContain('RD_EXEC_METRIC_EXCEPTION_RESOLUTION_TIME_MONTH_BSCOPE');
    expect(rust).toContain('FROM social_task_origins) o JOIN');
    expect(rust).toContain('o.task_id=t.id');
    // (B2) staff-policy department-head authority.
    expect(operationsJoinSourceExists('§department_heads', 'h', '§organization_nodes', 'n', 'n.id=h.department_id', "h.department_id=? AND h.company_id=? AND h.version=? AND n.status='active'"))
      .toBe("EXISTS(SELECT 1 FROM (§department_heads) h JOIN (§organization_nodes) n ON n.id=h.department_id WHERE h.department_id=? AND h.company_id=? AND h.version=? AND n.status='active')");
    // (B3) work-task-alert pending approval instance/step.
    expect(operationsJoinSourceExists('§instances', 'pending_instance', '§steps', 'pending_step', "pending_step.instance_id=pending_instance.id AND pending_step.state='pending'", "pending_instance.company_id=t.company_id AND pending_instance.record_id=t.id AND pending_instance.state='pending' AND iam_same_person(pending_step.approver_user_id,work_alert_viewer.user_id,t.company_id)"))
      .toBe("EXISTS(SELECT 1 FROM (§instances) pending_instance JOIN (§steps) pending_step ON pending_step.instance_id=pending_instance.id AND pending_step.state='pending' WHERE pending_instance.company_id=t.company_id AND pending_instance.record_id=t.id AND pending_instance.state='pending' AND iam_same_person(pending_step.approver_user_id,work_alert_viewer.user_id,t.company_id))");
    expect(operationsJoinSourceExists('§a', 'a', '§b', 'b', 'x', 'y').match(/SELECT /g)).toHaveLength(1);
  });

  it('delegates the handover active-delegation window byte-identically and preserves all prior callers', async () => {
    // (C) exact retired multi-line literal from handoverTaskAccessSql.
    const expected = `SELECT 1 FROM staff_task_delegations hd WHERE hd.task_id=ht.id
      AND hd.company_id=ht.company_id AND hd.status='active'
      AND hd.starts_at<=${clock}
      AND hd.expires_at>${clock}
      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id)`;
    expect(operationsActiveDelegationSql('1', 'hd', 'ht.id', 'ht.company_id', clock, `\n      AND iam_same_person(hd.delegate_user_id,a.user_id,ht.company_id)`, ' ', '\n      AND ')).toBe(expected);
    expect(await handoverSourcesReadableSql('hp', 'a.user_id')).toContain(`OR EXISTS(${expected})`);
    // Cohort `sd` delegation bytes are fenced in the Rust successor.
    const rust = await src('native_operations_read_sql.rs');
    expect(rust).toContain('SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=t.id AND sd.company_id=t.company_id');
    expect(rust).toContain('ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1');
    expect(operationsActiveDelegationSql('1', 'delegation', 'work_task_file_source.id', 'work_task_file_source.company_id', '${viewer}.now_ms', ' AND iam_same_person(delegation.delegate_user_id,${viewer}.user_id,delegation.company_id)'))
      .toBe("SELECT 1 FROM staff_task_delegations delegation WHERE delegation.task_id=work_task_file_source.id AND delegation.company_id=work_task_file_source.company_id AND delegation.status='active' AND delegation.starts_at<=${viewer}.now_ms AND delegation.expires_at>${viewer}.now_ms AND iam_same_person(delegation.delegate_user_id,${viewer}.user_id,delegation.company_id)");
  });

  it('keeps one definition per family and removes every inline copy from the callers', async () => {
    const [obligations, policy, handover, social] = await Promise.all([
      src('work-package-obligations.ts'), src('staff-policy.ts'),
      src('handover-policy.ts'), src('social-task-origin-exists.ts'),
    ]);
    expect(obligations.match(/operationsProjectSourceExists\(/g) ?? []).toHaveLength(0);
    expect(obligations).toContain('operations_rd_work_operations_package_obligations');
    expect(policy.match(/operationsProjectSourceExists\(/g) ?? []).toHaveLength(0);
    // The routine-source TS fragment producer is deleted; Rust RD kinds own it.
    expect(existsSync(new URL('../../../modules/operations/server/src/adapters/routine-source-read.ts', import.meta.url))).toBe(false);
    expect(handover.match(/operationsProjectSourceExists\(/g)).toHaveLength(1);
    expect(social.match(/operationsProjectSourceExists\(/g)).toHaveLength(1);
    for (const text of [obligations, policy, social]) {
      expect(text).not.toMatch(/EXISTS\(SELECT 1 FROM \(\$\{[^}]+\}\)(?:\s|\))/);
    }
    expect(handover).not.toContain('NOT EXISTS(\n    SELECT 1 FROM (${collaborationProjectionSources.social_post_sources}) hs');
    expect(handover).not.toContain('EXISTS(SELECT 1 FROM staff_task_delegations hd WHERE');
    // Cohort project/approver visibility bytes are fenced in the Rust successor.
    const rust = await src('native_operations_read_sql.rs');
    expect(rust).toContain('FROM staff_projects) sp WHERE sp.id=t.project_id AND sp.company_id=t.company_id');
    expect(rust).toContain('FROM staff_project_members) pm WHERE pm.project_id=t.project_id AND pm.user_id=?');
    expect(rust).toContain('EXISTS(SELECT 1 FROM erpx_json_each(t.start_approvers_json) WHERE value=?)');
    expect(rust).toContain('EXISTS(SELECT 1 FROM erpx_json_each(t.completion_approvers_json) WHERE value=?)');
    expect(policy.match(/operationsJoinSourceExists\(/g)).toHaveLength(1);
    expect(policy).not.toContain('EXISTS(SELECT 1 FROM (${organizationProjectionSources.department_heads}) h JOIN');
    expect((await src('project-source-exists.ts')).match(/operationsProjectSourceExists/g)).toHaveLength(1);
    expect((await src('join-source-exists.ts')).match(/operationsJoinSourceExists/g)).toHaveLength(1);
  });

  it('leaves LOCK TABLE, command_receipts and native readers untouched', async () => {
    expect(await src('work-package-obligations.ts')).toContain("nativeOperationsLock('operations_lock_command_receipts'");
    expect(await src('work-package-obligations.ts')).not.toContain('OPERATIONS_LOCK_COMMAND_RECEIPTS');
    expect(await src('work-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_WORK_SETTLEMENT_SOURCES');
    expect(await src('project-package-obligation-sources.ts')).toContain('OPERATIONS_LOCK_PROJECT_SETTLEMENT_SOURCES');
  });

  it('adds zero new binds and keeps every fragment read-only', () => {
    const all = [
      operationsProjectSourceExists('§a', 'a', 'a.id=b.id'),
      operationsProjectSourceExists('§a', 'a', 'a.id=b.id', ''),
      operationsJoinSourceExists('§a', 'a', '§b', 'b', 'x', 'y'),
      operationsActiveDelegationSql('1', 'hd', 'ht.id', 'ht.company_id', clock, '', ' ', '\n      AND '),
    ].join(' ');
    expect(all).not.toContain('?');
    expect(all).toContain('SELECT 1 FROM');
    expect(all).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|LOCK\s+TABLE/i);
  });

  it('retirement:ts-statements reaches the r52 AFTER=75 from BEFORE=105', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(105);
  });
});
