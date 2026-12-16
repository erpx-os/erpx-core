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

import { nativeOrgGuard } from '../../../modules/organization/server/src/adapters/native-organization-owner-write';
import { nativeCollaborationCommit } from '../../../modules/collaboration/server/src/adapters/native-command-commit';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

// Owner-planned guard statement returned by the stubbed native transport.
const GUARD_SQL = "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=? AND status='active')";
const GUARD_VALUES = ['branch-1', 'company-1'];
const KIND = 'org_guard_branch_active';
const VALUES = ['branch-1', 'company-1'];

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
