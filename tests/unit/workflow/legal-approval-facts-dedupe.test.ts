import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { selectHeadSql } from '../../../modules/workflow/server/src/adapters/closed-projection-sources';
const approvalStepByOrdinalSql = (columns: string) => `${selectHeadSql}${columns} FROM approval_steps WHERE instance_id=? AND ordinal=?`;
import { legalApprovalFacts } from '../../../modules/workflow/server/src/adapters/legal-approval-facts';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const pointReadSql = (columns: string) => `SELECT ${columns} FROM approval_steps WHERE instance_id=? AND ordinal=?`;

// Stub the wave3 planner transport: kind -> byte-oracle SQL, echoes binds.
const plannedSql: Record<string, string> = {
  wf_native_approval_steps_by_instance: 'SELECT * FROM approval_steps WHERE instance_id=? ORDER BY ordinal',
  wf_native_read_approval_step_by_ordinal: pointReadSql('*'),
  wf_native_read_approval_step_approver_by_ordinal: pointReadSql('approver_user_id'),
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

describe('legal approval ordinal point-read generator family (r30)', () => {
  it('emits byte-identical SQL for both projections', () => {
    expect(approvalStepByOrdinalSql('*')).toBe(pointReadSql('*'));
    expect(approvalStepByOrdinalSql('approver_user_id')).toBe(pointReadSql('approver_user_id'));
  });
  it('routeSteps prepares the instance-ordered star read with unchanged binds', async () => {
    const { db, calls } = capture();
    await legalApprovalFacts(db).routeSteps({ instanceId: 'inst-0' });
    expect(calls).toEqual([{ sql: 'SELECT * FROM approval_steps WHERE instance_id=? ORDER BY ordinal', binds: ['inst-0'] }]);
  });
  it('currentStep prepares the * projection with unchanged binds', async () => {
    const { db, calls } = capture();
    await legalApprovalFacts(db).currentStep({ instanceId: 'inst-1', currentStep: 3 });
    expect(calls).toEqual([{ sql: pointReadSql('*'), binds: ['inst-1', 3] }]);
  });
  it('nextReviewer prepares the approver_user_id projection with unchanged binds', async () => {
    const { db, calls } = capture();
    await legalApprovalFacts(db).nextReviewer({ instanceId: 'inst-2', nextStep: 4 });
    expect(calls).toEqual([{ sql: pointReadSql('approver_user_id'), binds: ['inst-2', 4] }]);
  });
  it('keeps one generator definition and moves the point reads onto the native planner kinds (r52)', async () => {
    const { readFile } = await import('node:fs/promises');
    const [sources, facts] = await Promise.all([
      readFile(new URL('../../../modules/workflow/server/src/adapters/approval-projection-sources.ts', import.meta.url), 'utf8'),
      readFile(new URL('../../../modules/workflow/server/src/adapters/legal-approval-facts.ts', import.meta.url), 'utf8'),
    ]);
    expect(sources.match(/`SELECT \$\{columns\} FROM approval_steps WHERE instance_id=\? AND ordinal=\?`/g) ?? []).toHaveLength(0);
    expect(sources.match(/`\$\{selectHeadSql\}\$\{columns\} FROM approval_steps WHERE instance_id=\? AND ordinal=\?`/g) ?? []).toHaveLength(0);
    expect(facts).not.toContain('FROM approval_steps WHERE instance_id=? AND ordinal=?');
    expect(facts).not.toContain('approvalStepByOrdinalSql(');
    expect(facts).not.toContain('native-workflow-read-sources.json');
    expect(facts).toContain("'wf_native_approval_steps_by_instance'");
    expect(facts).toContain("'wf_native_read_approval_step_by_ordinal'");
    expect(facts).toContain("'wf_native_read_approval_step_approver_by_ordinal'");
    expect(plannedSql.wf_native_approval_steps_by_instance).toBe('SELECT * FROM approval_steps WHERE instance_id=? ORDER BY ordinal');
    expect(plannedSql.wf_native_read_approval_step_by_ordinal).toBe(pointReadSql('*'));
    expect(plannedSql.wf_native_read_approval_step_approver_by_ordinal).toBe(pointReadSql('approver_user_id'));
  });
});
