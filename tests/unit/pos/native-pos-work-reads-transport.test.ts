import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
vi.mock('server-only', () => ({}));
import { nativePosAll } from '../../../modules/pos/server/src/adapters/native-owner-write';
import { posOwnerConfig, startNativeTransport, type NativeTransport } from '../../support/native-transport/server';

const previous = process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
let server: NativeTransport;

beforeEach(async () => {
  server = await startNativeTransport();
});

afterEach(async () => {
  await server.close();
  if (previous === undefined) delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
  else process.env.ERPX_NATIVE_POS_OWNER_CONFIG = previous;
});

function mockDb(seen: { sql?: string; values?: unknown[] }, rows: unknown[] = []) {
  return {
    prepare: (sql: string) => ({
      bind: (...values: unknown[]) => {
        seen.sql = sql;
        seen.values = values;
        return { all: async () => ({ results: rows, success: true, meta: { changes: 0, duration: 0 } }) };
      },
    }),
  };
}

describe('native POS approval-queue read facade', () => {
  it('fetches the owner statement and binds values on the caller database', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    server.enqueueJson({ data: { sql: "SELECT * FROM pos_jobs WHERE company_id=? AND state='exception'", values: ['company'] } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const rows = [{ id: 'job-exc' }];
    const result = await nativePosAll(mockDb(seen, rows) as never, 'company', 'pos_readposjobs1_245', ['company']);
    expect(result).toEqual(rows);
    expect(server.requests).toHaveLength(1);
    const [request] = server.requests;
    expect(request!.url).toBe('/api/v1/companies/company/pos/owner-write');
    expect(request!.headers.host).toBe(new URL(server.baseUrl).host);
    expect(request!.method).toBe('POST');
    expect(request!.headers['x-erpx-context-company']).toBe('company');
    expect(request!.headers['idempotency-key']).toMatch(/^[0-9a-f-]{36}$/);
    expect(request!.json()).toEqual({ company: 'company', kind: 'pos_readposjobs1_245', values: ['company'] });
    expect(seen.sql).toBe("SELECT * FROM pos_jobs WHERE company_id=? AND state='exception'");
    expect(seen.values).toEqual(['company']);
  });

  it('binds branch scope and independence filters positionally for queue reads', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const statement = "SELECT * FROM pos_refunds WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND state='requested' AND requested_by<>?";
    server.enqueueJson({ data: { sql: statement, values: ['company', 'branch', 'branch', 'bob'] } });
    const seen: { sql?: string; values?: unknown[] } = {};
    await nativePosAll(mockDb(seen) as never, 'company', 'pos_readposrefunds3_230', ['company', 'branch', 'branch', 'bob']);
    expect(seen.sql).toBe(statement);
    expect(seen.values).toEqual(['company', 'branch', 'branch', 'bob']);
  });

  it('fails closed when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosAll(mockDb({}) as never, 'company', 'pos_readposjobs1_245', ['company'])).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });

  it('surfaces the bounded owner error and rejects malformed statements', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    server.enqueueJson({ error: { code: 'POS_OWNER_WRITE_INVALID', message: 'Review.' } }, { status: 422 });
    await expect(nativePosAll(mockDb({}) as never, 'company', 'nope', [])).rejects.toMatchObject({
      code: 'POS_OWNER_WRITE_INVALID',
      status: 422,
    });
    server.enqueueJson({ data: { sql: 42, values: [] } });
    await expect(nativePosAll(mockDb({}) as never, 'company', 'pos_readposjobs1_245', ['company'])).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_RESPONSE_INVALID',
      status: 503,
    });
  });
});
