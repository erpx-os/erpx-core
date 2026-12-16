import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { operationsTaskCohort, operationsTaskVisibility } from '../../../modules/operations/server/src/adapters/executive-task-cohort';
import { OPERATIONS_EXISTS_HEAD } from '../../../modules/operations/server/src/adapters/read-tail-r55-sources';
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

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('operations read-tail r58 projection-source head consolidation', () => {
  it('keeps the overdue-alert bytes in the native Rust successor', async () => {
    const rust = await src('native_operations_read_sql.rs');
    expect(rust).toContain('pub const RD_EXEC_METRIC_OPERATIONS_ESCALATIONS_STATUS_BSCOPE');
    expect(rust).toContain('operations_rd_exec_metric_operations_escalations_status_bscope');
    expect(rust).toContain('FROM staff_notifications) n');
    expect(rust).toContain("n.record_type='staff_task_alert'");
    expect(rust).toContain("n.id LIKE 'staff-task-alert-overdue-%'");
  });

  it('keeps the cohort values contract without pinning rendered SQL', async () => {
    const actor = { companyId: 'co', userId: 'u1', branchId: 'b1', departmentId: 'd1' } as never;
    const vis = await operationsTaskVisibility(actor, 1000);
    expect(vis.values.slice(0, 15)).toEqual([
      'co', 'b1', 'b1', 'd1', 'd1', 'u1', 'u1', 1000, 1000, 'u1', 'u1', 'u1', 'u1', 'u1', 'u1',
    ]);
    const filters = { from: '2026-01-01', to: '2026-01-02' };
    expect(operationsTaskCohort('operations-escalations', 't', actor, filters, 1000).values).toEqual([1000, 'u1']);
    expect(operationsTaskCohort('open-operations-exceptions', 't', actor, filters, 1000).values).toEqual([1000]);
    expect(operationsTaskCohort('exception-resolution-time', 't', actor, filters, 1000).values)
      .toEqual([Date.parse(filters.from), Date.parse(filters.to) + 86_400_000]);
  });

  it('keeps the staff-level reader on the native lane', async () => {
    const staff = await src('staff-facts.ts');
    expect(staff).not.toContain('OPERATIONS_PROJECTION_FROM_SOURCE(');
    expect(staff).toContain('nativeLane28StaffLevels');
  });

  it('retires prior r53/r56/viewer-clock helpers and leaves native reads, locks and r55 untouched', async () => {
    const [scope, native, locks, r55] = await Promise.all([
      src('workforce-actor-scope-source.ts'), src('native-operations-read.ts'),
      src('project-source-locks.ts'), src('read-tail-r55-sources.ts'),
    ]);
    // TS splicer files are deleted outright; Rust kinds own the fragments.
    await expect(src('read-tail-r53-sources.ts')).rejects.toThrow();
    await expect(src('read-tail-r56-sources.ts')).rejects.toThrow();
    expect(scope).toContain('operationsPurchasedActorScopeClockExists');
    expect(r55).toContain('OPERATIONS_EXISTS_HEAD');
    expect(OPERATIONS_EXISTS_HEAD()).toBe('EXISTS(SELECT 1 FROM ');
    expect(native).not.toContain('OPERATIONS_RD_');
    expect(locks).toContain('OPERATIONS_LOCK_PROJECT_TASK_SOURCE');
  });

  it('retirement:ts-statements lowers the operations SELECT KPI below 62', async () => {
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
    expect(total).toBeLessThan(62);
  });
});
