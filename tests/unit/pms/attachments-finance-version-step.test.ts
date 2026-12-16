import { readFile } from 'node:fs/promises';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// The PMS plan transport posts through the platform nativeRequest; stub it so
// the real transport validation runs without HTTP (same pattern as
// native-pms-guard-context.test.ts).
const nativeRequestMock = vi.hoisted(() => ({ request: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest: nativeRequestMock.request }));

import { FinanceAttachmentPmsFacts } from '../../../modules/pms/server/src/adapters/attachments-finance-facts';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

// Exact retired UPDATE bytes per closed kind (rendered from the pre-retirement
// interpolated template); the Rust registry test pins the same strings.
const SQL_BY_KIND: Record<string, string> = {
  pms_wr_attachment_version_step_room_type: "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='room_type'",
  pms_wr_attachment_version_step_guest: "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='guest'",
  pms_wr_attachment_version_step_reservation: "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='reservation'",
  pms_wr_attachment_version_step_stay: "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='stay'",
  pms_wr_attachment_version_step_task: "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='task'",
  pms_wr_attachment_version_step_lost: "UPDATE pms_records SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='lost'",
  pms_wr_attachment_version_step_property: 'UPDATE pms_properties SET version=version+1,updated_at=? WHERE id=? AND version=?',
};
const KIND_BY_TARGET: Record<string, string> = {
  pms_room_type: 'pms_wr_attachment_version_step_room_type',
  pms_guest: 'pms_wr_attachment_version_step_guest',
  pms_reservation: 'pms_wr_attachment_version_step_reservation',
  pms_stay: 'pms_wr_attachment_version_step_stay',
  pms_task: 'pms_wr_attachment_version_step_task',
  pms_lost_property: 'pms_wr_attachment_version_step_lost',
  pms_property: 'pms_wr_attachment_version_step_property',
};
const STEP_RESULT = { results: [], success: true, meta: { changes: 1, duration: 0 } };

type Step = SqlDatabase['prepare'] extends never ? never : ReturnType<ReturnType<typeof FinanceAttachmentPmsFacts>['versionStep']>;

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
        async run() { return STEP_RESULT; },
        async first() { return null; },
        async all() { return STEP_RESULT; },
        async raw() { return []; },
      };
      return statement;
    },
    async batch(statements: Array<{ sql?: unknown; database?: unknown }>) {
      if (statements.some(s => typeof s.sql !== 'string' || s.database !== db)) throw new Error('CROSS_DATABASE_TRANSACTION');
      return statements.map(() => STEP_RESULT);
    },
    async exec() { return { count: 0, duration: 0 }; },
  };
  return db;
}

const asDb = (db: ReturnType<typeof fakeDb>) => db as unknown as SqlDatabase;
const asStep = (step: unknown) => step as Step & { __nativeWrite?: boolean; withContext(next: Record<string, unknown>): unknown };

const bodies: Array<Record<string, unknown>> = [];
const urls: string[] = [];
const originalConfig = process.env.ERPX_NATIVE_PMS_CONFIG;

beforeEach(() => {
  bodies.length = 0;
  urls.length = 0;
  process.env.ERPX_NATIVE_PMS_CONFIG = JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44998',
    timeoutMs: 1_000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
  });
  nativeRequestMock.request.mockReset();
  nativeRequestMock.request.mockImplementation(async (url: unknown, init: { body?: string }) => {
    urls.push(String(url));
    const body = JSON.parse(String(init?.body)) as { kind?: string; values?: unknown[] };
    bodies.push(body as Record<string, unknown>);
    const sql = SQL_BY_KIND[body.kind ?? ''];
    if (!sql) return new Response(JSON.stringify({ error: { code: 'MALFORMED', message: 'unknown kind' } }), { status: 400, headers: { 'content-type': 'application/json' } });
    return new Response(JSON.stringify({ data: { statements: [{ sql, values: body.values ?? [] }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
  });
});
afterEach(() => {
  if (originalConfig === undefined) delete process.env.ERPX_NATIVE_PMS_CONFIG;
  else process.env.ERPX_NATIVE_PMS_CONFIG = originalConfig;
});

describe('FinanceAttachmentPmsFacts versionStep native write', () => {
  it('returns null synchronously for unsupported targets without touching the db', () => {
    const db = fakeDb('factory');
    const facts = FinanceAttachmentPmsFacts(asDb(db));
    expect(facts.versionStep('finance_journal', 'row-1', 3, 1000)).toBeNull();
    expect(facts.versionStep('pms_room', 'row-1', 3, 1000)).toBeNull();
    expect(db.prepared).toEqual([]);
    expect(bodies).toEqual([]);
  });

  it.each(Object.entries(KIND_BY_TARGET))('plans the exact retired UPDATE for %s and runs it on the factory db', async (targetType, kind) => {
    const db = fakeDb('factory');
    const facts = FinanceAttachmentPmsFacts(asDb(db));
    const step = asStep(facts.versionStep(targetType, 'target-row', 7, 1_700_000_000_000));
    expect(step).not.toBeNull();
    expect(step.__nativeWrite).toBe(true);
    // Descriptor carries no SQL and prepares nothing until run().
    expect(typeof (step as unknown as { sql?: unknown }).sql).not.toBe('string');
    expect(db.prepared).toEqual([]);
    const result = await (step as unknown as { run(): Promise<{ meta: { changes: number } }> }).run();
    expect(result.meta.changes).toBe(1);
    expect(bodies).toEqual([{ kind, values: [1_700_000_000_000, 'target-row', 7] }]);
    expect(urls[0]).toContain('/pms/command-plan');
    expect(db.prepared).toEqual([{ sql: SQL_BY_KIND[kind], values: [1_700_000_000_000, 'target-row', 7] }]);
  });

  it('executes on the withContext db when the batch resolver supplies one', async () => {
    const factory = fakeDb('factory');
    const caller = fakeDb('caller');
    const facts = FinanceAttachmentPmsFacts(asDb(factory));
    const step = asStep(facts.versionStep('pms_stay', 'stay-1', 2, 42))!;
    await (step.withContext({ db: asDb(caller), companyId: 'company-1', key: 'cmd-1', now: 42 }) as { run(): Promise<unknown> }).run();
    expect(factory.prepared).toEqual([]);
    expect(caller.prepared).toEqual([{ sql: SQL_BY_KIND.pms_wr_attachment_version_step_stay, values: [42, 'stay-1', 2] }]);
  });

  it('fails closed with no TS SQL when the native transport is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_PMS_CONFIG;
    const db = fakeDb('factory');
    const facts = FinanceAttachmentPmsFacts(asDb(db));
    const step = asStep(facts.versionStep('pms_property', 'prop-1', 1, 99))!;
    await expect((step as unknown as { run(): Promise<unknown> }).run()).rejects.toMatchObject({ status: 503, code: 'PMS_NATIVE_READ_UNAVAILABLE' });
    expect(db.prepared).toEqual([]);
    expect(nativeRequestMock.request).not.toHaveBeenCalled();
  });

  it('bind appends positional values to the planned request', async () => {
    const db = fakeDb('factory');
    const facts = FinanceAttachmentPmsFacts(asDb(db));
    const step = asStep(facts.versionStep('pms_guest', 'guest-1', 5, 7))! as unknown as { bind(...v: unknown[]): { run(): Promise<unknown> } };
    await step.bind().run();
    expect(bodies).toEqual([{ kind: 'pms_wr_attachment_version_step_guest', values: [7, 'guest-1', 5] }]);
  });
});

describe('attachments-finance-facts TS SQL retirement', () => {
  it('contains no UPDATE literal and never prepares SQL in TS', async () => {
    const source = await readFile(new URL('../../../modules/pms/server/src/adapters/attachments-finance-facts.ts', import.meta.url), 'utf8');
    expect(source).not.toMatch(/`UPDATE|"UPDATE|'UPDATE|\.prepare\(/);
    expect(source).not.toContain('db.prepare');
    expect(source).not.toContain('versionDescriptors');
    for (const kind of Object.values(KIND_BY_TARGET)) expect(source).toContain(kind);
  });

  it('pins every retired UPDATE byte string in the Rust write registry', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    for (const [kind, sql] of Object.entries(SQL_BY_KIND)) {
      expect(rust).toContain(`"${kind}"`);
      expect(rust).toContain(`"${sql}"`);
    }
    expect(rust).toContain('pub fn write_statement');
  });
});
