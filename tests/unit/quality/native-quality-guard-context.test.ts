import { createServer, type Server } from 'node:http';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// Recording fake for the Workflow assertion writer: captures the db/key the
// Quality guard descriptor plans with and any context forwarded to it, so the
// caller-unit vs untouched-fallback choice is observable without HTTP. The
// Quality plan transport itself is exercised against a real local HTTP server
// below (it speaks node:http, not fetch).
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

import {
  nativeQualityGuardAssertion,
  nativeQualityWriteStatement,
} from '../../../modules/quality/server/src/adapters/native-quality-read';
import { nativeCollaborationCommit } from '../../../modules/collaboration/server/src/adapters/native-command-commit';
import { receiptQualityHoldSteps } from '../../../modules/quality/server/src/adapters/quality';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

// Owner-planned statements returned by the stubbed native transport.
const GUARD_SQL = "EXISTS(SELECT 1 FROM quality_specifications WHERE id=? AND company_id=? AND version=? AND status='approved')";
const VALUES = ['spec-1', 'company-1', '3'];
const WRITE_KIND = 'quality_write_spec_version_step';
const WRITE_SQL = 'UPDATE quality_specifications SET version=version+1 WHERE id=? AND company_id=? AND version=?';
const WRITE_VALUES = ['spec-1', 'company-1', '3'];

type AssertionContext = { holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number };
type Guard = SqlStatement & { withContext(next: AssertionContext): Guard };

function fakeDb(label: string, row: unknown = null) {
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
        async first() { return row; },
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
  nativeQualityGuardAssertion(asDb(database), key, 'attachment-owner-0', 'quality_rd_attach_spec_cas', VALUES) as unknown as Guard;
const actor = { companyId: 'company-1' } as unknown as Parameters<typeof nativeCollaborationCommit>[1];

const bodies: unknown[] = [];
let server: Server | undefined;
const originalConfig = process.env.ERPX_NATIVE_QUALITY_CONFIG;

async function listen(): Promise<string> {
  server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on('data', chunk => chunks.push(Buffer.from(chunk)));
    req.on('end', () => {
      const body = JSON.parse(Buffer.concat(chunks).toString('utf8')) as { kind?: string; values?: unknown[] };
      bodies.push(body);
      const statement = body.kind === WRITE_KIND
        ? { sql: WRITE_SQL, values: WRITE_VALUES }
        : body.kind?.startsWith('quality_rd_customer_return_')
          ? { sql: (body.values ?? []).map(() => '?').join(','), values: body.values ?? [] }
          : { sql: GUARD_SQL, values: VALUES };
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
  process.env.ERPX_NATIVE_QUALITY_CONFIG = JSON.stringify({
    privateBaseUrl: base,
    timeoutMs: 1_000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
  });
});
afterEach(async () => {
  await new Promise<void>(resolve => { server?.close(() => resolve()); });
  server = undefined;
  if (originalConfig === undefined) delete process.env.ERPX_NATIVE_QUALITY_CONFIG;
  else process.env.ERPX_NATIVE_QUALITY_CONFIG = originalConfig;
});

describe('nativeQualityGuardAssertion caller context', () => {
  it('forwards withContext({holdingId, companyId, db, key, now}) to the Workflow assertion so it runs on the caller unit', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const result = await guard(captured).withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 }).run();
    expect(result).toBe(workflow.result);
    expect(bodies).toEqual([{ kind: 'quality_rd_attach_spec_cas', values: VALUES }]);
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]).toMatchObject({
      id: 'caller-key',
      step: 'attachment-owner-0',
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

describe('nativeQualityGuardAssertion through the Collaboration guard flush', () => {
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

  it('still refuses a real statement prepared on another database and never runs the quality guard', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const foreign = fakeDb('foreign');
    const effects = [foreign.prepare('foreign-sql'), guard(captured)] as unknown as SqlStatement[];
    await expect(nativeCollaborationCommit(asDb(caller), actor, 'flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects)).rejects.toThrow('CROSS_DATABASE_TRANSACTION');
    expect(workflow.calls).toHaveLength(0);
  });
});

describe('nativeQualityWriteStatement caller context', () => {
  it('executes on the withContext db (merged, later override wins) and falls back to the creation db', async () => {
    const captured = fakeDb('captured');
    const first = fakeDb('first');
    const second = fakeDb('second');
    const statement = nativeQualityWriteStatement(asDb(captured), WRITE_KIND, WRITE_VALUES) as unknown as Guard;
    await statement.withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(first), now: 1 }).withContext({ db: asDb(second) }).run();
    expect(second.prepared).toEqual([WRITE_SQL]);
    expect(first.prepared).toEqual([]);
    expect(captured.prepared).toEqual([]);

    await nativeQualityWriteStatement(asDb(captured), WRITE_KIND, WRITE_VALUES).run();
    expect(captured.prepared).toEqual([WRITE_SQL]);
  });
});

describe('customer-return receipt hold descriptors', () => {
  const holdActor = { companyId: 'company-1', userId: 'user-1', holdingId: 'h001' } as unknown as Parameters<typeof receiptQualityHoldSteps>[1];
  const holdInput = {
    id: 'hold-1', key: 'key-1', branchId: 'branch-1', warehouseId: 'wh-1', productId: 'product-1',
    lotId: 'lot-1', quantityMilli: 250, reason: 'damaged', dueDate: '2027-01-01',
    sourceId: 'source-1', sourceType: 'customer_return',
  } as unknown as Parameters<typeof receiptQualityHoldSteps>[2];
  const placeholders = (count: number) => Array.from({ length: count }, () => '?').join(',');

  it('reads the active-spec witness on the caller db during preparation, then runs guard, hold and notification in order', async () => {
    const db = fakeDb('caller', { id: 'spec-1', version: 3 });
    const steps = await receiptQualityHoldSteps(asDb(db), holdActor, holdInput);
    expect(bodies).toEqual([
      { kind: 'quality_rd_customer_return_active_spec', values: ['company-1', 'product-1'] },
    ]);
    expect(steps).toHaveLength(3);
    for (const step of steps) await step.run();
    expect(bodies.slice(1)).toEqual([
      { kind: 'quality_rd_customer_return_hold_spec_guard', values: ['key-1', 'quality-spec', 'spec-1', 3] },
      {
        kind: 'quality_rd_customer_return_hold_insert',
        values: ['hold-1', 'company-1', 'branch-1', 'wh-1', 'product-1', 'damaged', '2027-01-01', 'user-1', expect.any(Number), expect.any(Number), 'lot-1', 250, 'customer_return', 'source-1', 'spec-1', 3],
      },
      { kind: 'quality_rd_customer_return_hold_notification', values: ['key-1', 'hold-1'] },
    ]);
    const holdValues = (bodies[2] as { values: unknown[] }).values;
    expect(holdValues[8]).toBe(holdValues[9]);
    expect(db.prepared).toEqual([placeholders(2), placeholders(4), placeholders(16), placeholders(2)]);
  });

  it('emits only hold and notification with null spec binds when no active spec witness exists', async () => {
    const db = fakeDb('caller');
    const input = { ...(holdInput as unknown as Record<string, unknown>), lotId: undefined } as unknown as Parameters<typeof receiptQualityHoldSteps>[2];
    const steps = await receiptQualityHoldSteps(asDb(db), holdActor, input);
    expect(steps).toHaveLength(2);
    for (const step of steps) await step.run();
    expect(bodies.map((body) => (body as { kind: string }).kind)).toEqual([
      'quality_rd_customer_return_active_spec',
      'quality_rd_customer_return_hold_insert',
      'quality_rd_customer_return_hold_notification',
    ]);
    const holdValues = (bodies[1] as { values: unknown[] }).values;
    expect(holdValues).toHaveLength(16);
    expect(holdValues[10]).toBeNull();
    expect(holdValues[14]).toBeNull();
    expect(holdValues[15]).toBeNull();
  });

  it('rejects empty id or non-positive quantity before any witness read', async () => {
    const db = fakeDb('caller', { id: 'spec-1', version: 3 });
    const emptyId = { ...(holdInput as unknown as Record<string, unknown>), id: '' } as unknown as Parameters<typeof receiptQualityHoldSteps>[2];
    await expect(receiptQualityHoldSteps(asDb(db), holdActor, emptyId)).rejects.toMatchObject({ code: 'CUSTOMER_RETURN_HOLD_INVALID', status: 400 });
    const zeroQuantity = { ...(holdInput as unknown as Record<string, unknown>), quantityMilli: 0 } as unknown as Parameters<typeof receiptQualityHoldSteps>[2];
    await expect(receiptQualityHoldSteps(asDb(db), holdActor, zeroQuantity)).rejects.toMatchObject({ code: 'CUSTOMER_RETURN_HOLD_INVALID', status: 400 });
    expect(bodies).toEqual([]);
    expect(db.prepared).toEqual([]);
  });

  it('forwards a flush withContext db to the deferred hold write', async () => {
    const captured = fakeDb('captured', { id: 'spec-1', version: 3 });
    const caller = fakeDb('caller');
    const steps = await receiptQualityHoldSteps(asDb(captured), holdActor, holdInput);
    captured.prepared.length = 0;
    await (steps[1] as unknown as Guard).withContext({ companyId: 'company-1', db: asDb(caller), key: 'key-1', now: 12345 }).run();
    expect(caller.prepared).toEqual([placeholders(16)]);
    expect(captured.prepared).toEqual([]);
    expect(bodies.at(-1)).toMatchObject({ kind: 'quality_rd_customer_return_hold_insert' });
  });
});
