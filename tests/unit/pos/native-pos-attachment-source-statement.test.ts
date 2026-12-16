import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
vi.mock('server-only', () => ({}));
import { posAttachmentReadSourceImage } from '../../../modules/pos/server/src/adapters/attachment-read-sources';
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

function mockDb(seen: { sql?: string; values?: unknown[] }, image: string | null = null) {
  return {
    prepare: (sql: string) => ({
      bind: (...values: unknown[]) => {
        seen.sql = sql;
        seen.values = values;
        return { first: async (column?: string) => (column === 'image' ? image : null) };
      },
    }),
  };
}

function reply(sql: string) {
  server.enqueueJson({ data: { sql, values: ['source', 'company'] } });
}

describe('native POS attachment source read bridge', () => {
  it.each([
    ['pos_sale', 'pos_attachment_source_pos_sale', 'SELECT to_jsonb(source)::text image FROM pos_sales source'],
    ['pos_refund', 'pos_attachment_source_pos_refund', 'SELECT to_jsonb(source)::text image FROM pos_refunds source'],
    ['pos_shift', 'pos_attachment_source_pos_shift', 'SELECT to_jsonb(source)::text image FROM pos_shifts source'],
  ] as const)('requests the owner kind for %s with id/Company scope only', async (target, kind, sql) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    reply(sql);
    const seen: { sql?: string; values?: unknown[] } = {};
    const result = await posAttachmentReadSourceImage(mockDb(seen, '{"id":"source"}') as never, 'company', target, 'source');
    expect(result).toBe('{"id":"source"}');
    expect(server.requests).toHaveLength(1);
    const [request] = server.requests;
    expect(request!.url).toBe('/api/v1/companies/company/pos/owner-write');
    expect(request!.headers.host).toBe(new URL(server.baseUrl).host);
    expect(request!.method).toBe('POST');
    expect(request!.headers['x-erpx-context-company']).toBe('company');
    expect(request!.headers['idempotency-key']).toMatch(/^[0-9a-f-]{36}$/);
    expect(request!.json()).toEqual({ company: 'company', kind, values: ['source', 'company'] });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual(['source', 'company']);
  });

  it('fails closed when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(posAttachmentReadSourceImage(mockDb({}) as never, 'company', 'pos_sale', 'source')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });
});
