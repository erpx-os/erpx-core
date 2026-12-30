import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { PostgresDatabase, isOwnedTransactionDatabase } from '@erpx/platform-runtime-server/public/runtime/postgres';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { repository } from '../../../modules/files/server/src/adapters/attachments/service-repository';
import { portalAttachmentCommandForRequest, reserveAttachmentFile } from '../../../modules/files/server/src/adapters/attachments/service';
import { setNativeFinanceReadTransportForTest } from '../../../modules/finance/server/src/adapters/native-finance-read';

const t = vi.hoisted(() => {
  const descriptors: Array<{
    kind: string;
    values: unknown[];
    contexts: Array<Record<string, unknown>>;
    first: ReturnType<typeof vi.fn>;
    run: ReturnType<typeof vi.fn>;
    all: ReturnType<typeof vi.fn>;
    withContext: (ctx: Record<string, unknown>) => unknown;
  }> = [];
  const read = vi.fn(async (..._args: unknown[]) => ({ id: 'row-1' }));
  const readAll = vi.fn(async (..._args: unknown[]) => ({ results: [{ id: 'row-1' }] }));
  const guardFn = vi.fn(async (..._args: unknown[]) => undefined);
  const write = vi.fn((kind: string, values: unknown[]) => {
    const d = {
      kind,
      values,
      contexts: [] as Array<Record<string, unknown>>,
      first: vi.fn(async () => ({ id: 'row-1' })),
      run: vi.fn(async () => ({})),
      all: vi.fn(async () => ({ results: [] as unknown[] })),
      withContext(ctx: Record<string, unknown>) { d.contexts.push(ctx); return d; },
    };
    descriptors.push(d);
    return d;
  });
  const financeBind = vi.fn(async (..._args: unknown[]) => ({}));
  const resolveEffects = vi.fn(async (..._args: unknown[]) => ({ statements: [] as unknown[], native: [] as unknown[] }));
  const scannerReady = vi.fn(async (..._args: unknown[]) => ({ ready: true, enabled: true, engine: 'mock-scanner', definitionUpdatedAt: 1, error: null }));
  const scanBytes = vi.fn(async (..._args: unknown[]) => ({ clean: true, signature: null, engine: 'mock-scanner', definitionUpdatedAt: 1 }));
  const previewReady = vi.fn(async (..._args: unknown[]) => ({ ready: true, error: null }));
  const detectMedia = vi.fn((..._args: unknown[]) => null);
  const previewBytes = vi.fn(async (..._args: unknown[]) => null);
  return { read, readAll, guardFn, write, descriptors, financeBind, resolveEffects, scannerReady, scanBytes, previewReady, detectMedia, previewBytes };
});
const policy = vi.hoisted(() => ({
  authorize: vi.fn(async (..._args: unknown[]) => ({ companyId: 'company-1', branchId: null, departmentId: null, version: 1, editable: true })),
  sessions: [] as object[],
}));
vi.mock('server-only', () => ({}));
vi.mock('../../../modules/files/server/src/adapters/native-files-command', () => ({
  nativeFilesRead: t.read,
  nativeFilesReadAll: t.readAll,
  nativeFilesGuard: t.guardFn,
  nativeWrite: t.write,
  nativeFinanceAttachmentBinding: t.financeBind,
  resolveNativeEffects: t.resolveEffects,
}));
vi.mock('@erpx/files-server/public/attachments/scanner', () => ({
  attachmentScannerReadiness: t.scannerReady,
  scanAttachmentBytes: t.scanBytes,
}));
vi.mock('@erpx/files-server/public/attachments/preview', () => ({
  attachmentPreviewReadiness: t.previewReady,
  detectedAttachmentMediaType: t.detectMedia,
  sanitizedAttachmentPreview: t.previewBytes,
}));
vi.mock('@erpx/files-server/adapters/attachments/policy', async importOriginal => {
  const actual = await importOriginal<Record<string, unknown>>();
  return { ...actual, authorizeAttachmentTarget: policy.authorize, authorizeAttachmentTargetWithSession: policy.authorize, createCrmPreflightSession: () => { const session = {}; policy.sessions.push(session); return session; } };
});
vi.mock('@erpx/platform-runtime-server/public/http', () => ({
  ApiError: class extends Error {
    status: number;
    code: string;
    constructor(status: number, code: string, message: string) { super(message); this.status = status; this.code = code; }
  },
}));
vi.mock('@erpx/legal-server/public/hospitality-owner-projection-sources', () => ({ hospitalityOwnerProjectionSources: [] }));

type Repo = ReturnType<typeof repository>;
const db = {} as SqlDatabase;
const holding = { holdingId: 'holding-1', holdingSlug: 'holding-1-slug' };
const systemUnit = { ...holding };
const companyUnit = { companyId: 'company-1' };
const scopedUnit = { companyId: 'company-1', ...holding };
const userUnit = { companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', ...holding };
const call = (repo: Repo, name: string, facts?: unknown) =>
  (repo as unknown as Record<string, (f?: unknown) => unknown>)[name]!(facts);
const reset = () => {
  t.read.mockClear();
  t.readAll.mockClear();
  t.guardFn.mockClear();
  t.write.mockClear();
  t.descriptors.length = 0;
  t.read.mockResolvedValue({ id: 'row-1' });
  t.readAll.mockResolvedValue({ results: [{ id: 'row-1' }] });
};
beforeEach(reset);
const throwsScope = (fn: () => unknown) => {
  try { fn(); } catch (e) {
    expect(e).toBeInstanceOf(Error);
    expect(e).toMatchObject({ status: 503, code: 'NATIVE_FILES_OFFLINE_ACTOR_UNAVAILABLE' });
    return;
  }
  throw new Error('expected scope error');
};
const expectNoTransport = () => {
  expect(t.read).not.toHaveBeenCalled();
  expect(t.readAll).not.toHaveBeenCalled();
  expect(t.write).not.toHaveBeenCalled();
  expect(t.descriptors).toHaveLength(0);
};
const expectNoWriteEffect = () => {
  for (const d of t.descriptors) {
    expect(d.contexts).toHaveLength(0);
    expect(d.first).not.toHaveBeenCalled();
    expect(d.run).not.toHaveBeenCalled();
    expect(d.all).not.toHaveBeenCalled();
  }
};

describe('repository construction', () => {
  it.each([
    [{ userId: 'user-1' }],
    [{ assignmentId: 'assignment-1' }],
  ])('throws 503 NATIVE_FILES_OFFLINE_ACTOR_UNAVAILABLE for partial unit actor %j', unit => {
    throwsScope(() => repository(db, unit));
    expectNoTransport();
  });

  it('accepts unitless, company-only, holding-only and full actor units', () => {
    expect(() => repository(db)).not.toThrow();
    expect(() => repository(db, companyUnit)).not.toThrow();
    expect(() => repository(db, systemUnit)).not.toThrow();
    expect(() => repository(db, userUnit)).not.toThrow();
    expect(() => repository(db, { userId: 'user-1', assignmentId: 'assignment-1' })).not.toThrow();
    expectNoTransport();
  });
});

describe('guard facts', () => {
  it('denies mismatched company facts before any transport call', () => {
    const repo = repository(db, userUnit);
    throwsScope(() => call(repo, 'readAttachmentSetAlias', { id: 'set-1', companyId: 'company-2', userId: 'user-1' }));
    throwsScope(() => call(repo, 'readAttachmentEvents6', { id: 'event-1', company_id: 'company-2' }));
    expectNoTransport();
  });

  it('denies mismatched top-level holding facts before any transport call', () => {
    const repo = repository(db, userUnit);
    throwsScope(() => call(repo, 'readAttachmentSetAlias', { id: 'set-1', companyId: 'company-1', userId: 'user-1', holdingId: 'holding-2' }));
    throwsScope(() => call(repo, 'readAttachmentSetAlias', { id: 'set-1', companyId: 'company-1', userId: 'user-1', holdingSlug: 'holding-2-slug' }));
    expectNoTransport();
  });

  it('denies mismatched top-level actor facts before any transport call', () => {
    const repo = repository(db, userUnit);
    throwsScope(() => call(repo, 'readAttachmentSetAlias', { id: 'set-1', companyId: 'company-1', userId: 'user-2' }));
    throwsScope(() => call(repo, 'readAttachmentSetAlias', { id: 'set-1', companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-2' }));
    expectNoTransport();
  });

  it('denies mismatched nested actor facts before any transport call', () => {
    const repo = repository(db, userUnit);
    const sets7 = (actor: Record<string, unknown>) => () =>
      call(repo, 'readAttachmentSets7', { actor, input: { targetType: 'record', targetId: 'target-1' }, readOnly: true, leaveReview: false });
    throwsScope(sets7({ companyId: 'company-2', userId: 'user-1', assignmentId: 'assignment-1' }));
    throwsScope(sets7({ companyId: 'company-1', userId: 'user-2', assignmentId: 'assignment-1' }));
    throwsScope(sets7({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-2' }));
    throwsScope(sets7({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', holdingId: 'holding-2' }));
    throwsScope(sets7({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', holdingSlug: 'holding-2-slug' }));
    expectNoTransport();
  });

  it('passes matching facts through the guard to the read transport with the stub db by reference', async () => {
    const repo = repository(db, userUnit);
    await call(repo, 'readAttachmentSetAlias', { id: 'set-1', companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1' });
    expect(t.read).toHaveBeenCalledTimes(1);
    const a = t.read.mock.calls[0]!;
    expect(a[0]).toBe('RD_FILES_SET_ALIAS');
    expect(a[1]).toEqual(['set-alias-set-1', 'company-1', 'user-1', 'set-1']);
    expect(a[2]).toBe(db);
    expect(a[3]).toBe('company-1');
    expect(a[4]).toEqual({ userId: 'user-1', assignmentId: 'assignment-1' });
    expect(a[5]).toEqual(holding);
  });

  it('passes undefined facts through the guard on a holding-only system unit', async () => {
    const repo = repository(db, systemUnit);
    await call(repo, 'readAttachments145', undefined);
    expect(t.readAll).toHaveBeenCalledTimes(1);
    const a = t.readAll.mock.calls[0]!;
    expect(a[0]).toBe('RD_FILES_ATTACHMENT_OBJECT_KEYS');
    expect(a[1]).toEqual([]);
    expect(a[2]).toBe(db);
    expect(a[3]).toBeUndefined();
    expect(a[4]).toBeUndefined();
    expect(a[5]).toEqual({ systemActor: true, ...holding });
  });
});

describe('orphan cleanup', () => {
  it('reads RD_FILES_ORPHAN_CLEANUP_CANDIDATES only on a holding-only system unit', async () => {
    const repo = repository(db, systemUnit);
    await call(repo, 'readAttachments138', { now: 42 });
    expect(t.readAll).toHaveBeenCalledTimes(1);
    const a = t.readAll.mock.calls[0]!;
    expect(a[0]).toBe('RD_FILES_ORPHAN_CLEANUP_CANDIDATES');
    expect(a[1]).toEqual([42, 42]);
    expect(a[2]).toBe(db);
    expect(a[3]).toBeUndefined();
    expect(a[4]).toBeUndefined();
    expect(a[5]).toEqual({ systemActor: true, ...holding });
  });

  const cleanupWrites: Array<[string, string, string, Record<string, unknown>, unknown[]]> = [
    ['SR_051', 'readAttachments142', 'first', { now: 7, id: 'attachment-1' }, [7, 'attachment-1']],
    ['SR_052', 'writeAttachmentStorageLedger143', 'run', { now: 7, id: 'attachment-1' }, [7, 'attachment-1']],
    ['SR_053', 'writeAttachmentEvents144', 'run', { arg1: 'event-1', company_id: 'company-1', id: 'attachment-1', now: 7 }, ['event-1', 'company-1', 'attachment-1', 7]],
    ['SR_054', 'writeAttachmentEvents151', 'run', { eventId: 'event-1', company_id: 'company-1', id: 'attachment-1', arg4: 4 }, ['event-1', 'company-1', 'attachment-1', 4]],
    ['SR_055', 'writeAttachmentEvents152', 'run', { arg1: 'event-1', id: 'attachment-1', arg3: 'detail-1', arg4: 4 }, ['event-1', 'attachment-1', 'detail-1', 4, 'attachment-1']],
  ];
  it.each(cleanupWrites)('%s stamps the system context with the stub db by reference and executes via %s', async (kind, method, op, facts, values) => {
    const repo = repository(db, systemUnit);
    await call(repo, method, facts);
    expect(t.write).toHaveBeenCalledWith(kind, values);
    const d = t.descriptors[0]!;
    expect(d.kind).toBe(kind);
    expect(d.contexts).toHaveLength(1);
    expect(d.contexts[0]!.db).toBe(db);
    expect(d.contexts[0]).toEqual({ db, systemActor: true, ...holding });
    expect(d.first).toHaveBeenCalledTimes(op === 'first' ? 1 : 0);
    expect(d.run).toHaveBeenCalledTimes(op === 'run' ? 1 : 0);
  });

  const deniedUnits: Array<[string, Parameters<typeof repository>[1]]> = [
    ['user unit', userUnit],
    ['company+holding unit', scopedUnit],
    ['holdingless unit', {}],
    ['holding-id-only unit', { holdingId: 'holding-1' }],
    ['holding-slug-only unit', { holdingSlug: 'holding-1-slug' }],
  ];
  it.each(deniedUnits)('denies %s for cleanup reads and writes without a write effect', (_name, unit) => {
    const repo = repository(db, unit);
    throwsScope(() => call(repo, 'readAttachments138', { now: 1 }));
    throwsScope(() => call(repo, 'readAttachments142', { now: 1, id: 'attachment-1' }));
    throwsScope(() => call(repo, 'writeAttachmentStorageLedger143', { now: 1, id: 'attachment-1' }));
    expect(t.readAll).not.toHaveBeenCalled();
    expectNoWriteEffect();
  });

  const cleanupReads: Array<[string, Record<string, unknown> | undefined, 'read' | 'readAll', string, unknown[]]> = [
    ['readAttachmentSets126', { now: 7, arg2: 5 }, 'readAll', 'RD_FILES_DRAFT_SET_TARGETS', [7, 5]],
    ['lock139', { arg1: 'attachment-destroy:attachment-1' }, 'read', 'RD_FILES_ADVISORY', ['attachment-destroy:attachment-1']],
    ['lock140', undefined, 'read', 'RD_FILES_LEGAL_ADVISORY', []],
    ['readAttachments141', { id: 'attachment-1' }, 'read', 'RD_FILES_ATTACHMENT_AVAILABLE_LOCK', ['attachment-1']],
    ['readAttachments145', undefined, 'readAll', 'RD_FILES_ATTACHMENT_OBJECT_KEYS', []],
    ['readAttachments148', { id: 'attachment-1' }, 'read', 'RD_FILES_ATTACHMENT_LOCK', ['attachment-1']],
    ['readAttachmentEvents149', { id: 'attachment-1' }, 'read', 'RD_FILES_SOURCE_BYTES_DELETED', ['attachment-1']],
    ['readAttachmentStorageLedger150', { id: 'attachment-1' }, 'readAll', 'RD_FILES_LEDGER_OBJECT_KEYS', ['attachment-1']],
  ];
  it.each(cleanupReads)('%s dispatches only as systemActor on a holding-only system unit', async (method, facts, transport, kind, values) => {
    const repo = repository(db, systemUnit);
    await call(repo, method, facts);
    const mock = transport === 'read' ? t.read : t.readAll;
    expect(mock).toHaveBeenCalledTimes(1);
    const a = mock.mock.calls[0]!;
    expect(a[0]).toBe(kind);
    expect(a[1]).toEqual(values);
    expect(a[2]).toBe(db);
    expect(a[3]).toBeUndefined();
    expect(a[4]).toBeUndefined();
    expect(a[5]).toEqual({ systemActor: true, ...holding });
  });

  it.each(deniedUnits)('denies %s for every system cleanup read without transport', (_name, unit) => {
    const repo = repository(db, unit);
    for (const [method, facts] of cleanupReads) throwsScope(() => call(repo, method, facts));
    expectNoTransport();
  });

  it('denies systemActor escalation on user and company units for every system cleanup read', () => {
    for (const unit of [userUnit, scopedUnit]) {
      const repo = repository(db, unit);
      for (const [method, facts] of cleanupReads) throwsScope(() => call(repo, method, { ...(facts ?? {}), ...holding, systemActor: true }));
    }
    expectNoTransport();
  });

  it('denies user and company units for every system cleanup write without a write effect', () => {
    for (const unit of [userUnit, scopedUnit]) {
      const repo = repository(db, unit);
      for (const [, method, , facts] of cleanupWrites) throwsScope(() => call(repo, method, facts));
    }
    expectNoWriteEffect();
  });
});

describe('source-state and link-retention reads (122/123/124)', () => {
  it('readAttachments122 dispatches as systemActor on a holding-only system unit with systemActor facts', async () => {
    const repo = repository(db, systemUnit);
    await call(repo, 'readAttachments122', { attachmentId: 'attachment-1', ...holding, systemActor: true });
    expect(t.read).toHaveBeenCalledTimes(1);
    expect(t.read).toHaveBeenCalledWith('RD_FILES_SOURCE_STATE', ['attachment-1'], db, undefined, undefined, { systemActor: true, ...holding });
  });

  it('readAttachments122 dispatches as systemActor on a holding-only system unit without facts', async () => {
    const repo = repository(db, systemUnit);
    await call(repo, 'readAttachments122', { attachmentId: 'attachment-1' });
    expect(t.read).toHaveBeenCalledTimes(1);
    expect(t.read).toHaveBeenCalledWith('RD_FILES_SOURCE_STATE', ['attachment-1'], db, undefined, undefined, { systemActor: true, ...holding });
  });

  it('readAttachments123 dispatches only as systemActor on a holding-only system unit', async () => {
    const repo = repository(db, systemUnit);
    await call(repo, 'readAttachments123', { attachmentId: 'attachment-1' });
    expect(t.read).toHaveBeenCalledTimes(1);
    expect(t.read).toHaveBeenCalledWith('RD_FILES_SOURCE_STATE_HOLD', ['attachment-1'], db, undefined, undefined, { systemActor: true, ...holding });
  });

  it('readAttachmentLinks124 dispatches only as systemActor on a holding-only system unit', async () => {
    const repo = repository(db, systemUnit);
    await call(repo, 'readAttachmentLinks124', { now: 7, attachmentId: 'attachment-1' });
    expect(t.read).toHaveBeenCalledTimes(1);
    expect(t.read).toHaveBeenCalledWith('RD_FILES_LINK_RETENTION', [7, 'attachment-1'], db, undefined, undefined, { systemActor: true, ...holding });
  });

  it('denies user and company+holding units for 123/124 and systemActor escalation on 122 without transport', () => {
    for (const unit of [userUnit, scopedUnit]) {
      const repo = repository(db, unit);
      throwsScope(() => call(repo, 'readAttachments123', { attachmentId: 'attachment-1' }));
      throwsScope(() => call(repo, 'readAttachmentLinks124', { now: 7, attachmentId: 'attachment-1' }));
      throwsScope(() => call(repo, 'readAttachments122', { attachmentId: 'attachment-1', ...holding, systemActor: true }));
    }
    expectNoTransport();
  });

  it('legitimate 122 user read keeps the unit company, actor and holding scope', async () => {
    const repo = repository(db, userUnit);
    await call(repo, 'readAttachments122', { attachmentId: 'attachment-1' });
    expect(t.read).toHaveBeenCalledTimes(1);
    expect(t.read).toHaveBeenCalledWith('RD_FILES_SOURCE_STATE', ['attachment-1'], db, 'company-1', { userId: 'user-1', assignmentId: 'assignment-1' }, holding);
  });
});

describe('scan reads', () => {
  it('dispatches systemActor reads with the unit holding pair on a holding-only system unit', async () => {
    const repo = repository(db, systemUnit);
    await call(repo, 'readAttachments107', { attachment_id: 'attachment-1', ...holding, systemActor: true });
    await call(repo, 'readAttachmentScanAttempts106', { now: 1, arg2: 2, lease: 'lease-1', arg4: null, arg5: null, ...holding, systemActor: true });
    expect(t.read).toHaveBeenCalledTimes(2);
    const [star, claim] = t.read.mock.calls as unknown[][];
    expect(star![0]).toBe('RD_FILES_ATTACHMENT_STAR');
    expect(star![1]).toEqual(['attachment-1']);
    expect(star![2]).toBe(db);
    expect(star![3]).toBeUndefined();
    expect(star![4]).toBeUndefined();
    expect(star![5]).toEqual({ systemActor: true, ...holding });
    expect(claim![0]).toBe('RD_FILES_CLAIM_LEGACY_SCAN');
    expect(claim![1]).toEqual([1, 2, 'lease-1', null]);
    expect(claim![2]).toBe(db);
    expect(claim![3]).toBeUndefined();
    expect(claim![4]).toBeUndefined();
    expect(claim![5]).toEqual({ systemActor: true, ...holding });
  });

  it('dispatches scoped reads with company, unit actor and unit holding', async () => {
    const repo = repository(db, userUnit);
    await call(repo, 'readAttachments107', { attachment_id: 'attachment-1' });
    const a = t.read.mock.calls[0]!;
    expect(a[0]).toBe('RD_FILES_ATTACHMENT_STAR');
    expect(a[2]).toBe(db);
    expect(a[3]).toBe('company-1');
    expect(a[4]).toEqual({ userId: 'user-1', assignmentId: 'assignment-1' });
    expect(a[5]).toEqual(holding);
    reset();
    const scoped = repository(db, scopedUnit);
    await call(scoped, 'readAttachmentScanAttempts106', { now: 1, arg2: 2, lease: 'lease-1', arg4: null, arg5: null });
    const b = t.read.mock.calls[0]!;
    expect(b[0]).toBe('RD_FILES_CLAIM_LEGACY_SCAN');
    expect(b[3]).toBe('company-1');
    expect(b[4]).toBeUndefined();
    expect(b[5]).toEqual(holding);
  });

  it('prefers explicit holding facts over the unit holding on a company-only unit', async () => {
    const repo = repository(db, companyUnit);
    await call(repo, 'readAttachments107', { attachment_id: 'attachment-1', holdingId: 'holding-2', holdingSlug: 'holding-2-slug' });
    const a = t.read.mock.calls[0]!;
    expect(a[3]).toBe('company-1');
    expect(a[5]).toEqual({ holdingId: 'holding-2', holdingSlug: 'holding-2-slug' });
    reset();
    await call(repo, 'readAttachments107', { attachment_id: 'attachment-1', holdingId: 'holding-2' });
    const b = t.read.mock.calls[0]!;
    expect(b[5]).toEqual({ holdingId: 'holding-2', holdingSlug: undefined });
  });

  it('characterizes the unitless scan read passthrough at this layer', async () => {
    const repo = repository(db);
    await call(repo, 'readAttachments107', { attachment_id: 'attachment-1' });
    const a = t.read.mock.calls[0]!;
    expect(a[0]).toBe('RD_FILES_ATTACHMENT_STAR');
    expect(a[2]).toBe(db);
    expect(a[3]).toBeUndefined();
    expect(a[4]).toBeUndefined();
    expect(a[5]).toBeUndefined();
  });

  const readCalls: Array<[string, (repo: Repo, facts: Record<string, unknown>) => unknown]> = [
    ['RD_FILES_ATTACHMENT_STAR', (repo, f) => call(repo, 'readAttachments107', { attachment_id: 'attachment-1', ...f })],
    ['RD_FILES_CLAIM_LEGACY_SCAN', (repo, f) => call(repo, 'readAttachmentScanAttempts106', { now: 1, arg2: 2, lease: 'lease-1', arg4: null, arg5: null, ...f })],
  ];
  const readDenies: Array<[string, Parameters<typeof repository>[1], Record<string, unknown>]> = [
    ['holding-only unit without company', systemUnit, {}],
    ['unitless unit with explicit holding facts', {}, { ...holding }],
    ['actor-only unit with explicit holding facts', { userId: 'user-1', assignmentId: 'assignment-1' }, { ...holding }],
    ['user unit with systemActor', userUnit, { ...holding, systemActor: true }],
    ['holdingless unit with systemActor', {}, { ...holding, systemActor: true }],
  ];
  it.each(readDenies)('denies %s scan reads before the read transport', (_name, unit, facts) => {
    const repo = repository(db, unit);
    for (const [, run] of readCalls) throwsScope(() => run(repo, facts));
    expect(t.read).not.toHaveBeenCalled();
  });

  it('denies mismatched explicit holding facts on scan reads at the guard layer', () => {
    const repo = repository(db, userUnit);
    for (const [, run] of readCalls) {
      throwsScope(() => run(repo, { holdingId: 'holding-2' }));
      throwsScope(() => run(repo, { holdingSlug: 'holding-2-slug' }));
    }
    expectNoTransport();
  });
});

describe('scan writes', () => {
  const scanWrites: Array<[string, string, Record<string, unknown>, unknown[]]> = [
    ['SR_033', 'legacyScanMark', { sourceId: 'source-1' }, ['source-1']],
    ['SR_034', 'stepAttachmentScanAttempts109', { engine: 'engine-1', signature: null, definitionUpdatedAt: 10, arg4: 4, id: 'id-1', lease: 'lease-1' }, ['engine-1', null, 10, 4, 'id-1', 'lease-1']],
    ['SR_035', 'stepAttachments110', { detected: 'image/png', arg2: 2, definitionUpdatedAt: 10, id: 'id-1' }, ['image/png', 2, 10, 'id-1']],
    ['SR_036', 'stepAttachmentEvents111', { arg1: 'event-1', company_id: 'company-1', id: 'id-1', arg4: 'system:jobs', arg5: 'scan.malware_rejected', arg6: 'detail-1', arg7: 7 }, ['event-1', 'company-1', 'id-1', 'system:jobs', 'scan.malware_rejected', 'detail-1', 7]],
    ['SR_037', 'stepAttachmentScanAttempts112', { engine: 'engine-1', definitionUpdatedAt: 10, completed: 20, id: 'id-1', lease: 'lease-1' }, ['engine-1', 10, 20, 'id-1', 'lease-1']],
    ['SR_038', 'stepAttachments113', { detected: 'image/png', completed: 20, definitionUpdatedAt: 10, previewKey: null, arg5: null, previewChecksum: null, arg7: null, id: 'id-1' }, ['image/png', 20, 10, null, null, null, null, 'id-1']],
    ['SR_039', 'stepUploadIntents114', { completed: 20, upload_id: 'upload-1' }, [20, 'upload-1']],
    ['SR_040', 'stepAttachmentLinks115', { arg1: 1, upload_id: 'upload-1' }, [1, 'upload-1']],
    ['SR_041', 'stepAttachmentEvents116', { arg1: 'event-1', company_id: 'company-1', id: 'id-1', arg4: 'system:jobs', arg5: 'scan.available', arg6: 'detail-1', completed: 20 }, ['event-1', 'company-1', 'id-1', 'system:jobs', 'scan.available', 'detail-1', 20]],
    ['SR_042', 'stepAttachmentStorageLedger117', { arg1: 'ledger-1', company_id: 'company-1', id: 'id-1', previewKey: 'preview-key', byteLength: 10, completed: 20 }, ['ledger-1', 'company-1', 'id-1', 'preview-key', 10, 20]],
    ['SR_043', 'stepAttachmentScanAttempts118', { code: 'code-1', completed: 20, id: 'id-1', lease: 'lease-1' }, ['code-1', 20, 'id-1', 'lease-1']],
    ['SR_044', 'stepAttachments119', { id: 'id-1' }, ['id-1']],
    ['SR_045', 'stepAttachmentEvents120', { arg1: 'event-1', company_id: 'company-1', id: 'id-1', arg4: 'system:jobs', arg5: 'scan.error', arg6: 'detail-1', completed: 20 }, ['event-1', 'company-1', 'id-1', 'system:jobs', 'scan.error', 'detail-1', 20]],
    ['SR_046', 'stepAttachmentScanAttempts121', { arg1: 'attempt-1', id: 'id-1', arg3: 3, arg4: 4 }, ['attempt-1', 'id-1', 3, 4]],
  ];

  const companyWrites = scanWrites.filter(([kind]) => ['SR_036', 'SR_041', 'SR_042', 'SR_045'].includes(kind));

  it.each(scanWrites)('%s stamps the system context without db on systemActor passthrough', (kind, method, facts, values) => {
    const repo = repository(db, systemUnit);
    call(repo, method, { ...facts, ...holding, systemActor: true });
    expect(t.write).toHaveBeenCalledWith(kind, values);
    const d = t.descriptors[0]!;
    const companyId = companyWrites.some(([k]) => k === kind) ? 'company-1' : undefined;
    expect(d.kind).toBe(kind);
    expect(d.contexts).toEqual([companyId ? { systemActor: true, ...holding, companyId } : { systemActor: true, ...holding }]);
    expect(Object.keys(d.contexts[0]!).sort()).toEqual(companyId ? ['companyId', 'holdingId', 'holdingSlug', 'systemActor'] : ['holdingId', 'holdingSlug', 'systemActor']);
    expect(d.contexts[0]).not.toHaveProperty('db');
    expect(d.first).not.toHaveBeenCalled();
    expect(d.run).not.toHaveBeenCalled();
    expect(d.all).not.toHaveBeenCalled();
  });

  it.each(companyWrites)('%s stamps non-default company-2 from company_id without db on the systemActor path', (kind, method, facts, values) => {
    const repo = repository(db, systemUnit);
    call(repo, method, { ...facts, company_id: 'company-2', ...holding, systemActor: true });
    expect(t.write).toHaveBeenCalledWith(kind, values.map((v, i) => i === 1 ? 'company-2' : v));
    const d = t.descriptors[0]!;
    expect(d.kind).toBe(kind);
    expect(d.contexts).toEqual([{ systemActor: true, ...holding, companyId: 'company-2' }]);
    expect(Object.keys(d.contexts[0]!).sort()).toEqual(['companyId', 'holdingId', 'holdingSlug', 'systemActor']);
    expect(d.contexts[0]).not.toHaveProperty('db');
    expect(d.first).not.toHaveBeenCalled();
    expect(d.run).not.toHaveBeenCalled();
    expect(d.all).not.toHaveBeenCalled();
  });

  it.each(companyWrites)('%s omits companyId for an empty company_id on the systemActor path', (kind, method, facts, values) => {
    const repo = repository(db, systemUnit);
    call(repo, method, { ...facts, company_id: '', ...holding, systemActor: true });
    expect(t.write).toHaveBeenCalledWith(kind, values.map((v, i) => i === 1 ? '' : v));
    const d = t.descriptors[0]!;
    expect(d.contexts).toEqual([{ systemActor: true, ...holding }]);
    expect(Object.keys(d.contexts[0]!).sort()).toEqual(['holdingId', 'holdingSlug', 'systemActor']);
    expect(d.contexts[0]).not.toHaveProperty('db');
  });

  it('SR_036 omits companyId for a non-string company_id on the systemActor path', () => {
    const repo = repository(db, systemUnit);
    call(repo, 'stepAttachmentEvents111', { arg1: 'event-1', company_id: 42, id: 'id-1', arg4: 'system:jobs', arg5: 'scan.malware_rejected', arg6: 'detail-1', arg7: 7, ...holding, systemActor: true });
    expect(t.write).toHaveBeenCalledWith('SR_036', ['event-1', 42, 'id-1', 'system:jobs', 'scan.malware_rejected', 'detail-1', 7]);
    const d = t.descriptors[0]!;
    expect(d.contexts).toEqual([{ systemActor: true, ...holding }]);
    expect(Object.keys(d.contexts[0]!).sort()).toEqual(['holdingId', 'holdingSlug', 'systemActor']);
    expect(d.contexts[0]).not.toHaveProperty('db');
  });

  it.each(companyWrites)('denies a non-unit company_id for %s on a scoped unit before any transport', (kind, method, facts) => {
    const repo = repository(db, userUnit);
    throwsScope(() => call(repo, method, { ...facts, company_id: 'company-2' }));
    expectNoTransport();
  });

  const scopedSample = scanWrites.filter(([kind]) => ['SR_033', 'SR_036', 'SR_041', 'SR_042', 'SR_044', 'SR_045', 'SR_046'].includes(kind));
  it.each(scopedSample)('%s stamps the scoped unit context on a company+holding user unit', (kind, method, facts, values) => {
    const repo = repository(db, userUnit);
    call(repo, method, facts);
    expect(t.write).toHaveBeenCalledWith(kind, values);
    const d = t.descriptors[0]!;
    expect(d.contexts).toEqual([{ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', ...holding }]);
    expect(Object.keys(d.contexts[0]!).sort()).toEqual(['assignmentId', 'companyId', 'holdingId', 'holdingSlug', 'userId']);
    expect(d.first).not.toHaveBeenCalled();
    expect(d.run).not.toHaveBeenCalled();
  });

  it('prefers explicit holding facts in the scoped context on a company-only unit', () => {
    const repo = repository(db, companyUnit);
    call(repo, 'stepAttachments119', { id: 'id-1', holdingId: 'holding-2', holdingSlug: 'holding-2-slug' });
    expect(t.write).toHaveBeenCalledWith('SR_044', ['id-1']);
    const d = t.descriptors[0]!;
    expect(d.contexts).toEqual([{ companyId: 'company-1', userId: undefined, assignmentId: undefined, holdingId: 'holding-2', holdingSlug: 'holding-2-slug' }]);
    expect(Object.keys(d.contexts[0]!).sort()).toEqual(['assignmentId', 'companyId', 'holdingId', 'holdingSlug', 'userId']);
  });

  const denySample = scanWrites.filter(([kind]) => ['SR_033', 'SR_036', 'SR_041', 'SR_042', 'SR_044', 'SR_045'].includes(kind));
  it.each(denySample)('denies holding-without-company %s after lazy creation without a write effect', (kind, method, facts) => {
    const repo = repository(db, systemUnit);
    throwsScope(() => call(repo, method, facts));
    expect(t.descriptors).toHaveLength(1);
    expect(t.descriptors[0]!.kind).toBe(kind);
    expectNoWriteEffect();
  });

  it('denies explicit holding facts and actor units without company on scan writes', () => {
    throwsScope(() => call(repository(db), 'stepAttachments119', { id: 'id-1', ...holding }));
    expect(t.descriptors).toHaveLength(1);
    expectNoWriteEffect();
    reset();
    throwsScope(() => call(repository(db, { userId: 'user-1', assignmentId: 'assignment-1' }), 'stepAttachments119', { id: 'id-1' }));
    expect(t.descriptors).toHaveLength(1);
    expectNoWriteEffect();
  });

  it('denies systemActor on a user unit without a write effect', () => {
    const repo = repository(db, userUnit);
    throwsScope(() => call(repo, 'stepAttachments119', { id: 'id-1', ...holding, systemActor: true }));
    expectNoWriteEffect();
  });

  it('denies mismatched explicit holding on a scan write at the guard layer', () => {
    const repo = repository(db, userUnit);
    throwsScope(() => call(repo, 'stepAttachments119', { id: 'id-1', holdingId: 'holding-2' }));
    expectNoTransport();
  });

  it('characterizes the unitless scan write passthrough at this layer', () => {
    const repo = repository(db);
    call(repo, 'legacyScanMark', { sourceId: 'source-1' });
    call(repo, 'stepAttachments119', { id: 'id-1' });
    expect(t.write).toHaveBeenCalledWith('SR_033', ['source-1']);
    expect(t.write).toHaveBeenCalledWith('SR_044', ['id-1']);
    expect(t.descriptors).toHaveLength(2);
    expectNoWriteEffect();
  });
});

describe('legacyScanGuard', () => {
  const guardFacts = { sourceId: 'source-1', jobId: 'job-1', lease: 'lease-1' };

  it('stamps {db} first and the scoped unit context second', () => {
    const repo = repository(db, userUnit);
    call(repo, 'legacyScanGuard', guardFacts);
    expect(t.write).toHaveBeenCalledWith('RD_FILES_ASSERT_LEGACY_SCAN', ['source-1', 'job-1', 'lease-1']);
    const d = t.descriptors[0]!;
    expect(d.contexts).toHaveLength(2);
    expect(Object.keys(d.contexts[0]!)).toEqual(['db']);
    expect(d.contexts[0]!.db).toBe(db);
    expect(d.contexts[1]).toEqual({ companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1', ...holding });
    expect(d.first).not.toHaveBeenCalled();
    expect(d.run).not.toHaveBeenCalled();
  });

  it('prefers explicit holding facts in the second context on a company-only unit', () => {
    const repo = repository(db, companyUnit);
    call(repo, 'legacyScanGuard', { ...guardFacts, holdingId: 'holding-2', holdingSlug: 'holding-2-slug' });
    const d = t.descriptors[0]!;
    expect(d.contexts).toHaveLength(2);
    expect(d.contexts[0]!.db).toBe(db);
    expect(d.contexts[1]).toEqual({ companyId: 'company-1', userId: undefined, assignmentId: undefined, holdingId: 'holding-2', holdingSlug: 'holding-2-slug' });
  });

  it('stamps a single system context with db on systemActor passthrough', () => {
    const repo = repository(db, systemUnit);
    call(repo, 'legacyScanGuard', { ...guardFacts, ...holding, systemActor: true });
    const d = t.descriptors[0]!;
    expect(d.contexts).toHaveLength(1);
    expect(d.contexts[0]!.db).toBe(db);
    expect(d.contexts[0]).toEqual({ db, systemActor: true, ...holding });
    expect(Object.keys(d.contexts[0]!).sort()).toEqual(['db', 'holdingId', 'holdingSlug', 'systemActor']);
    expect(d.first).not.toHaveBeenCalled();
    expect(d.run).not.toHaveBeenCalled();
  });

  it('characterizes the unitless passthrough with only the {db} context at this layer', () => {
    const repo = repository(db);
    call(repo, 'legacyScanGuard', guardFacts);
    const d = t.descriptors[0]!;
    expect(d.contexts).toHaveLength(1);
    expect(Object.keys(d.contexts[0]!)).toEqual(['db']);
    expect(d.contexts[0]!.db).toBe(db);
    expect(d.first).not.toHaveBeenCalled();
    expect(d.run).not.toHaveBeenCalled();
  });

  it('denies holding-without-company after the {db} context without a second context', () => {
    throwsScope(() => call(repository(db, systemUnit), 'legacyScanGuard', guardFacts));
    let d = t.descriptors[0]!;
    expect(d.contexts).toHaveLength(1);
    expect(Object.keys(d.contexts[0]!)).toEqual(['db']);
    expect(d.contexts[0]!.db).toBe(db);
    expect(d.first).not.toHaveBeenCalled();
    expect(d.run).not.toHaveBeenCalled();
    reset();
    throwsScope(() => call(repository(db), 'legacyScanGuard', { ...guardFacts, ...holding }));
    d = t.descriptors[0]!;
    expect(d.contexts).toHaveLength(1);
    expect(Object.keys(d.contexts[0]!)).toEqual(['db']);
    expect(d.first).not.toHaveBeenCalled();
    expect(d.run).not.toHaveBeenCalled();
  });

  it('denies systemActor on a user unit without any context', () => {
    const repo = repository(db, userUnit);
    throwsScope(() => call(repo, 'legacyScanGuard', { ...guardFacts, ...holding, systemActor: true }));
    expectNoWriteEffect();
  });
});

describe('adapter atomic reserve transaction branches', () => {
  const setRow = {
    id: 'set-1', company_id: 'company-1', branch_id: null, department_id: null,
    target_type: 'customer_access_binding', target_id: 'binding-1', purpose_key: 'customer_support_evidence',
    component_kind: 'action', component_ref: null, expected_target_version: 1, version: 1,
    classification: 'confidential', state: 'draft', max_files: 10,
  };
  const recordedRow = {
    attachment_set_id: 'set-1', attachment_link_id: 'link-1', original_name: 'a.png',
    media_type: 'image/png', declared_bytes: 10, caption: null, supersedes_link_id: null, expires_at: 123,
  };
  const reserveInput = { filename: 'a.png', mediaType: 'image/png', bytes: 10 };
  const actor = (): WorkContext => ({
    userId: 'user-1', name: 'Owner', email: 'owner@example.test', assignmentId: 'assignment-1',
    role: 'holding_owner', companyId: 'company-1', branchId: null, departmentId: null,
    holdingId: 'holding-1', holdingSlug: 'holding-1', holdingName: 'Holding',
    scope: { kind: 'holding', holdingId: 'holding-1', holdingSlug: 'holding-1', holdingName: 'Holding', companyId: 'company-1' },
    assignmentScope: 'holding', inherited: false, modules: ['operations'], assignments: [], workspaces: [],
  }) as unknown as WorkContext;
  const stmt = () => {
    const s = {
      bind: vi.fn(function () { return s; }),
      first: vi.fn(async () => null),
      all: vi.fn(async () => ({ results: [] as unknown[] })),
      run: vi.fn(async () => ({ results: [] as unknown[], success: true, meta: { changes: 0, duration: 0 } })),
      raw: vi.fn(async () => [] as unknown[]),
    };
    return s;
  };
  const plainTx = () => ({
    prepare: vi.fn(() => stmt()),
    batch: vi.fn(async (_s: unknown[]) => [] as unknown[]),
    exec: vi.fn(async () => ({ count: 0, duration: 0 })),
  });
  const fresh = () => {
    const tx = plainTx();
    const db = { ...plainTx(), transaction: vi.fn(async (action: (tx: unknown) => Promise<unknown>, _o?: unknown) => action(tx)) };
    return { db, tx };
  };
  const readsOf = (kind: string) => (t.read.mock.calls as unknown[][]).filter(c => c[0] === kind);
  const reserveReplay = (database: SqlDatabase) =>
    reserveAttachmentFile(database, actor(), 'set-1', reserveInput, 'reserve-key-1');
  const mintOwned = async (run: (tx: SqlDatabase) => Promise<void>) => {
    const client = { query: vi.fn(async (_sql: string) => ({ rows: [] as unknown[] })), release: vi.fn() };
    const pool = { connect: vi.fn(async () => client), end: vi.fn(async () => undefined) };
    const pg = new PostgresDatabase({} as never);
    (pg as unknown as { pool: unknown }).pool = pool;
    try { await pg.transaction(run); } finally { await pg.close().catch(() => undefined); }
    return client;
  };

  const financeKinds: string[] = [];
  beforeEach(() => {
    vi.stubEnv('ERPX_ATTACHMENTS_V2', 'true');
    vi.stubEnv('ERPX_ATTACHMENT_UPLOAD_FREEZE', 'false');
    financeKinds.length = 0;
    vi.stubEnv('ERPX_NATIVE_FINANCE_READ_CONFIG', JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44992',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'holding-1', holdingId: 'holding-1', companyId: 'company-1' }],
    }));
    setNativeFinanceReadTransportForTest(async (_url, init) => {
      const body = JSON.parse(String(init.body)) as { kind: string; values?: unknown[] };
      financeKinds.push(body.kind);
      return new Response(JSON.stringify({ data: { statements: [{ sql: 'SELECT 1 AS row', values: body.values ?? [] }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
    });
    policy.authorize.mockClear();
    policy.sessions.length = 0;
    policy.authorize.mockResolvedValue({ companyId: 'company-1', branchId: null, departmentId: null, version: 1, editable: true });
    t.read.mockImplementation((async (kind: unknown) => {
      if (kind === 'RD_FILES_SET_BY_ID') return setRow;
      if (kind === 'RD_FILES_UPLOAD_INTENT_LINK') return recordedRow;
      if (typeof kind === 'string' && kind.startsWith('RD_FILES_FIELD_')) return { marker: false, scoped: true };
      return { id: 'row-1' };
    }) as never);
  });
  afterEach(() => {
    setNativeFinanceReadTransportForTest(async () => { throw new Error('finance read transport not stubbed'); });
    vi.unstubAllEnvs();
  });

  it('fresh transactional db receives the reserve sessionLockKey as attachment-reserve sessionLock and runs the action on the tx unit', async () => {
    const { db, tx } = fresh();
    const result = await reserveReplay(db as unknown as SqlDatabase);
    expect(db.transaction).toHaveBeenCalledTimes(1);
    expect(db.transaction.mock.calls[0]![1]).toEqual({ sessionLock: { namespace: 'attachment-reserve', key: 'company-1' } });
    expect(result).toMatchObject({ attachmentLinkId: 'link-1', expiresAt: 123 });
    expect(result.uploadIntentId).toMatch(/^attachment-upload-[0-9a-f]{32}$/);
    const advisory = readsOf('RD_FILES_ADVISORY');
    expect(advisory).toHaveLength(1);
    expect(advisory[0]![1]).toEqual(['attachment-reserve:company-1']);
    expect(advisory[0]![2]).toBe(tx);
    const setReads = readsOf('RD_FILES_SET_BY_ID');
    expect(setReads).toHaveLength(2);
    expect(setReads[0]![2]).toBe(db);
    expect(setReads[1]![2]).toBe(tx);
    expect(policy.authorize).toHaveBeenCalledTimes(2);
    expect(policy.authorize.mock.calls[0]![0]).toBe(db);
    expect(policy.authorize.mock.calls[1]![0]).toBe(tx);
    expect(policy.authorize.mock.calls[1]![4]).toBe('read');
  });

  it('owned transaction runs the reserve action on its existing context with no db.transaction call and no nested BEGIN', async () => {
    let ownedTx: SqlDatabase | undefined;
    let owned = false;
    let result: Awaited<ReturnType<typeof reserveAttachmentFile>> | undefined;
    const client = await mintOwned(async tx => {
      ownedTx = tx;
      owned = isOwnedTransactionDatabase(tx);
      result = await reserveReplay(tx);
    });
    expect(owned).toBe(true);
    expect((ownedTx as unknown as { transaction?: unknown }).transaction).toBeUndefined();
    expect(result).toMatchObject({ attachmentLinkId: 'link-1', expiresAt: 123 });
    const begins = client.query.mock.calls.filter(c => String(c[0]).startsWith('BEGIN'));
    expect(begins).toHaveLength(1);
    const advisory = readsOf('RD_FILES_ADVISORY');
    expect(advisory).toHaveLength(1);
    expect(advisory[0]![1]).toEqual(['attachment-reserve:company-1']);
    expect(advisory[0]![2]).toBe(ownedTx);
    expect(policy.authorize).toHaveBeenCalledTimes(2);
    expect(policy.authorize.mock.calls[0]![0]).toBe(ownedTx);
    expect(policy.authorize.mock.calls[1]![0]).toBe(ownedTx);
    const setReads = readsOf('RD_FILES_SET_BY_ID');
    expect(setReads).toHaveLength(2);
    for (const read of setReads) expect(read[2]).toBe(ownedTx);
  });

  it('plain non-owned db hard-fails the reserve sessionLockKey before the atomic action runs', async () => {
    const plain = plainTx();
    await expect(reserveReplay(plain as unknown as SqlDatabase)).rejects.toMatchObject({
      status: 503, code: 'ATTACHMENT_RESERVE_TRANSACTION_REQUIRED',
    });
    expect(readsOf('RD_FILES_ADVISORY')).toHaveLength(0);
    expect(readsOf('RD_FILES_UPLOAD_INTENT_LINK')).toHaveLength(1);
    expect(policy.authorize).toHaveBeenCalledTimes(1);
  });

  it('portal command guard rejects a plain db before source locks or assertion', async () => {
    const plain = plainTx();
    const request = { sourceLocks: vi.fn((_tx: SqlDatabase): SqlStatement[] => []), assertCurrent: vi.fn(async (_tx: SqlDatabase) => undefined) };
    await expect(portalAttachmentCommandForRequest(
      plain as unknown as SqlDatabase, actor(),
      { kind: 'reserve', setId: 'set-1', input: reserveInput, key: 'portal-key-1' }, request,
    )).rejects.toMatchObject({ status: 503, code: 'ATTACHMENT_REQUEST_TRANSACTION_REQUIRED' });
    expect(request.sourceLocks).not.toHaveBeenCalled();
    expect(request.assertCurrent).not.toHaveBeenCalled();
    expect(t.read).not.toHaveBeenCalled();
  });

  it('portal command guard rejects an owned transaction before source locks or assertion', async () => {
    const request = { sourceLocks: vi.fn((_tx: SqlDatabase): SqlStatement[] => []), assertCurrent: vi.fn(async (_tx: SqlDatabase) => undefined) };
    await mintOwned(async tx => {
      await expect(portalAttachmentCommandForRequest(
        tx, actor(),
        { kind: 'reserve', setId: 'set-1', input: reserveInput, key: 'portal-key-1' }, request,
      )).rejects.toMatchObject({ status: 503, code: 'ATTACHMENT_REQUEST_TRANSACTION_REQUIRED' });
    });
    expect(request.sourceLocks).not.toHaveBeenCalled();
    expect(request.assertCurrent).not.toHaveBeenCalled();
    expect(readsOf('RD_FILES_SET_BY_ID')).toHaveLength(0);
  });

  it('portal command on a fresh transactional db enters its request boundary once inside the session-locked transaction', async () => {
    const { db, tx } = fresh();
    const request = { sourceLocks: vi.fn((_tx: SqlDatabase): SqlStatement[] => []), assertCurrent: vi.fn(async (_tx: SqlDatabase) => undefined) };
    const result = await portalAttachmentCommandForRequest(
      db as unknown as SqlDatabase, actor(),
      { kind: 'reserve', setId: 'set-1', input: reserveInput, key: 'portal-key-1' }, request,
    );
    expect(result).toMatchObject({ attachmentLinkId: 'link-1', expiresAt: 123 });
    expect(db.transaction).toHaveBeenCalledTimes(1);
    expect(db.transaction.mock.calls[0]![1]).toEqual({ sessionLock: { namespace: 'attachment-reserve', key: 'company-1' } });
    expect(request.sourceLocks).toHaveBeenCalledTimes(1);
    expect(request.sourceLocks.mock.calls[0]![0]).toBe(tx);
    expect(request.assertCurrent).toHaveBeenCalledTimes(2);
    for (const call of request.assertCurrent.mock.calls) expect(call[0]).toBe(tx);
    expect((request as unknown as Record<string, unknown>).entered).toBeUndefined();
    const advisory = readsOf('RD_FILES_ADVISORY');
    expect(advisory).toHaveLength(1);
    expect(advisory[0]![2]).toBe(tx);
    expect(financeKinds).toEqual(['finance_lock_book_projection_immediate', 'finance_lock_book_projection_deferred', 'finance_lock_all_constraints_immediate']);
  });

  it('reserve threads one CRM preflight session from the outer authorize into the owned transaction', async () => {
    const { db } = fresh();
    await reserveReplay(db as unknown as SqlDatabase);
    expect(policy.sessions).toHaveLength(1);
    expect(policy.authorize).toHaveBeenCalledTimes(2);
    for (const call of policy.authorize.mock.calls) {
      expect(call[5]).toBeNull();
      expect(call[6]).toBe(policy.sessions[0]);
    }
  });

  it('separate reserve units never share a CRM preflight session', async () => {
    const first = fresh();
    const second = fresh();
    await reserveReplay(first.db as unknown as SqlDatabase);
    await reserveReplay(second.db as unknown as SqlDatabase);
    expect(policy.sessions).toHaveLength(2);
    expect(policy.sessions[0]).not.toBe(policy.sessions[1]);
    expect(policy.authorize.mock.calls[0]![6]).toBe(policy.sessions[0]);
    expect(policy.authorize.mock.calls[2]![6]).toBe(policy.sessions[1]);
  });

  it('owned transaction reserve creates one session and reuses it for both authorizes', async () => {
    await mintOwned(async tx => { await reserveReplay(tx); });
    expect(policy.sessions).toHaveLength(1);
    expect(policy.authorize).toHaveBeenCalledTimes(2);
    for (const call of policy.authorize.mock.calls) expect(call[6]).toBe(policy.sessions[0]);
  });
});

describe('attachment access events SR_013/014/015 (srfix39)', () => {
  const accessCases: Array<[string, string, Record<string, unknown>, unknown[]]> = [
    ['SR_013', 'writeAttachmentAccessEvents41', { arg1: 'event-1', companyId: 'company-1', attachment_id: 'att-1', linkId: 'link-1', userId: 'user-1', arg6: 7 }, ['event-1', 'company-1', 'att-1', 'link-1', 'user-1', 7, 'att-1']],
    ['SR_014', 'writeAttachmentAccessEvents43', { arg1: 'event-1', companyId: 'company-1', attachment_id: 'att-1', linkId: 'link-1', userId: 'user-1', variant: 'original', arg7: 7 }, ['event-1', 'company-1', 'att-1', 'link-1', 'user-1', 'original', 7]],
    ['SR_015', 'writeAttachmentAccessEvents44', { arg1: 'event-1', companyId: 'company-1', attachment_id: 'att-1', linkId: 'link-1', userId: 'user-1', variant: 'preview', arg7: 'ACCESS_DENIED', arg8: 7 }, ['event-1', 'company-1', 'att-1', 'link-1', 'user-1', 'preview', 'ACCESS_DENIED', 7]],
  ];
  it.each(accessCases)('%s stamps real actor, company and holding context and runs once', async (kind, method, facts, values) => {
    const repo = repository(db, userUnit);
    await call(repo, method, facts);
    expect(t.write).toHaveBeenCalledWith(kind, values);
    const d = t.descriptors[0]!;
    expect(d.contexts).toEqual([{ db, companyId: 'company-1', ...holding, userId: 'user-1', assignmentId: 'assignment-1' }]);
    expect(d.run).toHaveBeenCalledTimes(1);
  });
  const noActorUnits: Array<[string, Parameters<typeof repository>[1]]> = [
    ['holding-only system unit', systemUnit],
    ['company-only unit', companyUnit],
    ['company+holding unit', scopedUnit],
    ['holdingless unit', {}],
    ['unitless unit', undefined],
  ];
  it.each(accessCases.flatMap(([kind, method, facts]) => noActorUnits.map(([name, unit]) => [kind, name, method, facts, unit] as const)))('%s denies %s before any transport', (_kind, _name, method, facts, unit) => {
    const repo = repository(db, unit);
    throwsScope(() => call(repo, method, facts));
    expectNoTransport();
  });
  it.each(accessCases)('%s denies cross-company and cross-user facts before any transport', (_kind, method, facts) => {
    const repo = repository(db, userUnit);
    throwsScope(() => call(repo, method, { ...facts, companyId: 'company-2' }));
    throwsScope(() => call(repo, method, { ...facts, userId: 'user-2' }));
    throwsScope(() => call(repo, method, { ...facts, companyId: '' }));
    expectNoTransport();
  });
  it.each(accessCases)('%s on an actor-only unit forwards the facts company without a holding', async (_kind, method, facts) => {
    const repo = repository(db, { userId: 'user-1', assignmentId: 'assignment-1' });
    await call(repo, method, facts);
    const d = t.descriptors[0]!;
    expect(d.contexts).toEqual([{ db, companyId: 'company-1', userId: 'user-1', assignmentId: 'assignment-1' }]);
    expect(d.contexts[0]).not.toHaveProperty('systemActor');
    expect(d.run).toHaveBeenCalledTimes(1);
  });
});
