import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// The POS plan transport posts through the platform nativeRequest; stub it so
// the real transport validation runs without HTTP.
const nativeRequestMock = vi.hoisted(() => ({ request: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest: nativeRequestMock.request }));

// Recording fake for the Workflow assertion writer: captures the db/key the
// POS guard descriptor plans with and any context forwarded to it, so the
// caller-unit vs creation-defaults forwarding choice is observable.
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

import { nativePosEffect, nativePosGuard, nativePosPlan, nativePosWrite } from '../../../modules/pos/server/src/adapters/native-owner-write';
import { nativeCollaborationCommit } from '../../../modules/collaboration/server/src/adapters/native-command-commit';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';

// Owner-planned statements returned by the stubbed native transport.
const GUARD_SQL = 'EXISTS(SELECT 1 FROM pos_receipts WHERE id=? AND company_id=? AND version=?)';
const VALUES = ['receipt-1', 'company-1', 3];
const EFFECT_SQL = 'UPDATE pos_receipts SET status=? WHERE id=?';
const EFFECT_VALUES = ['posted', 'receipt-1'];
const KIND = 'pos_guard_receipt_version';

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
  nativePosGuard(asDb(database), 'company-1', KIND, key, 'receipt-version', VALUES) as unknown as Guard;
const actor = { companyId: 'company-1' } as unknown as Parameters<typeof nativeCollaborationCommit>[1];

const bodies: unknown[] = [];
const seenHeaders: Array<Record<string, string>> = [];
const seenFetch: Array<{ url: string; headers: Record<string, string> }> = [];
const originalConfig = process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
const disposableEnvKeys = ['NODE_ENV', 'ERPX_ENVIRONMENT', 'ERPX_PROCESS_ROLE', 'ERPX_ATTACHMENTS_V2', 'ERPX_ATTACHMENT_UPLOAD_FREEZE', 'ERPX_PUBLIC_ORIGIN', 'ERPX_DATABASE_MANIFEST', 'ERPX_DATA_DIR', 'ERPX_REPOSITORY_ROOT'] as const;
const originalDisposableEnv = new Map<string, string | undefined>(disposableEnvKeys.map((key) => [key, process.env[key]]));

const READ_KIND = 'pos_read_attachment_backfill_images';
const WRITE_KIND = 'attach_stagebackfillspecializedattachmentseffect13_5';
const SYS_USER = 'pos-system-testuser';
const SYS_ASSIGN = 'pos-system-testassignment';

function setConfig(extra: Record<string, unknown> = {}) {
  process.env.ERPX_NATIVE_POS_OWNER_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44997',
    timeoutMs: 1_000,
    ...extra,
  });
}

function optIn(kinds: string[]) {
  return { testReconciliation: { systemUserId: SYS_USER, systemAssignmentId: SYS_ASSIGN, kinds } };
}

function capturePlan() {
  nativeRequestMock.request.mockImplementation(async (_url: unknown, init: { body?: string; headers?: Record<string, string> }) => {
    seenHeaders.push({ ...(init?.headers ?? {}) });
    bodies.push(JSON.parse(String(init?.body)) as unknown);
    return new Response(JSON.stringify({ data: { sql: GUARD_SQL, values: VALUES } }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  });
}

function captureFetch() {
  vi.stubGlobal('fetch', vi.fn(async (url: unknown, init?: { headers?: Record<string, string> }) => {
    seenFetch.push({ url: String(url), headers: { ...(init?.headers ?? {}) } });
    return new Response(JSON.stringify({ data: {} }), { status: 200, headers: { 'content-type': 'application/json' } });
  }));
}

function setDisposableEnv() {
  vi.stubEnv('NODE_ENV', 'development');
  process.env.ERPX_ENVIRONMENT = 'local';
  process.env.ERPX_PROCESS_ROLE = 'app';
  process.env.ERPX_ATTACHMENTS_V2 = 'false';
  process.env.ERPX_ATTACHMENT_UPLOAD_FREEZE = 'true';
  process.env.ERPX_PUBLIC_ORIGIN = 'http://localhost:3100';
  process.env.ERPX_DATABASE_MANIFEST = '/disposable/manifest.json';
  process.env.ERPX_DATA_DIR = '/disposable/data';
  process.env.ERPX_REPOSITORY_ROOT = '/disposable/repo';
}

function clearDisposableEnv() {
  for (const key of disposableEnvKeys) delete process.env[key];
}

function restoreDisposableEnv() {
  for (const key of disposableEnvKeys) {
    const value = originalDisposableEnv.get(key);
    if (value === undefined) delete process.env[key];
    else if (key === 'NODE_ENV') vi.stubEnv(key, value);
    else process.env[key] = value;
  }
}

beforeEach(() => {
  workflow.calls.length = 0;
  workflow.state.fail = null;
  bodies.length = 0;
  seenHeaders.length = 0;
  seenFetch.length = 0;
  clearDisposableEnv();
  vi.stubEnv('NODE_ENV', 'test');
  process.env.ERPX_NATIVE_POS_OWNER_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44997',
    timeoutMs: 1_000,
  });
  nativeRequestMock.request.mockReset();
  nativeRequestMock.request.mockImplementation(async (_url: unknown, init: { body?: string }) => {
    const body = JSON.parse(String(init?.body)) as { kind?: string; values?: unknown[] };
    bodies.push(body);
    const statement = body.kind === 'pos_effect_receipt_post'
      ? { sql: EFFECT_SQL, values: EFFECT_VALUES }
      : { sql: GUARD_SQL, values: VALUES };
    return new Response(JSON.stringify({ data: statement }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    });
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
  restoreDisposableEnv();
  if (originalConfig === undefined) delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
  else process.env.ERPX_NATIVE_POS_OWNER_CONFIG = originalConfig;
});

describe('nativePosGuard caller context', () => {
  it('forwards withContext({holdingId, companyId, db, key, now}) to the Workflow assertion so it runs on the caller unit', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const result = await guard(captured).withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(caller), key: 'caller-key', now: 12345 }).run();
    expect(result).toBe(workflow.result);
    expect(bodies).toEqual([{ company: 'company-1', kind: KIND, values: VALUES }]);
    expect(workflow.calls).toHaveLength(1);
    expect(workflow.calls[0]).toMatchObject({
      id: 'caller-key',
      step: 'receipt-version',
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

  it('preserves the prior forced-forwarding fallback (creation defaults) when no caller context is supplied, with the retained error mapping', async () => {
    const captured = fakeDb('captured');
    const result = await guard(captured).run();
    expect(result).toBe(workflow.result);
    expect(workflow.calls[0]!.db).toBe(asDb(captured));
    expect(workflow.calls[0]!.id).toBe('orig-key');
    // POS prior fallback (organization/agent precedent): the descriptor
    // always forwarded its creation defaults to the inner assertion, so the
    // no-context path keeps that forced forwarding unchanged.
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

  it('honors a companyId supplied only via withContext in the forwarded inner context (planning stays on the creation Company)', async () => {
    const captured = fakeDb('captured');
    await guard(captured).withContext({ companyId: 'other-company' }).run();
    expect(bodies).toEqual([{ company: 'company-1', kind: KIND, values: VALUES }]);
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

describe('nativePosGuard through the Collaboration guard flush', () => {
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

  it('still refuses a real statement prepared on another database and never runs the pos guard', async () => {
    const captured = fakeDb('captured');
    const caller = fakeDb('caller');
    const foreign = fakeDb('foreign');
    const effects = [foreign.prepare('foreign-sql'), guard(captured)] as unknown as SqlStatement[];
    await expect(nativeCollaborationCommit(asDb(caller), actor, 'flush-key', 'guard.flush', {}, 'record-1', 1, {}, effects)).rejects.toThrow('CROSS_DATABASE_TRANSACTION');
    expect(workflow.calls).toHaveLength(0);
  });
});

describe('nativePosEffect caller context', () => {
  it('executes on the withContext db (merged) and still requires a caller unit when none is supplied', async () => {
    const caller = fakeDb('caller');
    const other = fakeDb('other');
    const effect = nativePosEffect('pos_effect_receipt_post', EFFECT_VALUES) as unknown as Guard;
    await effect.withContext({ holdingId: 'holding-9', companyId: 'company-1', db: asDb(other) }).withContext({ db: asDb(caller) }).run();
    expect(caller.prepared).toEqual([EFFECT_SQL]);
    expect(other.prepared).toEqual([]);

    await expect(nativePosEffect('pos_effect_receipt_post', EFFECT_VALUES).run()).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNIT_REQUIRED',
      status: 503,
    });
  });
});

describe('test reconciliation system actor headers', () => {
  it('injects only for the opted-in backfill read kind under the system scope', async () => {
    setDisposableEnv();
    setConfig(optIn([READ_KIND, WRITE_KIND]));
    capturePlan();
    await nativePosPlan('', READ_KIND, []);
    expect(seenHeaders).toHaveLength(1);
    expect(seenHeaders[0]).toMatchObject({
      'x-erpx-context-company': 'system',
      'x-erpx-context-user': SYS_USER,
      'x-erpx-context-assignment': SYS_ASSIGN,
    });
  });

  it('never injects for ordinary kinds, real companies, unlisted kinds, or without opt-in', async () => {
    setDisposableEnv();
    capturePlan();
    setConfig(optIn([READ_KIND]));
    await nativePosPlan('', KIND, []);
    setConfig(optIn([READ_KIND]));
    await nativePosPlan('company-1', READ_KIND, []);
    setConfig(optIn([WRITE_KIND]));
    await nativePosPlan('', READ_KIND, []);
    setConfig();
    await nativePosPlan('', READ_KIND, []);
    expect(seenHeaders).toHaveLength(4);
    for (const headers of seenHeaders) {
      expect(headers).not.toHaveProperty('x-erpx-context-user');
      expect(headers).not.toHaveProperty('x-erpx-context-assignment');
    }
  });

  it('guard path does not inject for ordinary guard kinds even when opted in', async () => {
    setDisposableEnv();
    setConfig(optIn([READ_KIND, WRITE_KIND]));
    capturePlan();
    const captured = fakeDb('captured');
    await guard(captured).run();
    expect(seenHeaders).toHaveLength(1);
    expect(seenHeaders[0]).not.toHaveProperty('x-erpx-context-user');
    expect(seenHeaders[0]).not.toHaveProperty('x-erpx-context-assignment');
  });

  it('nativePosWrite uses system scope and headers only for the opted-in stage effect kind', async () => {
    setDisposableEnv();
    captureFetch();
    setConfig(optIn([WRITE_KIND]));
    await nativePosWrite(WRITE_KIND, ['set-1', 'link-1', 'att-1', 'sum-1', 'id-1']).run();
    expect(seenFetch[0]!.url).toContain('/companies/system/');
    expect(seenFetch[0]!.headers).toMatchObject({
      'x-erpx-context-company': 'system',
      'x-erpx-context-user': SYS_USER,
      'x-erpx-context-assignment': SYS_ASSIGN,
    });

    setConfig(optIn([WRITE_KIND]));
    await nativePosWrite('pos_ordinary_write_kind', []).run();
    expect(seenFetch[1]!.url).toContain('/companies/pos-system/');
    expect(seenFetch[1]!.headers).not.toHaveProperty('x-erpx-context-user');
    expect(seenFetch[1]!.headers).not.toHaveProperty('x-erpx-context-assignment');

    setConfig();
    await nativePosWrite(WRITE_KIND, []).run();
    expect(seenFetch[2]!.url).toContain('/companies/system/');
    expect(seenFetch[2]!.headers).not.toHaveProperty('x-erpx-context-user');

    setConfig(optIn([WRITE_KIND]));
    await nativePosWrite(WRITE_KIND, []).withContext({ companyId: 'company-1', key: 'write-key-1', now: 1 }).run();
    expect(seenFetch[3]!.url).toContain('/companies/company-1/');
    expect(seenFetch[3]!.headers).not.toHaveProperty('x-erpx-context-user');
    expect(seenFetch[3]!.headers).not.toHaveProperty('x-erpx-context-assignment');
  });

  it('rejects legacy top-level pair and malformed opt-in shapes before transport', async () => {
    setDisposableEnv();
    capturePlan();
    const bad: Array<Record<string, unknown>> = [
      { systemUserId: SYS_USER, systemAssignmentId: SYS_ASSIGN },
      { testReconciliation: { systemUserId: SYS_USER, kinds: [READ_KIND] } },
      { testReconciliation: { systemUserId: SYS_USER, systemAssignmentId: SYS_ASSIGN, kinds: ['ordinary_kind'] } },
      { testReconciliation: { systemUserId: SYS_USER, systemAssignmentId: SYS_ASSIGN, kinds: [READ_KIND, READ_KIND] } },
      { testReconciliation: { systemUserId: 'system:attachment-reconciliation', systemAssignmentId: 'system:attachment-reconciliation', kinds: [READ_KIND] } },
      { testReconciliation: { systemUserId: SYS_USER, systemAssignmentId: SYS_ASSIGN, kinds: [READ_KIND], extra: 1 } },
    ];
    for (const extra of bad) {
      setConfig(extra);
      await expect(nativePosPlan('', READ_KIND, [])).rejects.toMatchObject({ status: 503, code: 'NATIVE_POS_OWNER_CONFIGURATION_INVALID' });
    }
    expect(seenHeaders).toHaveLength(0);
    expect(nativeRequestMock.request).not.toHaveBeenCalled();
  });

  it('rejects non-loopback, non-canonical, and reserved-port bases', async () => {
    capturePlan();
    for (const base of ['http://192.0.2.10:44997', 'http://127.0.0.1:3100', 'http://127.0.0.1:3201', 'https://127.0.0.1:44997', 'http://127.0.0.1:44997/path']) {
      process.env.ERPX_NATIVE_POS_OWNER_CONFIG = JSON.stringify({ privateBaseUrl: base, timeoutMs: 1_000 });
      await expect(nativePosPlan('', READ_KIND, [])).rejects.toMatchObject({ status: 503, code: 'NATIVE_POS_OWNER_CONFIGURATION_INVALID' });
    }
    expect(seenHeaders).toHaveLength(0);
  });

  it('rejects inherited reconciliation kinds in config before transport', async () => {
    setDisposableEnv();
    capturePlan();
    for (const kinds of [['toString'], ['constructor'], ['__proto__'], ['hasOwnProperty'], [READ_KIND, 'toString']]) {
      setConfig(optIn(kinds));
      await expect(nativePosPlan('', READ_KIND, [])).rejects.toMatchObject({ status: 503, code: 'NATIVE_POS_OWNER_CONFIGURATION_INVALID' });
    }
    expect(seenHeaders).toHaveLength(0);
    expect(nativeRequestMock.request).not.toHaveBeenCalled();
  });

  it('rejects reconciliation opt-in outside the disposable boot environment before transport', async () => {
    capturePlan();
    const breaks: Array<() => void> = [
      () => { vi.stubEnv('NODE_ENV', 'production'); },
      () => { vi.stubEnv('NODE_ENV', 'test'); },
      () => { process.env.ERPX_ENVIRONMENT = 'staging'; },
      () => { delete process.env.ERPX_ENVIRONMENT; },
      () => { process.env.ERPX_PROCESS_ROLE = 'jobs'; },
      () => { process.env.ERPX_ATTACHMENTS_V2 = 'true'; },
      () => { process.env.ERPX_ATTACHMENT_UPLOAD_FREEZE = 'false'; },
      () => { process.env.ERPX_PUBLIC_ORIGIN = 'https://acme.jesadakorn.com'; },
      () => { delete process.env.ERPX_DATABASE_MANIFEST; },
      () => { delete process.env.ERPX_DATA_DIR; },
      () => { delete process.env.ERPX_REPOSITORY_ROOT; },
      () => { clearDisposableEnv(); },
    ];
    for (const breakEnv of breaks) {
      setDisposableEnv();
      breakEnv();
      setConfig(optIn([READ_KIND]));
      await expect(nativePosPlan('', READ_KIND, [])).rejects.toMatchObject({ status: 503, code: 'NATIVE_POS_OWNER_CONFIGURATION_INVALID' });
    }
    expect(seenHeaders).toHaveLength(0);
    expect(nativeRequestMock.request).not.toHaveBeenCalled();
  });

  it('defaults inherited write kinds to the pos-system scope without system headers', async () => {
    captureFetch();
    setConfig();
    await nativePosWrite('toString', []).run();
    await nativePosWrite('constructor', []).run();
    await nativePosWrite('__proto__', []).run();
    await nativePosWrite(WRITE_KIND, []).run();
    expect(seenFetch).toHaveLength(4);
    expect(seenFetch[0]!.url).toContain('/companies/pos-system/');
    expect(seenFetch[1]!.url).toContain('/companies/pos-system/');
    expect(seenFetch[2]!.url).toContain('/companies/pos-system/');
    expect(seenFetch[3]!.url).toContain('/companies/system/');
    for (const fetched of seenFetch) {
      expect(fetched.headers).not.toHaveProperty('x-erpx-context-user');
      expect(fetched.headers).not.toHaveProperty('x-erpx-context-assignment');
    }
  });

  it('never injects system headers for inherited plan kinds even when opted in', async () => {
    setDisposableEnv();
    setConfig(optIn([READ_KIND, WRITE_KIND]));
    capturePlan();
    await nativePosPlan('', 'toString', []);
    await nativePosPlan('', 'constructor', []);
    await nativePosPlan('', '__proto__', []);
    expect(seenHeaders).toHaveLength(3);
    for (const headers of seenHeaders) {
      expect(headers).not.toHaveProperty('x-erpx-context-user');
      expect(headers).not.toHaveProperty('x-erpx-context-assignment');
    }
  });

  it('preserves ordinary planning without opt-in outside the disposable environment', async () => {
    capturePlan();
    setConfig();
    await nativePosPlan('', READ_KIND, []);
    expect(seenHeaders).toHaveLength(1);
    expect(seenHeaders[0]).not.toHaveProperty('x-erpx-context-user');
    expect(seenHeaders[0]).not.toHaveProperty('x-erpx-context-assignment');
  });

  it('plans company-empty ordinary kinds on pos-system and recon kinds on system without system headers', async () => {
    setDisposableEnv();
    capturePlan();
    setConfig(optIn([READ_KIND, WRITE_KIND]));
    await nativePosPlan('', KIND, []);
    await nativePosPlan('', 'toString', []);
    setConfig();
    await nativePosPlan('', READ_KIND, []);
    await nativePosPlan('', WRITE_KIND, []);
    expect(seenHeaders).toHaveLength(4);
    expect(seenHeaders[0]).toMatchObject({ 'x-erpx-context-company': 'pos-system' });
    expect(seenHeaders[0]).not.toHaveProperty('x-erpx-context-user');
    expect(seenHeaders[0]).not.toHaveProperty('x-erpx-context-assignment');
    expect(seenHeaders[1]).toMatchObject({ 'x-erpx-context-company': 'pos-system' });
    expect(seenHeaders[1]).not.toHaveProperty('x-erpx-context-user');
    expect(seenHeaders[1]).not.toHaveProperty('x-erpx-context-assignment');
    expect(seenHeaders[2]).toMatchObject({ 'x-erpx-context-company': 'system' });
    expect(seenHeaders[2]).not.toHaveProperty('x-erpx-context-user');
    expect(seenHeaders[2]).not.toHaveProperty('x-erpx-context-assignment');
    expect(seenHeaders[3]).toMatchObject({ 'x-erpx-context-company': 'system' });
    expect(seenHeaders[3]).not.toHaveProperty('x-erpx-context-user');
    expect(seenHeaders[3]).not.toHaveProperty('x-erpx-context-assignment');
  });
});
