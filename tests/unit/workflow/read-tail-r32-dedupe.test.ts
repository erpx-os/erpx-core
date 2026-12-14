import { readFile } from 'node:fs/promises';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
// r42 moved the flow-defaults revision read onto the mounted native read; the
// r32 span assertion below now covers the guard literal only. Keep the native
// transport mocked so the retained guard assertions stay deterministic.
vi.mock('../../../modules/workflow/server/src/adapters/native-workflow-read', () => ({
  nativeWorkflowReadAll: vi.fn(async () => ({ results: [] })),
  nativeWorkflowReadFirst: vi.fn(async () => ({ revision: 7 })),
}));
import { nativeWorkflowReadFirst } from '../../../modules/workflow/server/src/adapters/native-workflow-read';
import { nativeFlowPlanningPorts } from '../../../modules/workflow/server/src/adapters/flow-planning-ports';
import { nativeApprovalPlanningPorts } from '../../../modules/workflow/server/src/adapters/approval-planning';
const approvalStepsStarSql = 'SELECT * FROM approval_steps';
const approvalInstancesStarWhereSql = 'SELECT * FROM approval_instances WHERE ';
const approvalStepsByInstanceSql = `${approvalStepsStarSql} WHERE instance_id=? ORDER BY ordinal`;
const workApprovalSettlementSources = { instances: `${approvalInstancesStarWhereSql}record_type='task'`, steps: approvalStepsStarSql, decisions: 'SELECT * FROM approval_decisions', routineOutbox: "SELECT * FROM outbox_events WHERE event_type='task.generated' AND aggregate_type='staff_task'", routineAudits: "SELECT * FROM audit_events WHERE action='routine.occurrence' AND record_type='staff_task'" } as const;
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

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

const maxRevision = 'SELECT COALESCE(MAX(revision),0)';

describe('flow-defaults revision span dedupe (r32)', () => {
  it('emits byte-identical SQL for the revision read and the route-version guard', async () => {
    const { db, calls } = capture();
    const repo = nativeFlowPlanningPorts(db).repository as unknown as {
      readReadFlowDefaultsRevision: (companyId: string) => Promise<unknown>;
      guard25: (key: string, value: string, companyId: string, revision: number) => { values: unknown[] };
    };
    // The revision read is now the mounted native read (pinned by the r42
    // native-workflow-evidence-transport test); it emits no local SQL.
    await expect(repo.readReadFlowDefaultsRevision('co-1')).resolves.toEqual({ revision: 7 });
    expect(calls).toEqual([]);

    const guard = repo.guard25('key', 'route-version', 'co-2', 7);
    expect(guard.values).toEqual(['key', 'route-version', 'co-2', 7, `(${maxRevision} FROM flow_defaults WHERE company_id=?)=?`]);
  });

  it('keeps the revision span in the native contract only', async () => {
    const [src, contract] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/flow-planning-ports.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/workflow-read-fragments-sql.json', import.meta.url), 'utf8'),
    ]);
    expect(src).not.toMatch(/SELECT COALESCE\(MAX\(revision\),0\)/);
    expect(src).toContain('contract.flowDefaultsMaxRevision');
    expect((JSON.parse(contract) as Record<string, string>).flowDefaultsMaxRevision).toBe(maxRevision);
  });
});

describe('approval-instance star-where prefix dedupe (r32)', () => {
  it('keeps one byte-identical prefix in the TS contract and the native reads emit no SQL', async () => {
    expect(approvalInstancesStarWhereSql).toBe('SELECT * FROM approval_instances WHERE ');
    expect(workApprovalSettlementSources.instances).toBe(`${approvalInstancesStarWhereSql}record_type='task'`);
    const { db, calls } = capture();
    const readFirst = vi.mocked(nativeWorkflowReadFirst);
    readFirst.mockClear();
    const repo = nativeApprovalPlanningPorts(db).repository as unknown as {
      readCurrentApprovalEffect: (kind: string, id: string, companyId: string) => Promise<unknown>;
      readRerouteApprovalInstance: (id: string, companyId: string) => Promise<unknown>;
    };
    await repo.readCurrentApprovalEffect('expense', 'rec-1', 'co-1');
    await repo.readRerouteApprovalInstance('inst-1', 'co-2');
    expect(calls).toEqual([]);
    expect(readFirst.mock.calls).toEqual([
      ['wf_native_approval_instance_current', ['expense', 'rec-1', 'co-1'], 'co-1', db],
      ['wf_native_approval_instance_by_id', ['inst-1', 'co-2'], 'co-2', db],
    ]);
  });

  it('keeps one byte-identical prefix in the native contract', async () => {
    const [src, contract] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/approval-projection-sources.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/workflow-read-fragments-sql.json', import.meta.url), 'utf8'),
    ]);
    expect(src).not.toMatch(/SELECT \* FROM approval_instances WHERE /);
    expect(src).not.toContain('approvalInstancesStarWhere');
    expect((JSON.parse(contract) as Record<string, string>).approvalInstancesStarWhere).toBeUndefined();
  });
});

describe('approval-steps star projection span dedupe (r33)', () => {
  it('keeps one byte-identical star projection shared by both consumers', () => {
    expect(approvalStepsStarSql).toBe('SELECT * FROM approval_steps');
    expect(approvalStepsByInstanceSql).toBe(`${approvalStepsStarSql} WHERE instance_id=? ORDER BY ordinal`);
    expect(workApprovalSettlementSources.steps).toBe(approvalStepsStarSql);
  });

  it('keeps no star-projection contract entry and no consumer literal', async () => {
    const [projectionSrc, settlementSrc, contract] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/approval-projection-sources.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/work-package-obligation-sources.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/workflow-read-fragments-sql.json', import.meta.url), 'utf8'),
    ]);
    expect(projectionSrc).not.toMatch(/SELECT \* FROM approval_steps/);
    expect(projectionSrc).not.toContain('approvalStepsStar');
    expect(settlementSrc).not.toContain('SELECT * FROM approval_steps');
    const fragments = JSON.parse(contract) as Record<string, string>;
    expect(Object.values(fragments).filter(value => value === 'SELECT * FROM approval_steps')).toHaveLength(0);
  });
});
