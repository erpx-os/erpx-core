import { readFileSync } from 'node:fs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

// Recording fakes for the native Talent command-plan transport and the
// hire-source authority/purchase gates, so the People Payroll-local client in
// people-handoffs.ts is exercised without HTTP or a database.
const h = vi.hoisted(() => ({
  nativeRequest: vi.fn(),
  assertionCalls: [] as Array<{
    db: unknown; id: string; step: string;
    plan: { sql: string; values: readonly unknown[] };
    context: unknown; runCalls: number;
  }>,
  effectsKeys: [] as string[],
  capabilityCalls: [] as unknown[][],
  access: { newWork: true, settleExisting: true, history: true, revision: 'r1' },
  writeDb: null as unknown,
}));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest: h.nativeRequest }));
vi.mock('@erpx/workflow-server/public/command-assertions', () => {
  const assertionPlan = (db: unknown, id: string, step: string, plan: { sql: string; values: readonly unknown[] }) => {
    const call = { db, id, step, plan, context: undefined as unknown, runCalls: 0 };
    h.assertionCalls.push(call);
    const descriptor = {
      withContext(next: unknown) { call.context = next; return descriptor; },
      async run() { call.runCalls++; return { results: [], success: true, meta: { changes: 1, duration: 0 } }; },
    };
    return descriptor;
  };
  return { assertionPlan, assertion: () => assertionPlan(undefined, '', '', { sql: '', values: [] }) };
});
vi.mock('@erpx/workflow-server/public/native-workflow-evidence', () => ({
  executeWithNativeEffects: async (_db: unknown, _effects: unknown, ctx: { key: string }) => { h.effectsKeys.push(ctx.key); },
}));
vi.mock('@erpx/workflow-server/public/command-guards', () => ({
  workContextGuards: () => [],
  financialConstraintError: () => null,
}));
vi.mock('@erpx/identity-access-server/public/iam-store', () => ({ iamMutationGuards: () => [] }));
vi.mock('@erpx/collaboration-server/public/native/native-command-assertions', () => ({
  nativeClearCommandAssertions: async () => [],
}));
vi.mock('@erpx/commercial-server/public/purchase-boundary-client', () => ({
  checkPurchasedCapability: async (...args: unknown[]) => { h.capabilityCalls.push(args); },
  readPurchasedAccesses: async () => ({ 'recruit.offers': h.access }),
  companyPurchaseReadLocks: () => [],
  primePurchaseBoundary: async () => null,
  runPurchaseBoundary: async () => [],
  purchaseCommandFailure: () => null,
}));
vi.mock('@erpx/commercial-server/adapters/development-package-enforcement', () => ({
  talentPackageEnforcementMode: async () => 'enforced',
}));
vi.mock('@erpx/finance-server/public/finance-transactions', () => ({ flushFinanceDeferredEffects: async () => {} }));
vi.mock('@erpx/finance-server/public/company-money', () => ({ snapshotMoney: () => ({}) }));
vi.mock('@erpx/collaboration-server/public/native/native-people-handoffs', () => ({ nativePeopleHandoffs: () => ({}) }));
vi.mock('@erpx/organization-server/public/people-hire-placement-facts', () => ({
  peopleHirePlacementFacts: () => ({ guard13: () => {} }),
}));
vi.mock('../../../platform/runtime/server/src/public/runtime', () => ({
  holdingResources: async () => ({ write: h.writeDb }),
}));

import {
  beginHireProductSourceRead,
  nativeTalentGuard,
  nativeTalentPlan,
  nativeTalentStatement,
  nativeTalentWriteStatement,
} from '../../../modules/people-payroll/server/src/adapters/people-handoffs';

const ENV = 'ERPX_NATIVE_TALENT_READ_CONFIG';
const CONFIG = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:44993',
  timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
});
const plannedResponse = (sql: string, values: unknown[]) =>
  new Response(JSON.stringify({ data: { statements: [{ sql, values }] } }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });
const src = (name: string) =>
  readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const bodyOf = (call: unknown[]) => JSON.parse((call[1] as { body: string }).body) as Record<string, unknown>;

function fakeDb(rows: Record<string, unknown> = {}) {
  const prepared: Array<{ sql: string; values: unknown[] }> = [];
  return {
    prepared,
    prepare(sql: string) {
      const stmt = {
        sql,
        values: [] as unknown[],
        bind(...vals: unknown[]) { stmt.values.push(...vals); return stmt; },
        async first() { return (rows[sql] ?? null) as never; },
        async all() { return { results: rows[sql] ? [rows[sql]] : [], success: true, meta: { changes: 0, duration: 0 } }; },
        async run() { return { results: rows[sql] ? [rows[sql]] : [], success: true, meta: { changes: 1, duration: 0 } }; },
        async raw() { return []; },
      };
      prepared.push(stmt);
      return stmt;
    },
  };
}

beforeEach(() => {
  process.env[ENV] = CONFIG;
  h.nativeRequest.mockReset();
  h.assertionCalls.length = 0;
  h.effectsKeys.length = 0;
  h.capabilityCalls.length = 0;
  h.access = { newWork: true, settleExisting: true, history: true, revision: 'r1' };
  h.writeDb = null;
});
afterEach(() => {
  delete process.env[ENV];
});

describe('people-payroll talent command-plan cutover', () => {
  it('keeps zero talent transport imports in the three hire-handoff adapters', () => {
    for (const f of ['people-handoffs.ts', 'hire-handoff-workspace.ts', 'hire-handoff-pay-group.ts']) {
      expect(src(f), f).not.toContain('@erpx/talent-server');
      expect(src(f), f).not.toContain('native-talent-read');
      expect(src(f), f).not.toContain('native-talent-exec');
    }
    expect(src('hire-handoff-workspace.ts')).not.toContain('beginTalentProductSourceRead(actor');
    expect(src('hire-handoff-workspace.ts')).not.toContain('/public/product-entry');
  });

  it('keeps every people-payroll talent kind and the owner-source guard step', () => {
    const all = ['people-handoffs.ts', 'hire-handoff-workspace.ts', 'hire-handoff-pay-group.ts'].map(src).join('\n');
    for (const kind of [
      'talent_rd_hire_source_row', 'talent_rd_hire_handoff_queue', 'talent_rd_consume_hire_handoff_receipt',
      'talent_rd_consume_hire_candidate_lock', 'talent_gd_hire_source', 'talent_gd_hire_not_consumed',
      'talent_write_hire_consumption_receipt', 'talent_rd_scope_people_manage', 'talent_rd_handoff_source_image',
      'talent_rd_command_receipt', 'talent_gd_handoff_source_image', 'talent_rd_owner_source_locks',
      'talent_rd_assignment_version', 'talent_rd_product_hire_entry',
    ]) expect(all, kind).toContain(kind);
    expect(src('people-handoffs.ts')).toContain('"talent-owner-source"');
    expect(src('people-handoffs.ts')).toContain('/talent/command-plan');
    expect(src('hire-handoff-pay-group.ts')).toContain("from './people-handoffs'");
  });

  it('plans through the mounted talent command-plan route with holding headers', async () => {
    h.nativeRequest.mockImplementation(async () => plannedResponse('FAKE_SQL', ['x']));
    const planned = await nativeTalentPlan('talent_rd_hire_source_row', ['offer-1', 'company-1']);
    expect(planned).toEqual({ sql: 'FAKE_SQL', values: ['x'] });
    const [url, init, timeout] = h.nativeRequest.mock.calls[0] as unknown[];
    expect((url as URL).toString()).toBe('http://127.0.0.1:44993/api/v1/holdings/acme/talent/command-plan');
    expect(timeout).toBe(1000);
    const headers = (init as { headers: Record<string, string> }).headers;
    expect(headers.host).toBe('acme.example.com');
    expect(headers.origin).toBe('https://acme.example.com');
    expect(headers['x-erpx-context-company']).toBe('h001');
    expect(headers['idempotency-key']).toMatch(/^[0-9a-f-]{36}$/);
    expect(bodyOf(h.nativeRequest.mock.calls[0] as unknown[])).toEqual({
      kind: 'talent_rd_hire_source_row', values: ['offer-1', 'company-1'],
    });
  });

  it('fails closed when unconfigured, rejected, or malformed', async () => {
    delete process.env[ENV];
    await expect(nativeTalentPlan('talent_rd_hire_source_row', [])).rejects.toMatchObject({
      status: 503, code: 'NATIVE_TALENT_READ_UNAVAILABLE',
    });
    process.env[ENV] = CONFIG;
    h.nativeRequest.mockImplementation(async () => new Response('{}', { status: 500 }));
    await expect(nativeTalentPlan('talent_rd_hire_source_row', [])).rejects.toMatchObject({
      status: 503, code: 'NATIVE_TALENT_READ_UNAVAILABLE',
    });
    h.nativeRequest.mockImplementation(async () =>
      new Response(JSON.stringify({ data: { statements: [{ sql: 'a', values: [] }, { sql: 'b', values: [] }] } }), {
        status: 200, headers: { 'content-type': 'application/json' },
      }));
    await expect(nativeTalentPlan('talent_rd_hire_source_row', [])).rejects.toMatchObject({
      status: 503, code: 'NATIVE_TALENT_READ_UNAVAILABLE',
    });
  });

  it('executes statement and write descriptors through their route branches on the caller unit', async () => {
    const db = fakeDb({ WRITE_SQL: { ok: 1 }, LOCK_SQL: { ok: 1 } });
    h.nativeRequest.mockImplementation(async (_url: unknown, init: { body: string }) => {
      const body = JSON.parse(init.body) as Record<string, unknown>;
      return plannedResponse(body.write ? 'WRITE_SQL' : 'LOCK_SQL', body.values as unknown[]);
    });
    const write = nativeTalentWriteStatement(db as never, 'talent_write_hire_consumption_receipt', ['receipt-1']);
    expect(write).toMatchObject({ __nativeWrite: true, kind: 'talent_write_hire_consumption_receipt' });
    await write.run();
    expect(bodyOf(h.nativeRequest.mock.calls[0] as unknown[])).toEqual({
      kind: 'talent_write_hire_consumption_receipt', values: ['receipt-1'], write: true,
    });
    expect(db.prepared[0]).toMatchObject({ sql: 'WRITE_SQL', values: ['receipt-1'] });
    const lock = nativeTalentStatement(db as never, 'talent_rd_owner_source_locks', []);
    await (lock as unknown as { withContext(next: Record<string, unknown>): { run(): Promise<unknown> } })
      .withContext({ db }).run();
    expect(bodyOf(h.nativeRequest.mock.calls[1] as unknown[])).toEqual({
      kind: 'talent_rd_owner_source_locks', values: [],
    });
    expect(db.prepared[1]).toMatchObject({ sql: 'LOCK_SQL', values: [] });
  });

  it('forwards the talent-owner-source step and caller context to the workflow assertion', async () => {
    const db = fakeDb();
    const other = fakeDb();
    h.nativeRequest.mockImplementation(async (_url: unknown, init: { body: string }) => {
      const body = JSON.parse(init.body) as Record<string, unknown>;
      return plannedResponse('GUARD_SQL', body.values as unknown[]);
    });
    const guard = nativeTalentGuard(db as never, 'key-1', 'talent-owner-source', 'talent_gd_handoff_source_image', ['handoff-1', 'company-1']);
    await guard.run();
    expect(bodyOf(h.nativeRequest.mock.calls[0] as unknown[])).toEqual({
      kind: 'talent_gd_handoff_source_image', values: ['handoff-1', 'company-1'], guard: true,
    });
    expect(h.assertionCalls).toHaveLength(1);
    expect(h.assertionCalls[0]).toMatchObject({
      id: 'key-1', step: 'talent-owner-source',
      plan: { sql: 'GUARD_SQL', values: ['handoff-1', 'company-1'] },
    });
    expect(h.assertionCalls[0].db).toBe(db);
    expect(h.assertionCalls[0].context).toBeUndefined();
    expect(h.assertionCalls[0].runCalls).toBe(1);
    await guard.withContext({ db: other as never, key: 'key-2', now: 123 }).run();
    expect(h.assertionCalls).toHaveLength(2);
    expect(h.assertionCalls[1].db).toBe(other);
    expect(h.assertionCalls[1].id).toBe('key-2');
    expect(h.assertionCalls[1].context).toMatchObject({ key: 'key-2', now: 123 });
    expect((h.assertionCalls[1].context as { db: unknown }).db).toBe(other);
  });

  const actor = (over: Record<string, unknown> = {}) => ({
    holdingId: 'h001', holdingSlug: 'acme', companyId: 'company-1', userId: 'user-1',
    assignmentId: 'assignment-1', role: 'role-1', branchId: null, departmentId: null, ...over,
  });
  const beginDb = () => fakeDb({
    VERSION_SQL: { version: 7 }, SCOPE_SQL: { allowed: true }, ENTRY_SQL: { id: 'offer-1' },
  });
  const routeByKind = (map: Record<string, string>) => {
    h.nativeRequest.mockImplementation(async (_url: unknown, init: { body: string }) => {
      const body = JSON.parse(init.body) as Record<string, unknown>;
      const sql = map[body.kind as string];
      if (!sql) throw new Error(`unexpected kind ${String(body.kind)}`);
      return plannedResponse(sql, body.values as unknown[]);
    });
  };

  it('re-homes the hire product-source read with version, authority and history gates', async () => {
    const db = beginDb();
    h.writeDb = db;
    routeByKind({
      talent_rd_assignment_version: 'VERSION_SQL',
      talent_rd_scope_people_manage: 'SCOPE_SQL',
      talent_rd_product_hire_entry: 'ENTRY_SQL',
    });
    const verify = await beginHireProductSourceRead(actor() as never, 'handoff-1');
    const bodies = h.nativeRequest.mock.calls.map((c) => bodyOf(c as unknown[]));
    expect(bodies.map((b) => b.kind)).toEqual([
      'talent_rd_assignment_version', 'talent_rd_scope_people_manage', 'talent_rd_product_hire_entry',
    ]);
    expect(bodies[0].values).toEqual(['assignment-1', 'user-1', 'company-1', 'role-1']);
    expect(db.prepared.find((s) => s.sql === 'ENTRY_SQL')?.values).toEqual([
      'company-1', 'handoff-1', 'assignment-1', 'user-1', 'role-1', 'assignment-1', 7,
    ]);
    expect(h.effectsKeys).toHaveLength(1);
    expect(h.effectsKeys[0]).toMatch(/^talent-product-source:/);
    expect(h.capabilityCalls).toHaveLength(1);
    await expect(verify()).resolves.toEqual({
      newWork: true, settleExisting: true, history: true, revision: 'r1',
    });
    expect(h.effectsKeys).toHaveLength(2);
  });

  it('rejects a branch-scoped actor at the source entry without planning it', async () => {
    h.writeDb = beginDb();
    routeByKind({
      talent_rd_assignment_version: 'VERSION_SQL',
      talent_rd_scope_people_manage: 'SCOPE_SQL',
    });
    await expect(beginHireProductSourceRead(actor({ branchId: 'branch-1' }) as never, 'handoff-1'))
      .rejects.toMatchObject({ status: 404, code: 'HIRE_HANDOFF_NOT_FOUND' });
    expect(h.nativeRequest.mock.calls.map((c) => bodyOf(c as unknown[]).kind))
      .not.toContain('talent_rd_product_hire_entry');
  });

  it('rechecks the history capability when the purchased history flag is false', async () => {
    h.access = { newWork: true, settleExisting: true, history: false, revision: 'r1' };
    h.writeDb = beginDb();
    routeByKind({
      talent_rd_assignment_version: 'VERSION_SQL',
      talent_rd_scope_people_manage: 'SCOPE_SQL',
      talent_rd_product_hire_entry: 'ENTRY_SQL',
    });
    await beginHireProductSourceRead(actor() as never, 'handoff-1');
    expect(h.capabilityCalls).toHaveLength(2);
  });
});
