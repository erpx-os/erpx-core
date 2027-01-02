import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const fx = vi.hoisted(() => {
  const result = { results: [] as Array<Record<string, unknown>>, success: true, meta: { changes: 1, duration: 0 } };
  const contexts: Array<{ db: unknown; companyId?: string; userId?: string; assignmentId?: string; key?: string; now?: number }> = [];
  const order: string[] = [];
  async function executeWithNativeEffects(db: { batch: (stmts: unknown[]) => Promise<unknown[]> }, effects: unknown[], context: { db: unknown; companyId?: string; userId?: string; assignmentId?: string; key?: string; now?: number }) {
    contexts.push(context);
    const pending: unknown[] = [];
    const flush = async () => { if (pending.length) await db.batch(pending.splice(0)); };
    for (const item of effects) {
      const candidate = item as { __nativeWrite?: boolean; sql?: unknown; withContext?: (next: unknown) => { run: () => Promise<unknown> }; run?: () => Promise<unknown> };
      if (candidate.__nativeWrite === true && typeof candidate.withContext === 'function') {
        await flush();
        await candidate.withContext(context).run();
      } else if (typeof candidate.run === 'function' && typeof candidate.sql !== 'string') {
        await flush();
        await candidate.run();
      } else pending.push(item);
    }
    await flush();
    return [result];
  }
  async function nativeRequest(_url: unknown, init: { body: string }) {
    order.push('native-receipt');
    const body = JSON.parse(init.body) as { result: unknown };
    return new Response(JSON.stringify({ data: { ok: true, kind: 'finance_command_receipt', rows: 0, sequencing: { sql: 'SELECT 1', values: [] }, result: body.result } }), { headers: { 'content-type': 'application/json' } });
  }
  return { result, contexts, order, executeWithNativeEffects, nativeRequest };
});

vi.mock('server-only', () => ({}));
vi.mock('@erpx/platform-runtime-server/public/crypto', () => ({ sha256: async () => '0'.repeat(64) }));
vi.mock('@erpx/platform-runtime-server/public/http', () => ({
  ApiError: class ApiError extends Error { status: number; code: string; constructor(status: number, code: string, message: string) { super(message); this.status = status; this.code = code; } },
}));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest: fx.nativeRequest }));
vi.mock('@erpx/platform-shared-server/index', () => ({
  BusinessRuleError: class BusinessRuleError extends Error { status: number; code: string; constructor(status: number, code: string, message: string) { super(message); this.status = status; this.code = code; } },
}));
vi.mock('@erpx/identity-access-server/public/iam-store', () => ({ iamMutationGuards: () => [] }));
vi.mock('@erpx/identity-access-server/public/workflow-command-authority', () => ({
  createWorkflowCommandGuards: () => ({ workflowAssignmentGuard: () => ({ sql: 'SELECT 1', run: async () => fx.result }) }),
  workflowActiveContext: async () => null,
  workflowActiveGrant: async () => false,
}));
vi.mock('@erpx/workflow-server/public/command-assertions', () => ({ assertion: () => ({}) }));
vi.mock('@erpx/workflow-server/public/command-assertion-effects', () => ({ clearWorkflowCommandAssertions: () => ({ sql: 'SELECT 1', run: async () => fx.result }) }));
vi.mock('@erpx/workflow-server/public/command-guards', () => ({ workContextGuards: () => [], financialConstraintError: () => null }));
vi.mock('@erpx/workflow-server/public/command-policies', () => ({
  prepareOwnerCommandStatements: async (_db: unknown, _actor: unknown, _key: string, _op: string, _input: unknown, _id: string, _v: number, effects: unknown) => effects,
}));
vi.mock('@erpx/workflow-server/public/commands', () => ({ replayCommand: async () => null }));
vi.mock('@erpx/workflow-server/public/native-workflow-evidence', () => ({ executeWithNativeEffects: fx.executeWithNativeEffects }));

import { nativeFinanceCommit } from '../../../modules/finance/ui/src/adapters/server/native-finance-owner-envelope';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

type MarkerContext = { companyId?: string; userId?: string; assignmentId?: string; db?: SqlDatabase; key?: string; now?: number };
function marker(label: string, guardOnly = false) {
  let context: MarkerContext | undefined;
  const descriptor = {
    __nativeWrite: true as const,
    ...(guardOnly ? { __nativeGuard: true as const } : {}),
    kind: label,
    values: [] as unknown[],
    get context() { return context; },
    withContext(next: MarkerContext) { context = next; return descriptor; },
    bind() { return descriptor; },
    async run() { fx.order.push(`run:${label}`); return fx.result; },
    async first() { await descriptor.run(); return null; },
    async all() { return descriptor.run(); },
    async raw() { return [] as unknown[]; },
  };
  return descriptor;
}

function fakeDb() {
  const db = {
    prepare(sql: string) {
      const stmt = {
        sql,
        bind() { return stmt; },
        async run() { return fx.result; },
        async first() { return null; },
        async all() { return fx.result; },
        async raw() { return [] as unknown[]; },
      };
      return stmt;
    },
    async batch(stmts: unknown[]) { return stmts.map(() => fx.result); },
  };
  return db as unknown as SqlDatabase;
}

const fullActor = { companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', holdingId: 'holding-1', holdingSlug: 'acme', role: 'admin', authority: undefined, branchId: null, departmentId: null } as unknown as Parameters<typeof nativeFinanceCommit>[1];
const companyOnlyActor = { companyId: 'company-1', holdingId: 'holding-1', holdingSlug: 'acme', role: 'admin', authority: undefined, branchId: null, departmentId: null } as unknown as Parameters<typeof nativeFinanceCommit>[1];

const KEY = 'ERPX_NATIVE_FINANCE_OWNER_WRITE_CONFIG';
const original = process.env[KEY];

beforeEach(() => {
  fx.contexts.length = 0;
  fx.order.length = 0;
  process.env[KEY] = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:49152', timeoutMs: 10_000, holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'holding-1' }] });
});
afterEach(() => {
  if (original === undefined) delete process.env[KEY];
  else process.env[KEY] = original;
});

describe('nativeFinanceCommit actor context', () => {
  it('injects the full actor and key into marked write and guard descriptors', async () => {
    const db = fakeDb();
    const write = marker('finance-write');
    const guardMarker = marker('finance-guard', true);
    const committed = await nativeFinanceCommit(db, fullActor, 'finance-flush-key-1', 'finance.guard.flush', {}, 'record-1', 1, { id: 'record-1' }, 'finance_command_receipt', ['finance.guard.flush', 'record-1'], [write, guardMarker] as unknown as SqlStatement[]);
    expect(committed).toEqual({ id: 'record-1' });
    expect(fx.contexts).toHaveLength(1);
    expect(fx.contexts[0]).toMatchObject({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', key: 'finance-flush-key-1' });
    expect(fx.contexts[0]!.db).toBe(db);
    expect(typeof fx.contexts[0]!.now).toBe('number');
    for (const item of [write, guardMarker]) {
      expect(item.context).toMatchObject({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', key: 'finance-flush-key-1' });
      expect(item.context?.db).toBe(db);
      expect(typeof item.context?.now).toBe('number');
    }
  });

  it('forwards no fabricated actor fields for a company-only actor', async () => {
    const db = fakeDb();
    const write = marker('finance-write');
    await nativeFinanceCommit(db, companyOnlyActor, 'finance-flush-key-1', 'finance.guard.flush', {}, 'record-1', 1, { id: 'record-1' }, 'finance_command_receipt', ['finance.guard.flush', 'record-1'], [write] as unknown as SqlStatement[]);
    expect(write.context?.companyId).toBe('company-1');
    expect(write.context?.db).toBe(db);
    expect(write.context?.key).toBe('finance-flush-key-1');
    expect(write.context?.userId).toBeUndefined();
    expect(write.context?.assignmentId).toBeUndefined();
  });

  it('runs decision-evidence writes only after the native receipt commits', async () => {
    const db = fakeDb();
    const evidence = marker('wf_native_finance_owner_decision_effects_7');
    const bookEvidence = marker('wf_native_finance_book_adjustment_effects_4');
    const businessEvidence = marker('wf_native_finance_business_contract_effects_5');
    const residualEvidence = marker('wf_native_finance_business_contract_residual');
    const write = marker('finance-write');
    await nativeFinanceCommit(db, fullActor, 'finance-flush-key-1', 'finance.guard.flush', {}, 'record-1', 1, { id: 'record-1' }, 'finance_command_receipt', ['finance.guard.flush', 'record-1'], [evidence, write, bookEvidence, businessEvidence, residualEvidence] as unknown as SqlStatement[]);
    const receiptAt = fx.order.indexOf('native-receipt');
    expect(receiptAt).toBeGreaterThan(-1);
    expect(fx.order.indexOf('run:finance-write')).toBeLessThan(receiptAt);
    for (const item of [evidence, bookEvidence, businessEvidence, residualEvidence]) {
      expect(fx.order.indexOf(`run:${item.kind}`)).toBeGreaterThan(receiptAt);
      expect(item.context).toMatchObject({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', key: 'finance-flush-key-1' });
    }
  });
});
