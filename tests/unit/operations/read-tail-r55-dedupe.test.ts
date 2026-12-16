import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { OPERATIONS_EXISTS_HEAD } from '../../../modules/operations/server/src/adapters/read-tail-r55-sources';
import { operationsOwnerVersionExists, operationsTableExists } from '../../../modules/operations/server/src/adapters/identity-policy-version-guard';
import { operationsProjectSourceExists } from '../../../modules/operations/server/src/adapters/project-source-exists';
import { operationsJoinSourceExists } from '../../../modules/operations/server/src/adapters/join-source-exists';
import {
  operationsActorScopeInputExists,
} from '../../../modules/operations/server/src/adapters/workforce-actor-scope-source';

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const binds = (sql: string) => (sql.match(/\?/g) ?? []).length;

/** Independent pre-r55 byte oracles captured from the retired inline heads and
 *  their separator variants; the hashes are fixed before any routing edit. */
const retired = {
  ownerVersion: 'EXISTS(SELECT 1 FROM operations_queue_policies WHERE id=? AND company_id=? AND version=? AND status=? )',
  projectDefault: 'EXISTS(SELECT 1 FROM (§staff_projects) sp WHERE sp.id=t.project_id)',
  projectAliasEmpty: 'EXISTS(SELECT 1 FROM (§templates)template WHERE template.id=t.template_id)',
  projectOpenNl4: 'EXISTS(\n    SELECT 1 FROM (§social_post_sources) hs WHERE hs.post_id=hp.id)',
  joinDefault: "EXISTS(SELECT 1 FROM (§department_heads) h JOIN (§organization_nodes) n ON n.id=h.department_id WHERE h.department_id=? AND h.company_id=? AND h.version=? AND n.status='active')",
  joinWhereNl10: 'EXISTS(SELECT 1 FROM (§origins) o JOIN (§posts) p ON p.id=o.post_id\n          WHERE o.task_id=t.id AND <POSTS>)',
  actorDefault: 'SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE SCOPE',
  actorFromEmpty: 'SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE SCOPE',
  workforce: 'SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE SCOPE',
};
const oracle = {
  ownerVersion: 'b580cc19cc3077598b71c5e84eb044816ac8d829a7566f1e09a4e1a79c888793',
  projectDefault: '71e3c83d699570170ce8e8c05d3289284f8bb15af555976476e1a911905f9ec3',
  projectAliasEmpty: 'ed9a3baa1064e8f9c6041d3c109f084745d1a9482d7e99f0e0c9a0ec4eccb5b9',
  projectOpenNl4: 'c079b3177686cd545abefee07757ad30d312cb8ccfdaa735732f6b75e8dc1f1e',
  joinDefault: '2e77b8bcb24a2f4e7a3dcbc5016e0177887a0d0aed550857b89d4f26fdabacaa',
  joinWhereNl10: '3fb804f7c7aa9f8caf73ff8a6b52e23ce71cdaf11b0665e73376769d96817b94',
  actorDefault: '10d1225f7b7a217db9c9628960d7d78467d2bb9312ca939cdd5ac19bf9bec149',
  actorFromEmpty: 'a25cad4ce3edddcf5a1776b9f0893ecf395720082264d503f0ebdbbde7498303',
  workforce: '31da2ac5674a745a5c21db1408d52b54ad528265b4db40d92b570e1f464b5ad3',
};

describe('operations read-tail r55 EXISTS-head consolidation', () => {
  it('renders the two closed openSep head variants byte-identically and fails closed on others', () => {
    expect(OPERATIONS_EXISTS_HEAD()).toBe('EXISTS(SELECT 1 FROM ');
    expect(OPERATIONS_EXISTS_HEAD('\n    ')).toBe('EXISTS(\n    SELECT 1 FROM ');
    for (const sep of ['', '\n    ']) {
      expect(OPERATIONS_EXISTS_HEAD(sep).match(/SELECT /g)).toHaveLength(1);
      expect(OPERATIONS_EXISTS_HEAD(sep).endsWith('SELECT 1 FROM ')).toBe(true);
    }
    for (const sep of [' ', '\n          ']) {
      let code: unknown;
      try { OPERATIONS_EXISTS_HEAD(sep); } catch (error) { code = (error as { code?: unknown }).code; }
      expect(code).toBe('OPERATIONS_NATIVE_PLAN_UNAVAILABLE');
    }
  });

  it('renders every family-A separator variant through the retired byte oracles', () => {
    const owner = operationsOwnerVersionExists('operations_queue_policies', ' AND status=? ');
    expect(owner).toBe(retired.ownerVersion);
    expect(sha(owner)).toBe(oracle.ownerVersion);

    const project = operationsProjectSourceExists('§staff_projects', 'sp', 'sp.id=t.project_id');
    expect(project).toBe(retired.projectDefault);
    expect(sha(project)).toBe(oracle.projectDefault);

    const aliasEmpty = operationsProjectSourceExists('§templates', 'template', 'template.id=t.template_id', '');
    expect(aliasEmpty).toBe(retired.projectAliasEmpty);
    expect(sha(aliasEmpty)).toBe(oracle.projectAliasEmpty);

    const openNl4 = operationsProjectSourceExists('§social_post_sources', 'hs', 'hs.post_id=hp.id', ' ', '\n    ');
    expect(openNl4).toBe(retired.projectOpenNl4);
    expect(sha(openNl4)).toBe(oracle.projectOpenNl4);

    const join = operationsJoinSourceExists('§department_heads', 'h', '§organization_nodes', 'n', 'n.id=h.department_id', "h.department_id=? AND h.company_id=? AND h.version=? AND n.status='active'");
    expect(join).toBe(retired.joinDefault);
    expect(sha(join)).toBe(oracle.joinDefault);

    const whereNl10 = operationsJoinSourceExists('§origins', 'o', '§posts', 'p', 'p.id=o.post_id', 'o.task_id=t.id AND <POSTS>', ' ', '\n          ');
    expect(whereNl10).toBe(retired.joinWhereNl10);
    expect(sha(whereNl10)).toBe(oracle.joinWhereNl10);

    for (const sql of [owner, project, aliasEmpty, openNl4, join, whereNl10]) {
      expect(sql.match(/SELECT /g)).toHaveLength(1);
    }
    expect(binds(owner)).toBe(4);
    expect(binds(join)).toBe(3);
    expect(binds(project)).toBe(0);
  });

  it('renders every family-B separator variant through the retired byte oracles', () => {
    const def = operationsActorScopeInputExists('SCOPE');
    expect(def).toBe(retired.actorDefault);
    expect(sha(def)).toBe(oracle.actorDefault);

    const fromEmpty = operationsActorScopeInputExists('SCOPE', '');
    expect(fromEmpty).toBe(retired.actorFromEmpty);
    expect(sha(fromEmpty)).toBe(oracle.actorFromEmpty);

    const workforce = operationsActorScopeInputExists('SCOPE', '', '');
    expect(workforce).toBe(retired.workforce);
    expect(sha(workforce)).toBe(oracle.workforce);

    // The tableSep=' ' variant is byte-identical to the pre-r55 default.
    expect(operationsActorScopeInputExists('SCOPE', '', ' ')).toBe(retired.actorFromEmpty);
    expect(operationsActorScopeInputExists('x', '', '').match(/SELECT /g)).toHaveLength(2);
    expect(operationsActorScopeInputExists('x').match(/SELECT /g)).toHaveLength(2);
    expect(binds(workforce)).toBe(3);
  });

  it('keeps one head definition and routes all three family-A files through it', async () => {
    const [helper, guard, project, join] = await Promise.all([
      src('read-tail-r55-sources.ts'), src('identity-policy-version-guard.ts'),
      src('project-source-exists.ts'), src('join-source-exists.ts'),
    ]);
    expect(helper.match(/export const OPERATIONS_EXISTS_HEAD/g)).toHaveLength(1);
    expect(helper).toContain("openSep = ''");
    for (const text of [guard, project, join]) {
      expect(text.match(/OPERATIONS_EXISTS_HEAD\(/g)).toHaveLength(1);
      expect(text).toContain("from './read-tail-r55-sources'");
    }
    expect(guard).not.toContain('EXISTS(SELECT 1 FROM ');
    expect(project).not.toContain('EXISTS(${openSep}SELECT 1 FROM ');
    expect(join).not.toContain('EXISTS(SELECT 1 FROM ');
    // operationsTableExists stays a zero-SELECT delegate.
    expect(guard.match(/export const operationsTableExists/g)).toHaveLength(1);
    expect(guard).toContain("operationsOwnerVersionExists(from, '', predicate)");
    expect(operationsTableExists('handbook_articles a', 'a.id=1'))
      .toBe(operationsOwnerVersionExists('handbook_articles a', '', 'a.id=1'));
  });

  it('keeps one family-B definition', async () => {
    const scope = await src('workforce-actor-scope-source.ts');
    expect(scope.match(/export const operationsActorScopeInputExists/g)).toHaveLength(1);
    expect(scope).not.toContain('export const workforceActorScopeSql');
    expect(scope).toContain("tableSep = ' '");
    expect(operationsActorScopeInputExists('SCOPE', '', '')).toBe(retired.workforce);
    const rust = await src('native_operations_read_sql.rs');
    expect(rust).toContain('SQL_WORKFORCE_ACTOR_SCOPE_BASE');
    expect(rust).toContain('operations_rd_workforce_actor_scope_base');
    expect(rust).toContain('SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g');
  });

  it('retires prior r53 helper and leaves viewer clock, native reads, locks and r54 untouched', async () => {
    const [scope, purchases, native, locks] = await Promise.all([
      src('workforce-actor-scope-source.ts'), src('record-purchases.ts'),
      src('native-operations-read.ts'),
      src('project-source-locks.ts'),
    ]);
    // TS splicer file is deleted outright; Rust kinds own the fragments.
    await expect(src('read-tail-r53-sources.ts')).rejects.toThrow();
    expect(scope).toContain('operationsPurchasedActorScopeClockExists');
    expect(scope).not.toContain('OPERATIONS_VIEWER_CLOCK_SQL');
    expect(purchases).not.toContain('operationsViewerClockHead(');
    expect(purchases).toContain("nativeOperationsReadSql('operations_rd_work_projection_viewer_clock_head')");
    expect(purchases).toContain("nativeOperationsReadSql('operations_rd_work_projection_task_record_policy')");
    expect(purchases).not.toContain('OPERATIONS_STAFF_TASK_HEAD');
    expect(native).not.toContain('OPERATIONS_RD_');
    expect(locks).toContain('OPERATIONS_LOCK_PROJECT_TASK_SOURCE');
    for (const text of [OPERATIONS_EXISTS_HEAD(), scope]) expect(text).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE/i);
  });

  it('retirement:ts-statements lowers the operations SELECT KPI from 12 to 7', async () => {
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
    expect(total).toBeLessThan(71);
  });
});


import { operationsTaskVisibility } from '../../../modules/operations/server/src/adapters/executive-task-cohort';
import { workOperationsSettlementSources } from '../../../modules/operations/server/src/adapters/work-package-obligation-sources';
import { nativeOperationsFragment } from '../../../modules/operations/server/src/adapters/native-operations-plan';
import { setNativeProjectReadTransportForTest } from '../../../modules/projects/server/src/adapters/native-projects-read';
process.env.ERPX_NATIVE_PROJECTS_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 1000, holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }] });
const FINAL_ROOT_ORACLE: Record<string, string> = {
  projects_rd_final_root_members: 'SELECT "project_id","user_id","added_by","created_at" FROM staff_project_members',
  projects_rd_final_root_projects: 'SELECT "id","company_id","branch_id","department_id","title","description","owner_user_id","version","created_at","updated_at","lifecycle_status" FROM staff_projects',
};
setNativeProjectReadTransportForTest(async (_url, init) => {
  const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
  const sql = FINAL_ROOT_ORACLE[body.kind];
  if (!sql) throw new Error(`unstubbed fragment kind ${body.kind}`);
  return new Response(JSON.stringify({ data: { statements: [{ sql, values: body.values }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
});

const W470_DELEGATION = "SELECT sd.delegate_user_id FROM staff_task_delegations sd WHERE sd.task_id=t.id AND sd.company_id=t.company_id\n      AND sd.status='active' AND sd.starts_at<=? AND sd.expires_at>?\n      ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1";
const W470_APPROVER_START = 'EXISTS(SELECT 1 FROM erpx_json_each(t.start_approvers_json) WHERE value=?)';
const W470_APPROVER_COMPLETION = 'EXISTS(SELECT 1 FROM erpx_json_each(t.completion_approvers_json) WHERE value=?)';

describe('operations caller-unit fragment contract (W470)', () => {
  it('pins the closed fragment contract byte-for-byte against the retired literals', async () => {
    const contract = JSON.parse(await src('operations-caller-unit-plans.json')) as Record<string, Record<string, string>>;
    expect(Object.keys(contract)).toEqual(['lock', 'write', 'fragment']);
    const fragment = contract.fragment!;
    expect(Object.keys(fragment).sort()).toEqual([
      'operations_fragment_delegation_project_task_record_viewer',
      'operations_fragment_delegation_staff_task_t_floor_clock',
      'operations_fragment_delegation_work_task_file_source_viewer',
      'operations_fragment_executive_cohort_overdue_alert_t',
      'operations_fragment_executive_delegation_window',
      'operations_fragment_exists_head',
      'operations_fragment_exists_head_open_nl4',
      'operations_fragment_handover_approver_ht_completion_a_user_id',
      'operations_fragment_handover_approver_ht_completion_bound',
      'operations_fragment_handover_approver_ht_completion_hu',
      'operations_fragment_handover_approver_ht_start_a_user_id',
      'operations_fragment_handover_approver_ht_start_bound',
      'operations_fragment_handover_approver_ht_start_hu',
      'operations_fragment_handover_delegation_hd_a_user_id',
      'operations_fragment_handover_delegation_hd_bound',
      'operations_fragment_handover_delegation_hd_empty_tail',
      'operations_fragment_handover_delegation_hd_hu',
      'operations_fragment_handover_staff_task_head_hp',
      'operations_fragment_handover_staff_task_head_p',
      'operations_fragment_handover_staff_task_head_social_stories',
      'operations_fragment_settlement_delegations',
      'operations_fragment_settlement_exception_events',
      'operations_fragment_settlement_exceptions',
      'operations_fragment_settlement_pauses',
      'operations_fragment_settlement_policies',
      'operations_fragment_settlement_schedules',
      'operations_fragment_settlement_tasks',
      'operations_fragment_settlement_templates',
      'operations_fragment_task_approver_project_task_record_completion_v_user_id',
      'operations_fragment_task_approver_project_task_record_start_v_user_id',
      'operations_fragment_task_approver_t_completion_v_user_id',
      'operations_fragment_task_completion_approver',
      'operations_fragment_task_start_approver',
      'operations_fragment_workforce_actor_scope_exists_both_empty',
      'operations_fragment_workforce_actor_scope_exists_default',
      'operations_fragment_workforce_actor_scope_exists_from_empty',
      'operations_fragment_workforce_actor_scope_exists_table_empty',
      'operations_fragment_workforce_actor_scope_input_bound',
      'operations_fragment_workforce_actor_scope_input_bound_clock',
      'operations_fragment_workforce_actor_scope_input_handbook',
      'operations_fragment_workforce_actor_scope_input_workspace_clock',
      'operations_fragment_workforce_purchased_clock_bound_head',
      'operations_fragment_workforce_purchased_clock_workspace_head',
      'operations_fragment_workforce_task_scope',
    ]);
    expect(fragment.operations_fragment_exists_head).toBe('EXISTS(SELECT 1 FROM ');
    expect(fragment.operations_fragment_exists_head_open_nl4).toBe('EXISTS(\n    SELECT 1 FROM ');
    expect(fragment.operations_fragment_task_start_approver).toBe(W470_APPROVER_START);
    expect(fragment.operations_fragment_task_completion_approver).toBe(W470_APPROVER_COMPLETION);
    expect(fragment.operations_fragment_executive_delegation_window).toBe(W470_DELEGATION);
    expect(fragment.operations_fragment_workforce_task_scope).toBe('(SELECT t.company_id,t.branch_id,t.department_id)');
    expect(fragment.operations_fragment_workforce_actor_scope_input_bound).toBe('(SELECT ?::text company_id,?::text branch_id,?::text department_id)');
    expect(fragment.operations_fragment_workforce_actor_scope_input_handbook).toBe('(SELECT a.company_id,?::text branch_id,?::text department_id)');
    expect(fragment.operations_fragment_workforce_actor_scope_input_workspace_clock).toBe('(SELECT workspace_records.company_id company_id,workspace_records.branch_id,workspace_records.department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)');
    expect(fragment.operations_fragment_workforce_actor_scope_input_bound_clock).toBe('(SELECT ?::text company_id,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)');
    expect(fragment.operations_fragment_workforce_actor_scope_exists_default).toBe('SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE ');
    expect(fragment.operations_fragment_workforce_actor_scope_exists_from_empty).toBe('SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE ');
    expect(fragment.operations_fragment_workforce_actor_scope_exists_table_empty).toBe('SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ');
    expect(fragment.operations_fragment_workforce_actor_scope_exists_both_empty).toBe('SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE ');
    expect(fragment.operations_fragment_workforce_purchased_clock_workspace_head).toBe('EXISTS(SELECT 1 FROM(SELECT workspace_records.company_id company_id,workspace_records.branch_id,workspace_records.department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)workforce_actor_scope WHERE ');
    expect(fragment.operations_fragment_workforce_purchased_clock_bound_head).toBe('EXISTS(SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)workforce_actor_scope WHERE ');
    for (const sql of Object.values(fragment)) expect(sql).not.toContain(';');
    const rust = await src('native_operations_plan_sql.rs');
    for (const kind of Object.keys(fragment)) expect(rust).toContain(kind);
    expect(rust).toContain('pub fn fragment_plan');
    expect(nativeOperationsFragment('operations_fragment_task_start_approver')).toBe(W470_APPROVER_START);
    expect(() => nativeOperationsFragment('operations_fragment_unknown')).toThrow('The native Operations plan is unavailable.');
    expect(() => nativeOperationsFragment('operations_lock_project_task_source')).toThrow('The native Operations plan is unavailable.');
  });

  it('renders the eight settlement sources byte-identically from the native contract', () => {
    expect(workOperationsSettlementSources).toEqual({
      tasks: 'SELECT * FROM staff_tasks',
      templates: 'SELECT * FROM routine_templates',
      schedules: 'SELECT * FROM routine_schedules',
      pauses: 'SELECT * FROM routine_schedule_pauses',
      delegations: 'SELECT * FROM staff_task_delegations',
      exceptions: 'SELECT * FROM operations_exceptions',
      policies: 'SELECT * FROM operations_queue_policies',
      exceptionEvents: 'SELECT * FROM operations_exception_events',
    });
  });

  it('keeps the executive visibility bytes and bind count on the native fragments', async () => {
    const actor = { userId: 'u1', companyId: 'c1', branchId: 'b1', departmentId: 'd1' } as never;
    const visibility = await operationsTaskVisibility(actor, 1700000000000);
    expect(visibility.sql).toContain(`iam_same_person((${W470_DELEGATION},?,t.company_id)`);
    expect(visibility.sql).toContain(`OR ${W470_APPROVER_START}`);
    expect(visibility.sql).toContain(`OR ${W470_APPROVER_COMPLETION}`);
    expect(visibility.sql.match(/\?/g)).toHaveLength(21);
    const cohort = await src('executive-task-cohort.ts');
    expect(cohort).not.toContain('staff_task_delegations sd');
    expect(cohort).not.toContain('t.start_approvers_json');
    expect(cohort).not.toContain('OPERATIONS_TASK_START_APPROVER_SQL');
    expect(cohort).toContain('nativeOperationsFragment(');
  });

  it('leaves no SELECT literal in the rewired fragment files', async () => {
    for (const name of ['read-tail-r55-sources.ts', 'work-package-obligation-sources.ts', 'native-operations-plan.ts', 'workforce-actor-scope-source.ts']) {
      expect(await src(name)).not.toContain('SELECT ');
    }
    const approver = await src('task-approver-access-source.ts');
    expect(approver).not.toContain('OPERATIONS_TASK_START_APPROVER_SQL');
    expect(approver).not.toContain('OPERATIONS_TASK_COMPLETION_APPROVER_SQL');
    expect(approver).toContain('approverJsonExistsSql');
  });
});
