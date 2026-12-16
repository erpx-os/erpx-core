import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// Recording fake for the Workflow assertion writer: captures the db/key the
// Support guard descriptor plans with and any context forwarded to it, so the
// caller-unit vs untouched-fallback choice is observable without HTTP.
const workflow = vi.hoisted(() => {
  const result = { results: [] as Array<Record<string, unknown>>, success: true, meta: { changes: 1, duration: 0 } };
  const calls: Array<{
    db: unknown; id: string; step: string;
    plan: { sql: string; values: readonly unknown[] };
    context: unknown; runCalls: number;
  }> = [];
  const state = { fail: null as unknown };
  const assertionPlan = (db: unknown, id: string, step: string, plan: { sql: string; values: readonly unknown[] }) => {
    const call = { db, id, step, plan, context: undefined as unknown, runCalls: 0 };
    calls.push(call);
    const descriptor = {
      withContext(next: unknown) { call.context = next; return descriptor; },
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

import { nativeSupportGuardEffect, nativeSupportGuardPlan, nativeSupportReadPlan } from '../../../modules/support/server/src/adapters/native-support-read';
import { nativeCollaborationCommit } from '../../../modules/collaboration/server/src/adapters/native-command-commit';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

// Owner-planned guard statement returned by the stubbed native transport.
const GUARD_SQL = "EXISTS(SELECT 1 FROM support_incidents WHERE id=? AND company_id=? AND version=?)";
const GUARD_VALUES = ['incident-1', 'company-1', 3];
const VALUES = ['incident-1', 'company-1', 3];

type AssertionContext = { holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number };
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
const guard = (database: ReturnType<typeof fakeDb>, key = 'orig-key') =>
  nativeSupportGuardEffect('support_gd_attachment_incident_version', key, 'attachment-owner-0', VALUES, asDb(database)) as unknown as Guard;
const actor = { companyId: 'company-1' } as unknown as Parameters<typeof nativeCollaborationCommit>[1];

const fetchBodies: unknown[] = [];
const originalConfig = process.env.ERPX_NATIVE_SUPPORT_PLAN_CONFIG;

beforeEach(() => {
  workflow.calls.length = 0;
  workflow.state.fail = null;
  fetchBodies.length = 0;
  process.env.ERPX_NATIVE_SUPPORT_PLAN_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:3997',
    timeoutMs: 1_000,
    holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company-1' }],
  });
  vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
    fetchBodies.push(JSON.parse(String(init.body)));
    return new Response(JSON.stringify({ data: { statements: [{ sql: GUARD_SQL, values: GUARD_VALUES, guard: true }] } }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  }));
});
afterEach(() => {
  vi.unstubAllGlobals();
  if (originalConfig === undefined) delete process.env.ERPX_NATIVE_SUPPORT_PLAN_CONFIG;
  else process.env.ERPX_NATIVE_SUPPORT_PLAN_CONFIG = originalConfig;
});

describe('nativeSupportGuardEffect caller context', () => {
  it('forwards withContext({holdingId, companyId, db, key, now}) to the Workflow assertion so it runs on the caller unit', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const result = await guard(captured).withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 }).run();
    expect(result).toBe(workflow.result);
    expect(fetchBodies).toEqual([{ kind: 'support_gd_attachment_incident_version', values: VALUES, now: expect.any(Number) }]);
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]).toMatchObject({
      id: 'caller-key',
      step: 'attachment-owner-0',
      plan: { sql: GUARD_SQL, values: GUARD_VALUES },
      runCalls: 1,
    });
    expect(workflow.calls[0]!.db).toBe(asDb(caller));
    expect(workflow.calls[0]!.context).toEqual({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 });
  });

  it('defaults key/now from creation when a flush context omits them (commerce-style {companyId, db})', async () => {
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

  it('keeps the untouched inner fallback unchanged when no caller context is supplied, with the retained error mapping', async () => {
    const captured = fakeDb('captured');
    const result = await guard(captured).run();
    expect(result).toBe(workflow.result);
    expect(workflow.calls[0]!.db).toBe(asDb(captured));
    expect(workflow.calls[0]!.id).toBe('orig-key');
    // Inner descriptor untouched: in the real Workflow writer this is the
    // context-less path that falls back to holding wave3-execute.
    expect(workflow.calls[0]!.context).toBeUndefined();
    expect(workflow.calls[0]!.runCalls).toBe(1);

    const sentinel = Object.assign(new Error('ASSERTION_FAILED'), { status: 409, code: 'ASSERTION_FAILED' });
    workflow.state.fail = sentinel;
    await expect(guard(captured).run()).rejects.toBe(sentinel);
    await expect(guard(captured).withContext({ companyId: 'company-1', db: asDb(captured), key: 'k', now: 1 }).run()).rejects.toBe(sentinel);
  });

  it('honors a companyId supplied only via withContext in the forwarded inner context', async () => {
    const captured = fakeDb('captured');
    await guard(captured).withContext({ companyId: 'other-company' }).run();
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

describe('nativeSupportReadPlan narrowed return shape', () => {
  it('returns values and results only, with no planned statement text', async () => {
    const out = await nativeSupportReadPlan<Record<string, unknown>>(
      'support_rd_exec_ticket_metric', ['label-1'], asDb(fakeDb('readplan')),
    );
    expect(Object.keys(out).sort()).toEqual(['results', 'values']);
    expect(out.values).toEqual(GUARD_VALUES);
    expect(out.results).toEqual([]);
    expect(fetchBodies).toEqual([
      { kind: 'support_rd_exec_ticket_metric', values: ['label-1'], now: expect.any(Number) },
    ]);
  });

  it('keeps nativeSupportGuardPlan returning the retained statement-plus-values shape', async () => {
    const out = await nativeSupportGuardPlan('support_gd_service_team_authority', ['label-1']);
    expect(Object.keys(out).sort()).toEqual(['sql', 'values']);
    expect(out).toEqual({ sql: GUARD_SQL, values: GUARD_VALUES });
  });
});

describe('native plan reply shape check (transport pin)', () => {
  it('rejects a planned statement lacking statement text before any batch runs', async () => {
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: RequestInit) => {
      fetchBodies.push(JSON.parse(String(init.body)));
      return new Response(
        JSON.stringify({ data: { statements: [{ values: GUARD_VALUES }] } }),
        { status: 200, headers: { 'content-type': 'application/json' } },
      );
    }));
    const db = fakeDb('shape-check');
    await expect(
      nativeSupportReadPlan<Record<string, unknown>>('support_rd_exec_ticket_metric', ['label-1'], asDb(db)),
    ).rejects.toMatchObject({ status: 503, code: 'SUPPORT_NATIVE_READ_UNAVAILABLE' });
    expect(workflow.calls).toHaveLength(0);
  });
});

describe('nativeSupportGuardEffect through the Collaboration guard flush', () => {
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

  it('still refuses a real statement prepared on another database and never runs the support guard', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const foreign = fakeDb('foreign');
    const effects = [foreign.prepare('foreign-sql'), guard(captured)] as unknown as SqlStatement[];
    await expect(nativeCollaborationCommit(asDb(caller), actor, 'flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects)).rejects.toThrow('CROSS_DATABASE_TRANSACTION');
    expect(workflow.calls).toHaveLength(0);
  });
});
