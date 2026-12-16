import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
vi.mock('server-only', () => ({}));
import {
  nativePosAddonObligationsStatement,
  nativePosPackageObligationsStatement,
  nativePosPmsPackageObligationsStatement,
} from '../../../modules/pos/server/src/adapters/native-pos-obligation-statement';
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

function reply(sql: string, values: unknown[]) {
  server.enqueueJson({ data: { sql, values } });
}

describe('native POS obligation read bridge', () => {
  it.each([
    ['pos_addon_obligations_restaurant', ['company', 'pos-restaurant'], (db: never) => nativePosAddonObligationsStatement(db, 'company', 'pos-restaurant')],
    ['pos_addon_obligations_hotel', ['company', 'pos-hotel-charge'], (db: never) => nativePosAddonObligationsStatement(db, 'company', 'pos-hotel-charge')],
    ['pos_package_obligations', ['company'], (db: never) => nativePosPackageObligationsStatement(db, 'company')],
    ['pms_pos_package_obligations', ['company'], (db: never) => nativePosPmsPackageObligationsStatement(db, 'company')],
  ] as const)('requests owner kind %s with scoped values only', async (kind, values, bridge) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    const sql = 'WITH scope AS (SELECT ?::text company_id) SELECT 1';
    reply(sql, [...values]);
    const seen: { sql?: string; values?: unknown[] } = {};
    const rows = [{ id: 'row' }];
    const result = await bridge(mockDb(seen, rows) as never);
    expect(result).toEqual(rows);
    expect(server.requests).toHaveLength(1);
    const [request] = server.requests;
    expect(request!.url).toBe('/api/v1/companies/company/pos/owner-write');
    expect(request!.headers.host).toBe(new URL(server.baseUrl).host);
    expect(request!.method).toBe('POST');
    expect(request!.headers['x-erpx-context-company']).toBe('company');
    expect(request!.headers['idempotency-key']).toMatch(/^[0-9a-f-]{36}$/);
    expect(request!.json()).toEqual({ company: 'company', kind, values: [...values] });
    expect(seen.sql).toBe(sql);
    expect(seen.values).toEqual([...values]);
  });

  it('fails closed on an unregistered addon package without contacting the owner', async () => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    await expect(nativePosAddonObligationsStatement(mockDb({}) as never, 'company', 'pos')).rejects.toThrow(
      'POS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED',
    );
    expect(server.requests).toHaveLength(0);
  });

  it('fails closed when the native owner service is unconfigured', async () => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(nativePosPackageObligationsStatement(mockDb({}) as never, 'company')).rejects.toMatchObject({
      code: 'NATIVE_POS_OWNER_UNAVAILABLE',
      status: 503,
    });
    expect(server.requests).toHaveLength(0);
  });
});
