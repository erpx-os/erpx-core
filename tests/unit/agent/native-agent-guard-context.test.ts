import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// The Agent read/lock plan transports post through the platform nativeRequest
// (node:http, so the exact Holding Host survives); stub it so no socket opens.
const nativeRequestMock = vi.hoisted(() => ({ request: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest: nativeRequestMock.request }));

// Recording fake for the Workflow assertion writer: captures the db/key the
// Agent guard descriptor plans with and any context forwarded to it, so the
// caller-unit vs creation-default fallback choice is observable without HTTP.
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

import { nativeAgentGuard } from '../../../modules/agent/server/src/adapters/native-agent-read';
import { AGENT_LOCK_PRIVATE_SESSION, nativeAgentLock } from '../../../modules/agent/server/src/adapters/native-agent-lock';
import { nativeCollaborationCommit } from '../../../modules/collaboration/server/src/adapters/native-command-commit';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

// Owner-planned statements returned by the stubbed native transport.
const GUARD_SQL = 'EXISTS(SELECT 1 FROM ai_private_sessions WHERE id=? AND company_id=? AND user_id=? AND assignment_id=?)';
const VALUES = ['session-1', 'company-1', 'user-1', 'assignment-1'];
const LOCK_SQL = 'SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE';

type AssertionContext = { holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number };
type Guard = SqlStatement & { withContext(next: AssertionContext): Guard };

function fakeDb(label: string) {
  const prepared: string[] = [];
  const db = {
    label,
    prepared,
    prepare(sql: string) {
      prepared.push(sql);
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
  nativeAgentGuard('ag_guard_private_session', key, 'private-session', VALUES, asDb(database), companyId) as unknown as Guard;
const actor = { companyId: 'company-1' } as unknown as Parameters<typeof nativeCollaborationCommit>[1];

const transportBodies: Array<{ kind?: string; values?: unknown[] }> = [];
const originalConfig = process.env.ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG;

beforeEach(() => {
  workflow.calls.length = 0;
  workflow.state.fail = null;
  transportBodies.length = 0;
  nativeRequestMock.request.mockReset();
  process.env.ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:3999',
    holdingSlug: 'acme',
    holdingId: 'holding-1',
    origin: 'https://acme.jesadakorn.com',
    timeoutMs: 1_000,
  });
  nativeRequestMock.request.mockImplementation(async (_url: URL, init: { body?: string }) => {
    const body = JSON.parse(String(init.body)) as { kind?: string; values?: unknown[] };
    transportBodies.push(body);
    const statement = body.kind === AGENT_LOCK_PRIVATE_SESSION
      ? { sql: LOCK_SQL, values: body.values ?? [] }
      : { sql: GUARD_SQL, values: body.values ?? [] };
    return new Response(JSON.stringify({ data: { kind: body.kind, statements: [statement] } }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
  if (originalConfig === undefined) delete process.env.ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG;
  else process.env.ERPX_NATIVE_AGENT_OWNER_WRITE_CONFIG = originalConfig;
});

describe('nativeAgentGuard caller context', () => {
  it('forwards withContext({holdingId, companyId, db, key, now}) to the Workflow assertion so it runs on the caller unit', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const result = await guard(captured).withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 }).run();
    expect(result).toBe(workflow.result);
    expect(transportBodies).toEqual([{ kind: 'ag_guard_private_session', values: VALUES }]);
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]).toMatchObject({
      id: 'caller-key',
      step: 'private-session',
      plan: { sql: GUARD_SQL, values: VALUES },
      runCalls: 1,
    });
    expect(workflow.calls[0]!.db).toBe(asDb(caller));
    expect(workflow.calls[0]!.context).toEqual({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 });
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

    workflow.calls.length = 0;
    await guard(captured).withContext({ db: asDb(caller) }).run();
    const defaulted = workflow.calls[0]!.context as AssertionContext;
    expect(defaulted.companyId).toBe('company-1');
    expect(defaulted.key).toBe('orig-key');
    expect(typeof defaulted.now).toBe('number');
  });

  it('keeps the creation-default fallback unchanged when no caller context is supplied, with the retained error mapping', async () => {
    const captured = fakeDb('captured');
    const result = await guard(captured).run();
    expect(result).toBe(workflow.result);
    expect(workflow.calls[0]!.db).toBe(asDb(captured));
    expect(workflow.calls[0]!.id).toBe('orig-key');
    // Agent fallback (organization-style, deliberate deviation from the
    // identity/operations untouched fallback): the captured creation defaults
    // are forwarded as before, so a direct run() stays on the creation unit
    // with its creation company/key instead of the wave3-execute transaction.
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

  it('honors a companyId supplied only via withContext in the forwarded inner context', async () => {
    const captured = fakeDb('captured');
    await guard(captured).withContext({ companyId: 'other-company' }).run();
    const context = workflow.calls[0]!.context as AssertionContext;
    expect(context.companyId).toBe('other-company');
    // db omitted by the caller context: creation default fills it.
    expect(context.db).toBe(asDb(captured));
    expect(workflow.calls[0]!.db).toBe(asDb(captured));
    expect(context.key).toBe('orig-key');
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
    expect(context.key).toBe('orig-key');
  });
});

describe('nativeAgentGuard through the Collaboration guard flush', () => {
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

  it('still refuses a real statement prepared on another database and never runs the agent guard', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const foreign = fakeDb('foreign');
    const effects = [foreign.prepare('foreign-sql'), guard(captured)] as unknown as SqlStatement[];
    await expect(nativeCollaborationCommit(asDb(caller), actor, 'flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects)).rejects.toThrow('CROSS_DATABASE_TRANSACTION');
    expect(workflow.calls).toHaveLength(0);
  });
});

describe('nativeAgentLock caller context', () => {
  it('executes on the withContext db (merged, later override wins) and falls back to the creation db', async () => {
    const captured = fakeDb('captured');
    const first = fakeDb('first');
    const second = fakeDb('second');
    const lock = nativeAgentLock(AGENT_LOCK_PRIVATE_SESSION, ['session-1'], asDb(captured)) as unknown as Guard;
    await lock.withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(first), key: 'k', now: 1 }).withContext({ db: asDb(second) }).run();
    expect(second.prepared).toEqual([LOCK_SQL]);
    expect(first.prepared).toEqual([]);
    expect(captured.prepared).toEqual([]);
    expect(transportBodies).toEqual([{ kind: AGENT_LOCK_PRIVATE_SESSION, values: ['session-1'] }]);

    await nativeAgentLock(AGENT_LOCK_PRIVATE_SESSION, ['session-1'], asDb(captured)).run();
    expect(captured.prepared).toEqual([LOCK_SQL]);
    expect(second.prepared).toEqual([LOCK_SQL]);
  });
});
