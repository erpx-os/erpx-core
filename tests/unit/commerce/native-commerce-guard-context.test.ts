import { createServer, type Server } from 'node:http';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// Recording fake for the Workflow assertion writer: captures the db/key the
// Commerce guard descriptor plans with and any context forwarded to it, so the
// caller-unit vs untouched-fallback choice is observable without the workflow
// transport. The Commerce plan transport itself is exercised against a real
// local HTTP server below (it speaks node:http, not fetch).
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
vi.mock('../../../modules/commerce/server/src/adapters/native-owner-write', () => ({
  nativeCommerceCommand: async () => ({}),
}));

import { nativeCommerceGuard, nativeCommerceWriteStatement } from '../../../modules/commerce/server/src/adapters/native-commerce-read';
import { nativeCollaborationCommit } from '../../../modules/collaboration/server/src/adapters/native-command-commit';
import { nativeCommerceCommandCommit } from '../../../modules/commerce/server/src/adapters/native-commerce-commit';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

// Owner-planned statements returned by the stubbed native transport.
const GUARD_SQL = "EXISTS(SELECT 1 FROM commerce_products WHERE id=? AND version=? AND status='active')";
const GUARD_VALUES = ['product-1', 3];
const WRITE_SQL = "UPDATE commerce_products SET status='active' WHERE id=?";
const WRITE_VALUES = ['product-1'];
const VALUES = ['product-1', 3];
const WRITE_KIND = 'commerce_write_product_active';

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
const guard = (database: ReturnType<typeof fakeDb>, key = 'orig-key') =>
  nativeCommerceGuard(asDb(database), key, 'product-active-version', 'commerce_rd_guard_product_active_version', VALUES) as unknown as Guard;
const actor = { companyId: 'company-1' } as unknown as Parameters<typeof nativeCollaborationCommit>[1];

const bodies: unknown[] = [];
let server: Server | undefined;
const originalConfig = process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG;

async function listen(): Promise<string> {
  server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on('data', chunk => chunks.push(Buffer.from(chunk)));
    req.on('end', () => {
      const body = JSON.parse(Buffer.concat(chunks).toString('utf8')) as { kind?: string };
      bodies.push(body);
      const statement = body.kind === WRITE_KIND
        ? { sql: WRITE_SQL, values: WRITE_VALUES }
        : { sql: GUARD_SQL, values: GUARD_VALUES };
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ data: { statements: [statement] } }));
    });
  });
  await new Promise<void>(resolve => server!.listen(0, '127.0.0.1', resolve));
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('no listener');
  return `http://127.0.0.1:${address.port}`;
}

beforeEach(async () => {
  workflow.calls.length = 0;
  workflow.state.fail = null;
  bodies.length = 0;
  const base = await listen();
  process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = JSON.stringify({
    privateBaseUrl: base,
    host: 'acme.example.com',
    holdingSlug: 'acme',
    origin: 'https://acme.example.com',
    timeoutMs: 1_000,
  });
});
afterEach(async () => {
  await new Promise<void>(resolve => { server?.close(() => resolve()); });
  server = undefined;
  if (originalConfig === undefined) delete process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG;
  else process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = originalConfig;
});

describe('nativeCommerceGuard caller context', () => {
  it('forwards withContext({holdingId, companyId, db, key, now}) to the Workflow assertion so it runs on the caller unit', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const result = await guard(captured).withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 }).run();
    expect(result).toBe(workflow.result);
    expect(bodies).toEqual([{ kind: 'commerce_rd_guard_product_active_version', values: VALUES }]);
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]).toMatchObject({
      id: 'caller-key',
      step: 'product-active-version',
      plan: { sql: GUARD_SQL, values: GUARD_VALUES },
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

describe('nativeCommerceGuard through the Collaboration guard flush', () => {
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

  it('still refuses a real statement prepared on another database and never runs the commerce guard', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const foreign = fakeDb('foreign');
    const effects = [foreign.prepare('foreign-sql'), guard(captured)] as unknown as SqlStatement[];
    await expect(nativeCollaborationCommit(asDb(caller), actor, 'flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects)).rejects.toThrow('CROSS_DATABASE_TRANSACTION');
    expect(workflow.calls).toHaveLength(0);
  });
});

type MarkerContext = { companyId?: string; userId?: string; assignmentId?: string; db?: SqlDatabase; key?: string; now?: number };
function marker(label: string, guardOnly = false) {
  let context: MarkerContext | undefined;
  const descriptor = {
    ...(guardOnly ? { __nativeGuard: true as const } : { __nativeWrite: true as const }),
    kind: label,
    values: [] as unknown[],
    get context() { return context; },
    withContext(next: MarkerContext) { context = next; return descriptor; },
    bind() { return descriptor; },
    async run() { return workflow.result; },
    async first() { await descriptor.run(); return null; },
    async all() { return descriptor.run(); },
    async raw() { return [] as unknown[]; },
  };
  return descriptor;
}
const commerceActor = { companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', role: 'admin', authority: {}, branchId: null, departmentId: null } as unknown as Parameters<typeof nativeCommerceCommandCommit>[1];
const companyOnlyActor = { companyId: 'company-1', role: 'admin', authority: {}, branchId: null, departmentId: null } as unknown as Parameters<typeof nativeCommerceCommandCommit>[1];

describe('nativeCommerceCommandCommit actor context', () => {
  it('injects the full actor and key into marked write and guard descriptors', async () => {
    const caller = fakeDb('caller');
    const write = marker('commerce-write');
    const guardMarker = marker('commerce-guard', true);
    await nativeCommerceCommandCommit(asDb(caller), commerceActor, 'commerce-flush-key-1', 'commerce.guard.flush', {}, 'record-1', 1, {}, [write, guardMarker] as unknown as SqlStatement[]);
    for (const item of [write, guardMarker]) {
      expect(item.context).toMatchObject({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', key: 'commerce-flush-key-1' });
      expect(item.context?.db).toBe(asDb(caller));
      expect(typeof item.context?.now).toBe('number');
    }
  });

  it('forwards no fabricated actor fields for a company-only actor', async () => {
    const caller = fakeDb('caller');
    const write = marker('commerce-write');
    await nativeCommerceCommandCommit(asDb(caller), companyOnlyActor, 'commerce-flush-key-1', 'commerce.guard.flush', {}, 'record-1', 1, {}, [write] as unknown as SqlStatement[]);
    expect(write.context?.companyId).toBe('company-1');
    expect(write.context?.db).toBe(asDb(caller));
    expect(write.context?.key).toBe('commerce-flush-key-1');
    expect(write.context?.userId).toBeUndefined();
    expect(write.context?.assignmentId).toBeUndefined();
  });
});

describe('nativeCommerceWriteStatement caller context', () => {
  it('executes on the withContext db (merged, later override wins) and falls back to the creation db', async () => {
    const captured = fakeDb('captured');
    const first = fakeDb('first');
    const second = fakeDb('second');
    const statement = nativeCommerceWriteStatement(asDb(captured), WRITE_KIND, WRITE_VALUES) as unknown as Guard;
    await statement.withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(first), now: 1 }).withContext({ db: asDb(second) }).run();
    expect(second.prepared).toEqual([WRITE_SQL]);
    expect(first.prepared).toEqual([]);
    expect(captured.prepared).toEqual([]);

    await nativeCommerceWriteStatement(asDb(captured), WRITE_KIND, WRITE_VALUES).run();
    expect(captured.prepared).toEqual([WRITE_SQL]);
  });
});
