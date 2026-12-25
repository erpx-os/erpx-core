import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// Recording fake for the Workflow assertion writer: captures the db/key the
// Organization guard descriptor plans with and any context forwarded to it,
// so the caller-unit vs creation-db fallback choice is observable without HTTP.
const workflow = vi.hoisted(() => {
  const result = { results: [] as Array<Record<string, unknown>>, success: true, meta: { changes: 1, duration: 0 } };
  const calls: Array<{
    db: unknown; id: string; step: string;
    plan: { sql: string; values: readonly unknown[] };
    context: unknown; runCalls: number; planCalls: number;
  }> = [];
  const state = { fail: null as unknown };
  const assertionPlan = (db: unknown, id: string, step: string, plan: { sql: string; values: readonly unknown[] }) => {
    const call = { db, id, step, plan, context: undefined as unknown, runCalls: 0, planCalls: 0 };
    calls.push(call);
    const descriptor = {
      withContext(next: unknown) { call.context = next; return descriptor; },
      async planStatement() { call.planCalls++; return { sql: 'planned-assertion-sql', values: [] as unknown[], async run() { return result; } }; },
      async run() { call.runCalls++; if (state.fail) throw state.fail; return result; },
    };
    return descriptor;
  };
  return { result, calls, state, assertionPlan, assertion: () => assertionPlan(undefined, '', '', { sql: '', values: [] }) };
});
vi.mock('@erpx/workflow-server/public/command-assertions', () => ({
  assertionPlan: workflow.assertionPlan,
  assertion: workflow.assertion,
}));

// Minimal stubs so the real Collaboration commit (nativeCollaborationCommit)
// can load; only the guard flush inside it is exercised below.
vi.mock('@erpx/identity-access-server/public/iam-store', () => ({ iamMutationGuards: () => [] }));
vi.mock('@erpx/identity-access-server/public/workflow-command-authority', () => ({
  createWorkflowCommandGuards: () => ({ workflowWorkContextGuards: () => [], workflowAssignmentGuard: () => ({ run: async () => workflow.result }) }),
  workflowActiveContext: async () => null,
  workflowActiveGrant: async () => false,
}));
vi.mock('@erpx/workflow-server/public/command-guards', () => ({
  workContextGuards: () => [],
  financialConstraintError: () => null,
}));
vi.mock('@erpx/workflow-server/public/command-policies', () => ({
  prepareOwnerCommandStatements: async (_db: unknown, _actor: unknown, _key: string, _op: string, _input: unknown, _id: string, _v: number, effects: unknown) => effects,
}));
vi.mock('@erpx/workflow-server/public/commands', () => ({ replayCommand: async () => null }));
vi.mock('@erpx/workflow-server/public/command-assertion-effects', () => ({
  clearWorkflowCommandAssertions: () => ({ run: async () => workflow.result }),
}));
vi.mock('@erpx/collaboration-server/adapters/native-owner-write', () => ({
  isNativeOwnerWrite: () => false,
}));
vi.mock('@erpx/collaboration-server/adapters/native-collaboration-command', () => ({
  nativeCollaborationCommand: async () => ({}),
}));

import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { nativeOrgGuard } from '../../../modules/organization/server/src/adapters/native-organization-owner-write';
import { operationsLevelHistoryEffects } from '../../../modules/organization/server/src/adapters/operations-level-history-effects';
import { createStaffSettingsApplication } from '../../../modules/operations/server/src/application/staff-settings';
import { nativeOrganizationCommandCommit } from '../../../modules/organization/server/src/adapters/native-organization-command';
import { nativeCollaborationCommit } from '../../../modules/collaboration/server/src/adapters/native-command-commit';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

// Owner-planned guard statement returned by the stubbed native transport.
const GUARD_SQL = "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND status='active')";
const GUARD_VALUES = ['branch-1', 'company-1'];
const KIND = 'org_guard_branch_active';
const VALUES = ['branch-1', 'company-1'];

type AssertionContext = { holdingId?: string; companyId?: string; userId?: string; assignmentId?: string; db?: SqlDatabase; key?: string; now?: number };
type Guard = SqlStatement & { withContext(next: AssertionContext): Guard };

function fakeDb(label: string) {
  const db = {
    label,
    prepare(sql: string) {
      const statement = {
        sql,
        database: db,
        bind() { return statement; },
        async run() { return workflow.result; },
        async first() { return null; },
        async all() { return workflow.result; },
        async raw() { return []; },
      };
      return statement;
    },
    async batch(statements: Array<{ sql?: unknown; database?: unknown }>) {
      if (statements.some((s) => typeof s.sql !== 'string' || s.database !== db)) throw new Error('CROSS_DATABASE_TRANSACTION');
      return statements.map(() => workflow.result);
    },
  };
  return db;
}

const asDb = (db: ReturnType<typeof fakeDb>) => db as unknown as SqlDatabase;
const guard = (database: ReturnType<typeof fakeDb>, key = 'orig-key', companyId = 'company-1') =>
  nativeOrgGuard(KIND, key, 'branch-active', VALUES, asDb(database), companyId) as unknown as Guard;
const actor = { companyId: 'company-1' } as unknown as Parameters<typeof nativeCollaborationCommit>[1];

const fetchUrls: string[] = [];
const originalConfig = process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;

beforeEach(() => {
  workflow.calls.length = 0;
  workflow.state.fail = null;
  fetchUrls.length = 0;
  process.env.ERPX_NATIVE_ORGANIZATION_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:3999',
    timeoutMs: 1_000,
    holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'holding-1' }],
  });
  vi.stubGlobal('fetch', vi.fn(async (url: string) => {
    fetchUrls.push(String(url));
    return new Response(JSON.stringify({ data: { kind: KIND, rows: 0, sql: GUARD_SQL, values: GUARD_VALUES } }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  }));
});
afterEach(() => {
  vi.unstubAllGlobals();
  if (originalConfig === undefined) delete process.env.ERPX_NATIVE_ORGANIZATION_CONFIG;
  else process.env.ERPX_NATIVE_ORGANIZATION_CONFIG = originalConfig;
});

describe('nativeOrgGuard caller context', () => {
  it('forwards withContext({holdingId, companyId, db, key, now}) to the Workflow assertion so it runs on the caller unit', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const result = await guard(captured).withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 }).run();
    expect(result).toBe(workflow.result);
    expect(fetchUrls).toEqual(['http://127.0.0.1:3999/api/v1/companies/company-1/organization/owner-write']);
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]).toMatchObject({
      id: 'caller-key',
      step: 'branch-active',
      plan: { sql: GUARD_SQL, values: GUARD_VALUES },
      runCalls: 1,
    });
    expect(workflow.calls[0]!.db).toBe(asDb(caller));
    expect(workflow.calls[0]!.context).toEqual({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 });
  });

  it('plans into a caller-unit statement without running the guard (workflow commit batch contract)', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const descriptor = guard(captured).withContext({ companyId: 'company-1', db: asDb(caller), key: 'plan-key', now: 7 }) as unknown as Guard & { planStatement(): Promise<{ sql: unknown }> };
    expect(typeof descriptor.planStatement).toBe('function');
    const planned = await descriptor.planStatement();
    expect(typeof planned.sql).toBe('string');
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]).toMatchObject({
      id: 'plan-key',
      step: 'branch-active',
      plan: { sql: GUARD_SQL, values: GUARD_VALUES },
      runCalls: 0,
      planCalls: 1,
    });
    expect(workflow.calls[0]!.db).toBe(asDb(caller));
    expect(workflow.calls[0]!.context).toEqual({ companyId: 'company-1', db: asDb(caller), key: 'plan-key', now: 7 });
  });

  it('defaults key/now/company from creation when a flush context omits them (commerce-style {companyId, db})', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    await guard(captured).withContext({ companyId: 'company-1', db: asDb(caller) }).run();
    expect(workflow.calls[0]!.db).toBe(asDb(caller));
    expect(workflow.calls[0]!.id).toBe('orig-key');
    const context = workflow.calls[0]!.context as AssertionContext;
    expect(context.companyId).toBe('company-1');
    expect(context.db).toBe(asDb(caller));
    expect(context.key).toBe('orig-key');
    expect(typeof context.now).toBe('number');
  });

  it('keeps the creation-db fallback unchanged when no caller context is supplied, with the retained error mapping', async () => {
    const captured = fakeDb('captured');
    const result = await guard(captured).run();
    expect(result).toBe(workflow.result);
    expect(workflow.calls[0]!.db).toBe(asDb(captured));
    expect(workflow.calls[0]!.id).toBe('orig-key');
    // Organization fallback: the captured creation defaults are forwarded as
    // before, so the run()-only Organization commit flush stays on the
    // creation unit.
    const context = workflow.calls[0]!.context as AssertionContext;
    expect(context.companyId).toBe('company-1');
    expect(context.db).toBe(asDb(captured));
    expect(context.key).toBe('orig-key');
    expect(typeof context.now).toBe('number');
    expect(workflow.calls[0]!.runCalls).toBe(1);

    const sentinel = Object.assign(new Error('ASSERTION_FAILED'), { status: 409, code: 'ASSERTION_FAILED' });
    workflow.state.fail = sentinel;
    await expect(guard(captured).run()).rejects.toBe(sentinel);
    await expect(guard(captured).withContext({ companyId: 'company-1', db: asDb(captured), key: 'k', now: 1 }).run()).rejects.toBe(sentinel);
  });

  it('still honors a companyId override for both planning and the forwarded context', async () => {
    const captured = fakeDb('captured');
    await guard(captured).withContext({ companyId: 'other-company' }).run();
    expect(fetchUrls).toEqual(['http://127.0.0.1:3999/api/v1/companies/other-company/organization/owner-write']);
    const context = workflow.calls[0]!.context as AssertionContext;
    expect(context.companyId).toBe('other-company');
    // db omitted by the caller context: creation default fills it.
    expect(context.db).toBe(asDb(captured));
    expect(workflow.calls[0]!.db).toBe(asDb(captured));
  });

  it('merges successive withContext calls so a later db override wins without dropping companyId', async () => {
    const captured = fakeDb('captured');
    const first = fakeDb('first');
    const second = fakeDb('second');
    await guard(captured)
      .withContext({ companyId: 'company-1', db: asDb(first) })
      .withContext({ db: asDb(second) })
      .run();
    expect(workflow.calls[0]!.db).toBe(asDb(second));
    const context = workflow.calls[0]!.context as AssertionContext;
    expect(context.companyId).toBe('company-1');
    expect(context.db).toBe(asDb(second));
  });
});

describe('nativeOrgGuard through the Collaboration guard flush', () => {
  it('runs on the flush caller unit (not the creation database) via withContext', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const effects = [guard(captured)] as unknown as SqlStatement[];
    await nativeCollaborationCommit(asDb(caller), actor, 'flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects);
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]!.db).toBe(asDb(caller));
    expect(workflow.calls[0]!.id).toBe('flush-key');
    const context = workflow.calls[0]!.context as AssertionContext;
    expect(context.companyId).toBe('company-1');
    expect(context.db).toBe(asDb(caller));
    expect(context.key).toBe('flush-key');
    expect(typeof context.now).toBe('number');
  });

  it('still refuses a real statement prepared on another database and never runs the organization guard', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const foreign = fakeDb('foreign');
    const effects = [foreign.prepare('foreign-sql'), guard(captured)] as unknown as SqlStatement[];
    await expect(nativeCollaborationCommit(asDb(caller), actor, 'flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects)).rejects.toThrow('CROSS_DATABASE_TRANSACTION');
    expect(workflow.calls).toHaveLength(0);
  });
});

describe('nativeOrgGuard actor context', () => {
  it('forwards userId and assignmentId from withContext to the Workflow assertion', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    await guard(captured).withContext({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', db: asDb(caller), key: 'actor-key', now: 42 }).run();
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]!.context).toMatchObject({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', key: 'actor-key', now: 42 });
  });

  it('injects the commit actor into nativeOrgGuard effects that only ever saw a bare run()', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const server = createServer((req, res) => {
      req.resume();
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ data: { kind: 'command.receipt', rows: 0 } }));
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    try {
      const port = (server.address() as AddressInfo).port;
      process.env.ERPX_NATIVE_ORGANIZATION_CONFIG = JSON.stringify({
        privateBaseUrl: `http://127.0.0.1:${port}`,
        timeoutMs: 1_000,
        holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'holding-1' }],
      });
      const orgActor = {
        companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1',
        holdingId: 'holding-1', holdingSlug: 'acme', role: 'admin', authority: {},
      } as unknown as Parameters<typeof nativeOrganizationCommandCommit>[1];
      const effects = [guard(captured)] as unknown as SqlStatement[];
      await nativeOrganizationCommandCommit(asDb(caller), orgActor, 'org-flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects);
      expect(workflow.calls).toHaveLength(1);
      expect(workflow.calls[0]!.db).toBe(asDb(caller));
      expect(workflow.calls[0]!.context).toMatchObject({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', key: 'org-flush-key' });
      expect((workflow.calls[0]!.context as AssertionContext).db).toBe(asDb(caller));
    } finally {
      await new Promise<void>((resolve) => server.close(() => resolve()));
    }
  });
});

describe('level history statement company forwarding', () => {
  it('plans the staff_level_history_insert statement under the forwarded company', async () => {
    const db = fakeDb('level-history');
    await operationsLevelHistoryEffects(asDb(db), 'company-1').stageChange('level-history-key', 'engagement-1', null, 'level-1', 'user-1', 'reason', 'key-1', 42);
    expect(fetchUrls).toEqual(['http://127.0.0.1:3999/api/v1/companies/company-1/organization/owner-write']);
  });

  it('denies typed when the company is missing and never reaches the native transport', async () => {
    const db = fakeDb('level-history-missing');
    await expect(
      operationsLevelHistoryEffects(asDb(db), '').stageChange('level-history-key', 'engagement-1', null, 'level-1', 'user-1', 'reason', 'key-1', 42),
    ).rejects.toMatchObject({ status: 503, code: 'NATIVE_ORGANIZATION_AUTHORITY_INVALID' });
    expect(fetchUrls).toEqual([]);
  });

  it('forwards actor.companyId from levelChangeStatements into the level history effect', async () => {
    const staged: unknown[][] = [];
    const guarded: unknown[][] = [];
    const application = createStaffSettingsApplication<string>({
      repository: {
        readListLevelsEffect: async () => ({ results: [] }),
        readStaffSettingsLevelspeopledepartmentscanManage: async () => ({ results: [] }),
        guard8: (...args: unknown[]) => { guarded.push(args); return 'guard'; },
        stageLevelChangeStatementsEffect: (...args: unknown[]) => { staged.push(args); return 'staged'; },
      },
      clock: { now: () => 42 },
      staffPeople: async () => [] as never,
      companyAuthority: async () => false as never,
    });
    const actor = { companyId: 'company-9', userId: 'user-9' } as unknown as Parameters<typeof application.levelChangeStatements>[1];
    await application.levelChangeStatements('cmd-1', actor, 'engagement-1', 'level-2', 'level-1', 'reason');
    expect(guarded).toEqual([['cmd-1', 'level-active', 'level-2', 'company-9']]);
    expect(staged).toEqual([['level-history-cmd-1', 'engagement-1', 'level-1', 'level-2', 'user-9', 'reason', 'cmd-1', 42, 'company-9']]);
  });
});
