import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// Recording fake for the Workflow assertion writer: captures the db/key the
// Collaboration guard descriptor plans with and any context forwarded to it,
// so the caller-unit vs untouched-fallback choice is observable without HTTP.
// The owner plan transport itself is exercised via a stubbed fetch below.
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

import { nativeCollaborationGuard } from '../../../modules/collaboration/server/src/adapters/native-owner-read';
import { nativeSystemNotificationPlan } from '../../../modules/collaboration/server/src/adapters/native-system-notification';
import { financeSalesDefaults } from '../../../modules/collaboration/server/src/adapters/native-finance-sales-defaults';
import { nativeCollaborationCommit } from '../../../modules/collaboration/server/src/adapters/native-command-commit';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

// Owner-planned guard statement returned by the stubbed native transport.
const GUARD_SQL = 'EXISTS(SELECT 1 FROM social_post_drafts WHERE id=? AND user_id=? AND version=?)';
const VALUES = ['draft-1', 'user-1', 3];
const KIND = 'social_home_draft_version_guard';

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
  nativeCollaborationGuard(asDb(database), 'system', KIND, key, 'draft-version', VALUES) as unknown as Guard;
const actor = { companyId: 'company-1' } as unknown as Parameters<typeof nativeCollaborationCommit>[1];

const urls: string[] = [];
const bodies: Array<Record<string, unknown>> = [];
const sentHeaders: Array<Record<string, string>> = [];
const originalConfig = process.env.ERPX_NATIVE_COLLABORATION_CONFIG;

beforeEach(() => {
  workflow.calls.length = 0;
  workflow.state.fail = null;
  urls.length = 0;
  bodies.length = 0;
  sentHeaders.length = 0;
  process.env.ERPX_NATIVE_COLLABORATION_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44996',
    timeoutMs: 1_000,
  });
  vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
    urls.push(String(url));
    sentHeaders.push(Object.fromEntries(new Headers(init.headers).entries()));
    bodies.push(JSON.parse(String(init.body)) as Record<string, unknown>);
    return new Response(JSON.stringify({ data: { sql: GUARD_SQL, values: VALUES } }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  }));
});
afterEach(() => {
  vi.unstubAllGlobals();
  if (originalConfig === undefined) delete process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
  else process.env.ERPX_NATIVE_COLLABORATION_CONFIG = originalConfig;
});

describe('nativeCollaborationGuard caller context', () => {
  it('forwards withContext({holdingId, companyId, db, key, now}) to the Workflow assertion so it runs on the caller unit', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const result = await guard(captured).withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 }).run();
    expect(result).toBe(workflow.result);
    expect(urls).toEqual(['http://127.0.0.1:44996/api/v1/companies/company-1/collaboration/notification-statement']);
    expect(bodies[0]).toMatchObject({ kind: KIND, valuesJson: JSON.stringify(VALUES) });
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]).toMatchObject({
      id: 'caller-key',
      step: 'draft-version',
      plan: { sql: GUARD_SQL, values: VALUES },
      runCalls: 1,
    });
    expect(workflow.calls[0]!.db).toBe(asDb(caller));
    expect(workflow.calls[0]!.context).toEqual({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 });
  });

  it('defaults key/now from creation when a flush context omits them (commerce-style {companyId, db, now})', async () => {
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
    // No caller context: planning falls back to the creation companyId.
    expect(urls).toEqual(['http://127.0.0.1:44996/api/v1/companies/system/collaboration/notification-statement']);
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

  it('honors a companyId supplied only via withContext for both planning and the forwarded inner context', async () => {
    const captured = fakeDb('captured');
    await guard(captured).withContext({ companyId: 'other-company' }).run();
    expect(urls).toEqual(['http://127.0.0.1:44996/api/v1/companies/other-company/collaboration/notification-statement']);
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

describe('nativeCollaborationGuard through the Collaboration guard flush', () => {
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

  it('still refuses a real statement prepared on another database and never runs the collaboration guard', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const foreign = fakeDb('foreign');
    const effects = [foreign.prepare('foreign-sql'), guard(captured)] as unknown as SqlStatement[];
    await expect(nativeCollaborationCommit(asDb(caller), actor, 'flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects)).rejects.toThrow('CROSS_DATABASE_TRANSACTION');
    expect(workflow.calls).toHaveLength(0);
  });
});

describe('nativeSystemNotificationPlan actor header', () => {
  const input = { userId: 'user-1', recordType: 'task', recordId: 'record-1', recordVersion: 1, message: 'hello', kind: 'explicit' };

  it('forwards a supplied userId as the context user header', async () => {
    await nativeSystemNotificationPlan('company-1', input, 'key-1', 42);
    expect(sentHeaders[0]).toMatchObject({
      'content-type': 'application/json',
      'idempotency-key': 'key-1',
      'x-erpx-context-company': 'company-1',
      'x-erpx-context-user': 'user-1',
    });
    expect(bodies[0]).toMatchObject({ companyId: 'company-1', userId: 'user-1', kind: 'explicit', idempotencyKey: 'key-1', now: 42 });
  });

  it('omits the context user header when no userId is supplied', async () => {
    await nativeSystemNotificationPlan('company-1', { ...input, userId: '' }, '', 0);
    expect(sentHeaders[0]).not.toHaveProperty('x-erpx-context-user');
  });
});

describe('financeSalesDefaults actor forwarding', () => {
  it('forwards the seeded userId to the context user header for create, supersede and decide', async () => {
    const defaults = financeSalesDefaults(asDb(fakeDb('sales-defaults')), 'company-1');
    await defaults.create({ id: 'sales-defaults-key-1', companyId: 'company-1', chartId: 'chart-1', currency: 'THB', receivableAccountId: 'recv-1', revenueAccountId: 'rev-1', taxAccountId: null, reason: 'seed', userId: 'user-9', now: 7 });
    await defaults.supersede({ now: 8, companyId: 'company-1', currency: 'THB', userId: 'user-9' });
    await defaults.decide({ status: 'approved', userId: 'user-9', reason: 'ok', now: 9, id: 'sales-defaults-key-1' });
    expect(sentHeaders.map((headers) => headers['x-erpx-context-user'])).toEqual(['user-9', 'user-9', 'user-9']);
    expect(bodies.map((body) => body['userId'])).toEqual(['user-9', 'user-9', 'user-9']);
    expect(bodies.map((body) => body['kind'])).toEqual(['finance_sales_defaults_create', 'finance_sales_defaults_supersede', 'finance_sales_defaults_decide']);
    expect(bodies[0]).toMatchObject({ idempotencyKey: 'sales-defaults-key-1', companyId: 'company-1' });
  });
});
