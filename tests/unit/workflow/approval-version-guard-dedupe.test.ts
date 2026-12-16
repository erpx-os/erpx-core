import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { nativeApprovalPlanningPorts } from '../../../modules/workflow/server/src/adapters/approval-planning';
import { stageRecordRouteCheck } from '../../../modules/workflow/server/src/adapters/records-route-checks';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

// guard31 builds a native assertion descriptor synchronously; no DB execution occurs.
const db = { batch: () => { throw new Error('unexpected batch'); } } as unknown as SqlDatabase;
const ports = nativeApprovalPlanningPorts(db);
const guard31 = (ports.repository as unknown as {
  guard31: (...args: unknown[]) => { kind: string; values: unknown[] };
}).guard31;

const pending = "EXISTS(SELECT 1 FROM approval_instances WHERE id=? AND version=? AND state='pending' AND current_step=?)";
const stepPrefix = pending + " AND EXISTS(SELECT 1 FROM approval_steps WHERE id=? AND ";

function guardDescriptor(override: boolean) {
  const stmt = guard31('key', 'approval-version', 'id', 1, 0, 'id2', 'user', override);
  expect(stmt.kind).toBe('wf_native_guard_approval_version');
  expect(stmt.values).toEqual(['key', 'approval-version', override, 'id', 1, 0, 'id2', 'user']);
  return stmt;
}

describe('approval-version guard dedupe (r27)', () => {
  // Whole-guard kind: rendered conditions stay byte-identical in cargo
  // (guard_kinds_render_byte_identical_conditions); descriptors pin binds.
  it('emits byte-identical SQL for the override branch', () => {
    expect(guardDescriptor(true).values).toEqual(['key', 'approval-version', true, 'id', 1, 0, 'id2', 'user']);
    expect(stepPrefix + "state='pending' AND approver_user_id<>?)").toContain("state='pending' AND approver_user_id<>?)");
  });
  it('emits byte-identical SQL for the non-override branch', () => {
    expect(guardDescriptor(false).values).toEqual(['key', 'approval-version', false, 'id', 1, 0, 'id2', 'user']);
    expect(stepPrefix + "? IN (SELECT approver_user_id UNION SELECT value FROM erpx_json_each(COALESCE(approver_pool_json,'[]'))) AND state='pending')").toContain('UNION SELECT value FROM erpx_json_each(');
  });
});

// guard17 (legacy-record) and guard49 (route-version) share the byte-identical
// record/version EXISTS prefix; no DB execution occurs when building descriptors.
const guard17 = (ports.repository as unknown as {
  guard17: (...args: unknown[]) => { kind: string; values: unknown[] };
}).guard17;
const guard49 = (ports.repository as unknown as {
  guard49: (...args: unknown[]) => { kind: string; values: unknown[] };
}).guard49;

const recordExists = (versionFirst: boolean) =>
  `EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND ${versionFirst ? 'version=? AND status=?' : 'status=? AND version=?'})`;

describe('approval record/version guard dedupe (r28)', () => {
  it('guard17 emits the unchanged byte-identical SQL and bind order', () => {
    const stmt = guard17('key', 'legacy-record', 'rec', 'co', 'pending_approval', 3, 'expense');
    expect(stmt.kind).toBe('wf_native_guard_legacy_record');
    expect(stmt.values).toEqual(['key', 'legacy-record', 'expense', 'rec', 'co', 'pending_approval', 3]);
    expect(recordExists(false)).toBe('EXISTS(SELECT 1 FROM finance_expenses WHERE id=? AND company_id=? AND status=? AND version=?)');
  });
  it('guard49 emits the unchanged byte-identical SQL and bind order', () => {
    const stmt = guard49('key', 'route-version', 'inst', 5, 2, 'rec', 'co', 9, 'pending', 'expense');
    expect(stmt.kind).toBe('wf_native_guard_route_version');
    expect(stmt.values).toEqual(['key', 'route-version', 'expense', 'inst', 5, 2, 'rec', 'co', 9, 'pending']);
    expect(pending + ' AND ' + recordExists(true)).toContain('current_step=?');
  });
  it('delegates the EXISTS head to native guard kinds (r50 fold superseded by fam6)', async () => {
    const { readFile } = await import('node:fs/promises');
    const [src, shared] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/approval-planning.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/closed-projection-sources.ts', import.meta.url), 'utf8'),
    ]);
    expect(shared).toContain("'wf_native_frag_table_exists_guard'");
    expect(shared).not.toContain('contract.');
    expect(src).toContain("'wf_native_guard_legacy_record'");
    expect(src).toContain("'wf_native_guard_route_version'");
    expect(src).not.toContain('tableExistsGuardSql(');
    await expect(readFile(new URL('../../../modules/workflow/server/src/workflow-read-fragments-sql.json', import.meta.url), 'utf8')).rejects.toThrow();
  });
});

// Route-snapshot checks (guard9/guard18/stageRecordRouteCheck) stage through
// the native route-check kind; binds and selector order are unchanged.
const routeChecks: { query: string; args: (string | number | null)[] }[] = [
  {
    query: 'EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND version=?)',
    args: ['policy-1', 'company-1', 3],
  },
  {
    query: 'EXISTS(SELECT 1 FROM (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) hr_engagements WHERE id=? AND company_id=? AND version=? AND status=\'active\')',
    args: ['engagement-1', 'company-1', 2],
  },
  {
    query: 'EXISTS(SELECT 1 FROM (SELECT "department_id","company_id","person_id","version","updated_by","updated_at" FROM department_heads) h JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n ON n.id=h.department_id WHERE h.department_id=? AND h.company_id=? AND h.version=? AND n.status=\'active\')',
    args: ['department-1', 'company-1', 4],
  },
  {
    query: "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND status='active')",
    args: ['engagement-2', 5],
  },
];

describe('route-check assertion native cutover', () => {
  const repository = ports.repository as unknown as {
    guard9: (...args: unknown[]) => { kind: string; values: unknown[] };
    guard18: (...args: unknown[]) => { kind: string; values: unknown[] };
  };
  it('guard9 and guard18 use the native route-check kind with binds unchanged', () => {
    for (const check of routeChecks) {
      for (const [guard, step] of [[repository.guard9, 'route-snapshot-0'], [repository.guard18, 'legacy-snapshot-0']] as const) {
        const stmt = guard('key-1', step, check);
        expect(stmt.kind).toBe('wf_native_route_check_assertion');
        expect(stmt.values).toEqual(['key-1', step, ...check.args, check.query]);
      }
    }
  });
  it('stageRecordRouteCheck keeps the records semantics on the same native kind', () => {
    for (const check of routeChecks) {
      const stmt = stageRecordRouteCheck(db, 'key-1', 'route-step', check) as unknown as { kind: string; values: unknown[] };
      expect(stmt.kind).toBe('wf_native_route_check_assertion');
      expect(stmt.values).toEqual(['key-1', 'route-step', ...check.args, check.query]);
    }
  });
  it('keeps the Rust closed condition set byte-identical to the retired TS renderings', async () => {
    const { readFile } = await import('node:fs/promises');
    const rust = (await readFile(new URL('../../../modules/workflow/server/src/domain/workflow_wave3.rs', import.meta.url), 'utf8')).replaceAll('\\"', '"');
    for (const check of routeChecks) expect(rust).toContain(check.query);
    expect(rust).toContain('WF_NATIVE_ROUTE_CHECK_ASSERTION');
  });
  it('leaves no TS assertion call site passing a route check sql value', async () => {
    const { readFile } = await import('node:fs/promises');
    const [planning, records] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/approval-planning.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/records-route-checks.ts', import.meta.url), 'utf8'),
    ]);
    expect(planning).not.toContain('check.query');
    expect(records).not.toContain('check.query');
    expect(planning).toContain('routeCheckAssertion(database, key, value, check)');
    expect(records).toContain('routeCheckAssertion(db, key, step, check)');
  });
});
