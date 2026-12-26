import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// Recording fake for the Workflow assertion writer: captures the db/key the
// Manufacturing guard descriptor plans with and any context forwarded to it,
// so the caller-unit vs untouched-fallback choice is observable without HTTP.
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
  manufacturingLockStatement,
  nativeManufacturingGuard,
  nativeManufacturingLock,
  nativeManufacturingLockEffect,
  planLockEffects,
} from '../../../modules/manufacturing/server/src/adapters/native-manufacturing-read';
import { OperationalAttachmentManufacturingFacts } from '../../../modules/manufacturing/server/src/adapters/attachments-operational-facts';
import { attachmentServiceManufacturingFacts } from '../../../modules/manufacturing/server/src/adapters/attachments-service-facts';
import { nativeCollaborationCommit } from '../../../modules/collaboration/server/src/adapters/native-command-commit';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

// Owner-planned guard statement returned by the stubbed native transport.
const GUARD_SQL = "EXISTS(SELECT 1 FROM manufacturing_specifications WHERE id=? AND company_id=? AND version=? AND status='approved')";
const GUARD_VALUES = ['spec-1', 'company-1', '3'];
const SCOPE = { id: 'spec-1', companyId: 'company-1', version: 3 };
// Exact owner-planned lock SQL from the Rust LOCKS registry (stub returns it verbatim).
const LOCK_SQL = 'SELECT id FROM manufacturing_orders WHERE id=? FOR UPDATE';

type AssertionContext = { holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number };
type Guard = SqlStatement & { withContext(next: AssertionContext): Guard };

function fakeDb(label: string) {
  const prepared: string[] = [];
  const batched: string[] = [];
  const db = {
    label,
    prepared,
    batched,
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
      for (const s of statements) batched.push(s.sql as string);
      return statements.map(() => workflow.result);
    },
  };
  return db;
}

const asDb = (db: ReturnType<typeof fakeDb>) => db as unknown as SqlDatabase;
const guard = (database: ReturnType<typeof fakeDb>, key = 'orig-key') =>
  nativeManufacturingGuard(asDb(database), key, 'approved-specification', 'guard-approved-specification', SCOPE) as unknown as Guard;
const actor = { companyId: 'company-1' } as unknown as Parameters<typeof nativeCollaborationCommit>[1];

const bodies: unknown[] = [];
const originalConfig = process.env.ERPX_NATIVE_MANUFACTURING_READ_CONFIG;
const originalFallback = process.env.ERPX_NATIVE_MANUFACTURING_CONFIG;

beforeEach(() => {
  workflow.calls.length = 0;
  workflow.state.fail = null;
  bodies.length = 0;
  process.env.ERPX_NATIVE_MANUFACTURING_READ_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44994',
    timeoutMs: 1_000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
  });
  vi.stubGlobal('fetch', vi.fn(async (url: URL, init: RequestInit) => {
    const body = JSON.parse(String(init.body)) as { kind?: string; values?: unknown[] };
    bodies.push(body);
    const writeSql: Record<string, string> = {
      manufacturing_write_specification_version_step: 'UPDATE manufacturing_specifications SET version=version+1,updated_at=? WHERE id=? AND version=?',
      manufacturing_write_order_version_step: 'UPDATE manufacturing_orders SET version=version+1,updated_at=? WHERE id=? AND version=?',
    };
    const value = String(url).endsWith('/manufacturing/lock-plan')
      ? { data: { statements: [{ sql: LOCK_SQL, values: ['order-1'] }] } }
      : String(url).endsWith('/manufacturing/write-plan')
        ? { data: { statements: [{ sql: writeSql[body.kind ?? ''] ?? '', values: body.values ?? [] }] } }
        : { data: { kind: 'guard-approved-specification', caller: 'planning.scenarios', statement: { sql: GUARD_SQL, values: GUARD_VALUES } } };
    return new Response(JSON.stringify(value), { status: 200, headers: { 'content-type': 'application/json' } });
  }));
});
afterEach(() => {
  vi.unstubAllGlobals();
  if (originalConfig === undefined) delete process.env.ERPX_NATIVE_MANUFACTURING_READ_CONFIG;
  else process.env.ERPX_NATIVE_MANUFACTURING_READ_CONFIG = originalConfig;
  if (originalFallback === undefined) delete process.env.ERPX_NATIVE_MANUFACTURING_CONFIG;
  else process.env.ERPX_NATIVE_MANUFACTURING_CONFIG = originalFallback;
});

describe('nativeManufacturingGuard caller context', () => {
  it('forwards withContext({holdingId, companyId, db, key, now}) to the Workflow assertion so it runs on the caller unit', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const result = await guard(captured).withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 }).run();
    expect(result).toBe(workflow.result);
    expect(bodies).toEqual([{ kind: 'guard-approved-specification', scope: SCOPE }]);
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]).toMatchObject({
      id: 'caller-key',
      step: 'approved-specification',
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

// Through-guard equivalents of the former direct nativeManufacturingGuardPlan
// pins (bogus kind, non-guard response, 24576 cap, oversized scope): the guard
// descriptor defers to the same owner planning at run(), so each case keeps
// the exact error code and adds the fail-closed witnesses (no fetch recorded
// in bodies, no Workflow assertion planned).
describe('nativeManufacturingGuard plan negatives', () => {
  const runGuard = (database: ReturnType<typeof fakeDb>, kind: string, scope: Parameters<typeof nativeManufacturingGuard>[4]) =>
    (nativeManufacturingGuard(asDb(database), 'neg-key', 'neg-step', kind, scope) as unknown as Guard).run();

  it('rejects a bogus guard kind before any fetch', async () => {
    const db = fakeDb('bogus');
    await expect(runGuard(db, 'bogus.guard', SCOPE))
      .rejects.toMatchObject({ code: 'MANUFACTURING_GUARD_PLAN_INVALID' });
    expect(bodies).toEqual([]);
    expect(workflow.calls).toHaveLength(0);
  });

  it('rejects a non-guard read-kind owner response as unavailable', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({
      data: {
        kind: 'specifications',
        caller: 'manufacturing.workspace',
        statement: { sql: 'SELECT o.* FROM manufacturing_orders o WHERE o.company_id=?', values: ['company-1'] },
      },
    }), { status: 200, headers: { 'content-type': 'application/json' } })));
    const db = fakeDb('non-guard');
    await expect(runGuard(db, 'guard-approved-specification', SCOPE))
      .rejects.toMatchObject({ code: 'MANUFACTURING_NATIVE_READ_UNAVAILABLE' });
    expect(workflow.calls).toHaveLength(0);
  });

  it('admits the 22578-char attachment guard within the 24576 cap and rejects beyond it', async () => {
    let largeGuardSql = `EXISTS(SELECT 1 FROM t WHERE ${Array.from({ length: 24 }, () => 'a=?').join(' AND ')}`;
    while (largeGuardSql.length < 22578) largeGuardSql += ' AND TRUE';
    largeGuardSql += ')';
    const largeValues = Array.from({ length: 24 }, () => 'v');
    const respond = (sql: string) => vi.fn(async () => new Response(JSON.stringify({
      data: { kind: 'guard-attachment-purchase-source', caller: 'files.attachments|manufacturing.files', statement: { sql, values: largeValues } },
    }), { status: 200, headers: { 'content-type': 'application/json' } }));
    vi.stubGlobal('fetch', respond(largeGuardSql));
    const db = fakeDb('large');
    await runGuard(db, 'guard-attachment-purchase-source', { witness: 'w', modulesJson: '[]' });
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]!.plan.sql).toBe(largeGuardSql);
    expect(workflow.calls[0]!.plan.sql.length).toBeGreaterThan(16 * 1024);

    vi.stubGlobal('fetch', respond(`${largeGuardSql.slice(0, -1)}${' '.repeat(3000)})`));
    await expect(runGuard(db, 'guard-attachment-purchase-source', { witness: 'w', modulesJson: '[]' }))
      .rejects.toMatchObject({ code: 'MANUFACTURING_NATIVE_READ_UNAVAILABLE' });
    expect(workflow.calls).toHaveLength(1);
  });

  it('rejects an oversized witness scope before any fetch', async () => {
    const db = fakeDb('wide');
    await expect(runGuard(db, 'guard-attachment-purchase-source', { witness: 'w'.repeat(16385), modulesJson: '[]' }))
      .rejects.toMatchObject({ code: 'MANUFACTURING_GUARD_PLAN_INVALID' });
    expect(bodies).toEqual([]);
    expect(workflow.calls).toHaveLength(0);
  });
});

describe('nativeManufacturingGuard through the Collaboration guard flush', () => {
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

  it('still refuses a real statement prepared on another database and never runs the manufacturing guard', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const foreign = fakeDb('foreign');
    const effects = [foreign.prepare('foreign-sql'), guard(captured)] as unknown as SqlStatement[];
    await expect(nativeCollaborationCommit(asDb(caller), actor, 'flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects)).rejects.toThrow('CROSS_DATABASE_TRANSACTION');
    expect(workflow.calls).toHaveLength(0);
  });
});

describe('nativeManufacturingLockEffect caller context', () => {
  it('plans and batches on the withContext db (merged, later override wins) and falls back to the creation db', async () => {
    const captured = fakeDb('captured');
    const first = fakeDb('first');
    const second = fakeDb('second');
    const effect = nativeManufacturingLockEffect('manufacturing_lock_order', ['order-1'], asDb(captured)) as unknown as Guard;
    await effect.withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(first), now: 1 }).withContext({ db: asDb(second) }).run();
    expect(second.batched).toEqual([LOCK_SQL]);
    expect(first.batched).toEqual([]);
    expect(captured.batched).toEqual([]);

    await nativeManufacturingLockEffect('manufacturing_lock_order', ['order-1'], asDb(captured)).run();
    expect(captured.batched).toEqual([LOCK_SQL]);
  });
});

describe('manufacturingLockStatement lazy owner planning', () => {
  it('holds no SQL until planned, then batches the owner statement in order', async () => {
    const db = fakeDb('locks');
    const descriptor = manufacturingLockStatement('manufacturing_lock_order', ['order-1'], asDb(db));
    expect(db.prepared).toEqual([]);
    expect(bodies).toEqual([]);
    const resolved = await planLockEffects([asDb(db).prepare('LOCK TABLE pragma'), descriptor]);
    await asDb(db).batch(resolved);
    expect(db.batched).toEqual(['LOCK TABLE pragma', LOCK_SQL]);
    expect(bodies).toEqual([{ kind: 'manufacturing_lock_order', values: ['order-1'] }]);
  });

  it('rejects unknown kinds and arity mismatches synchronously', () => {
    const db = fakeDb('locks');
    expect(() => manufacturingLockStatement('manufacturing_lock_bogus', [], asDb(db))).toThrow(/unavailable/);
    expect(() => manufacturingLockStatement('manufacturing_lock_order', [], asDb(db))).toThrow(/unavailable/);
    expect(() => manufacturingLockStatement('manufacturing_lock_sources', ['x'], asDb(db))).toThrow(/unavailable/);
    expect(db.prepared).toEqual([]);
  });

  it('fails closed when the owner plans a non-lock statement', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response(
      JSON.stringify({ data: { statements: [{ sql: 'DELETE FROM manufacturing_orders', values: [] }] } }),
      { status: 200, headers: { 'content-type': 'application/json' } },
    )));
    await expect(nativeManufacturingLock('manufacturing_lock_sources', [], asDb(fakeDb('locks')))).rejects.toThrow(/unavailable/);
  });
});

// Round 20: the single-use operational/service fact helpers are inlined into
// their fact factories; the version guard/step then call the native RD guard
// and caller-unit write plans directly, byte-identical for the sole supported
// target and null (no plan) for every other target type.
describe('manufacturing attachment facts version guard/step (inlined helpers)', () => {
  it('operational facts guard only manufacturing_spec and step it through the native write plan', async () => {
    const db = fakeDb('facts');
    const facts = OperationalAttachmentManufacturingFacts(asDb(db));
    expect(facts.versionGuard('cmd-1', 'production_run', 'spec-1', 'company-1', 3, 0)).toBeNull();
    expect(facts.versionStep('production_run', 'spec-1', 3, 100)).toBeNull();
    expect(db.prepared).toEqual([]);
    const guardStatement = facts.versionGuard('cmd-1', 'manufacturing_spec', 'spec-1', 'company-1', 3, 0) as unknown as Guard;
    await guardStatement.run();
    expect(bodies).toEqual([{
      kind: 'guard-attachment-specification-version',
      scope: { id: 'spec-1', companyId: 'company-1', version: 3 },
    }]);
    expect(workflow.calls[0]).toMatchObject({ id: 'cmd-1', step: 'attachment-owner-0' });
    // versionStep is the lazy native write plan: nothing is planned or
    // prepared until the descriptor runs on the caller unit.
    const step = facts.versionStep('manufacturing_spec', 'spec-1', 3, 100) as unknown as Guard;
    expect(step).not.toBeNull();
    expect(db.prepared).toEqual([]);
    await step.run();
    expect(bodies[1]).toEqual({
      kind: 'manufacturing_write_specification_version_step',
      values: [100, 'spec-1', 3],
    });
    expect(db.prepared).toEqual(['UPDATE manufacturing_specifications SET version=version+1,updated_at=? WHERE id=? AND version=?']);
  });

  it('service facts guard only production_run and step it through the native write plan', async () => {
    const db = fakeDb('service-facts');
    const facts = attachmentServiceManufacturingFacts(asDb(db));
    const serviceActor = { companyId: 'company-1' } as unknown as WorkContext;
    expect(facts.versionGuard('cmd-1', 'manufacturing_spec', 'order-1', serviceActor, 2, 0)).toBeNull();
    expect(facts.versionStep('manufacturing_spec', 'order-1', 2, 100)).toBeNull();
    expect(db.prepared).toEqual([]);
    const guardStatement = facts.versionGuard('cmd-1', 'production_run', 'order-1', serviceActor, 2, 0) as unknown as Guard;
    await guardStatement.run();
    expect(bodies).toEqual([{
      kind: 'guard-attachment-order-version',
      scope: { id: 'order-1', companyId: 'company-1', version: 2 },
    }]);
    expect(workflow.calls[0]).toMatchObject({ id: 'cmd-1', step: 'attachment-owner-0' });
    // Lazy native write plan, as above: prepare happens only on run().
    const step = facts.versionStep('production_run', 'order-1', 2, 100) as unknown as Guard;
    expect(step).not.toBeNull();
    expect(db.prepared).toEqual([]);
    await step.run();
    expect(bodies[1]).toEqual({
      kind: 'manufacturing_write_order_version_step',
      values: [100, 'order-1', 2],
    });
    expect(db.prepared).toEqual(['UPDATE manufacturing_orders SET version=version+1,updated_at=? WHERE id=? AND version=?']);
  });
});
