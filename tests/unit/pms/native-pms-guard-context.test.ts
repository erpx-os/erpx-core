import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// The PMS plan transport posts through the platform nativeRequest; stub it so
// the real transport validation runs without HTTP.
const nativeRequestMock = vi.hoisted(() => ({ request: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest: nativeRequestMock.request }));

// Minimal stubs so the real Collaboration commit (nativeCollaborationCommit)
// can load; only the guard flush inside it is exercised below.
const workflowResult = { results: [] as Array<Record<string, unknown>>, success: true, meta: { changes: 1, duration: 0 } };
vi.mock('@erpx/identity-access-server/public/iam-store', () => ({ iamMutationGuards: () => [] }));
vi.mock('@erpx/identity-access-server/public/workflow-command-authority', () => ({
  createWorkflowCommandGuards: () => ({ workflowWorkContextGuards: () => [], workflowAssignmentGuard: () => ({ run: async () => workflowResult }) }),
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
  clearWorkflowCommandAssertions: () => ({ run: async () => workflowResult }),
}));
vi.mock('@erpx/collaboration-server/adapters/native-owner-write', () => ({
  isNativeOwnerWrite: () => false,
}));
vi.mock('@erpx/collaboration-server/adapters/native-collaboration-command', () => ({
  nativeCollaborationCommand: async () => ({}),
}));

import {
  nativePmsFeatureGuard,
  nativePmsGuard,
} from '../../../modules/pms/server/src/adapters/native-pms-read';
import { nativeCollaborationCommit } from '../../../modules/collaboration/server/src/adapters/native-command-commit';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

// Owner-planned statement returned by the stubbed native transport (values
// echo the request binds, as the real registry returns them).
const GUARD_SQL = "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN EXISTS(SELECT 1 FROM company_feature_rollouts WHERE company_id=? AND module_id=? AND version=?) THEN 1 ELSE 0 END)";
const VALUES = ['company-1', 'pms', 2];

type GuardContext = { holdingId?: string; companyId?: string; db?: SqlDatabase; key?: string; now?: number };
type Guard = SqlStatement & { withContext(next: GuardContext): Guard };

function fakeDb(label: string) {
  const prepared: Array<{ sql: string; values: unknown[] }> = [];
  const db = {
    label,
    prepared,
    prepare(sql: string) {
      const entry = { sql, values: [] as unknown[] };
      prepared.push(entry);
      const statement = {
        sql,
        database: db,
        bind(...values: unknown[]) { entry.values = values; return statement; },
        async run() { return workflowResult; },
        async first() { return null; },
        async all() { return workflowResult; },
        async raw() { return []; },
      };
      return statement;
    },
    async batch(statements: Array<{ sql?: unknown; database?: unknown }>) {
      if (statements.some((s) => typeof s.sql !== 'string' || s.database !== db)) throw new Error('CROSS_DATABASE_TRANSACTION');
      return statements.map(() => workflowResult);
    },
  };
  return db;
}

const asDb = (db: ReturnType<typeof fakeDb>) => db as unknown as SqlDatabase;
const guard = (key = 'orig-key') =>
  nativePmsGuard('pms_guard_rollout_version', key, 'feature-rollout-version', VALUES) as unknown as Guard;
const actor = { companyId: 'company-1' } as unknown as Parameters<typeof nativeCollaborationCommit>[1];

const bodies: Array<Record<string, unknown>> = [];
const idempotencyKeys: unknown[] = [];
const originalConfig = process.env.ERPX_NATIVE_PMS_CONFIG;

beforeEach(() => {
  bodies.length = 0;
  idempotencyKeys.length = 0;
  process.env.ERPX_NATIVE_PMS_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44998',
    timeoutMs: 1_000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
  });
  nativeRequestMock.request.mockReset();
  nativeRequestMock.request.mockImplementation(async (_url: unknown, init: { body?: string; headers?: Record<string, string> }) => {
    const body = JSON.parse(String(init?.body)) as { kind?: string; values?: unknown[] };
    bodies.push(body as Record<string, unknown>);
    idempotencyKeys.push(init?.headers?.['idempotency-key']);
    return new Response(JSON.stringify({ data: { statements: [{ sql: GUARD_SQL, values: body.values ?? [] }] } }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  });
});
afterEach(() => {
  if (originalConfig === undefined) delete process.env.ERPX_NATIVE_PMS_CONFIG;
  else process.env.ERPX_NATIVE_PMS_CONFIG = originalConfig;
});

// PMS guards execute the planned statement directly on context.db (no inner
// Workflow descriptor exists to forward to), so the normalization surface is:
// db and key honored when supplied, successive merges keep earlier fields,
// and the missing-unit failure is unchanged.
describe('nativePmsGuard caller context', () => {
  it('executes on the withContext db with the caller key as the plan idempotency key', async () => {
    const caller = fakeDb('caller');
    const result = await guard().withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 }).run();
    expect(result).toBe(workflowResult);
    expect(bodies).toEqual([{ kind: 'pms_guard_rollout_version', values: VALUES, operation: 'feature-rollout-version' }]);
    expect(idempotencyKeys).toEqual(['caller-key']);
    expect(caller.prepared).toEqual([{ sql: GUARD_SQL, values: VALUES }]);
  });

  it('defaults the plan key to the creation key when the caller context omits it', async () => {
    const caller = fakeDb('caller');
    await guard().withContext({ companyId: 'company-1', db: asDb(caller) }).run();
    expect(idempotencyKeys).toEqual(['orig-key']);
    expect(caller.prepared).toEqual([{ sql: GUARD_SQL, values: VALUES }]);
  });

  it('preserves the missing-unit failure when no caller context supplies a db', async () => {
    await expect(guard().run()).rejects.toMatchObject({ code: 'PMS_NATIVE_READ_UNAVAILABLE', status: 503 });
    expect(bodies).toEqual([]);
  });

  it('merges successive withContext calls so a later db override wins', async () => {
    const first = fakeDb('first');
    const second = fakeDb('second');
    await guard()
      .withContext({ companyId: 'company-1', db: asDb(first), key: 'first-key' })
      .withContext({ db: asDb(second) })
      .run();
    expect(second.prepared).toEqual([{ sql: GUARD_SQL, values: VALUES }]);
    expect(first.prepared).toEqual([]);
    // Key from the first call survives the merge.
    expect(idempotencyKeys).toEqual(['first-key']);
  });
});

describe('nativePmsFeatureGuard caller context', () => {
  it('binds the effective key as the first planned values and executes on the caller db', async () => {
    const caller = fakeDb('caller');
    await nativePmsFeatureGuard('pms_guard_feature_rollout_built', 'orig-key', 'feature-rollout-built', VALUES)
      .withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key' })
      .run();
    expect(bodies).toEqual([{ kind: 'pms_guard_feature_rollout_built', values: ['caller-key', 'feature-rollout-built', ...VALUES], operation: 'feature-rollout-built' }]);
    expect(idempotencyKeys).toEqual(['caller-key']);
    expect(caller.prepared[0]?.sql).toBe(GUARD_SQL);
  });
});

describe('nativePmsGuard through the Collaboration guard flush', () => {
  it('runs on the flush caller unit via withContext', async () => {
    const caller = fakeDb('caller');
    const effects = [guard()] as unknown as SqlStatement[];
    await nativeCollaborationCommit(asDb(caller), actor, 'flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects);
    expect(caller.prepared).toEqual([{ sql: GUARD_SQL, values: VALUES }]);
    expect(idempotencyKeys).toEqual(['flush-key']);
  });

  it('still refuses a real statement prepared on another database and never runs the pms guard', async () => {
    const caller = fakeDb('caller');
    const foreign = fakeDb('foreign');
    const effects = [foreign.prepare('foreign-sql'), guard()] as unknown as SqlStatement[];
    await expect(nativeCollaborationCommit(asDb(caller), actor, 'flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects)).rejects.toThrow('CROSS_DATABASE_TRANSACTION');
    expect(caller.prepared).toEqual([]);
    expect(bodies).toEqual([]);
  });
});
