import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
import {
  nativeManufacturingPlan,
  nativeManufacturingReadAll,
} from '../../../modules/manufacturing/server/src/adapters/native-manufacturing-read';

const CONFIG_KEY = 'ERPX_NATIVE_MANUFACTURING_READ_CONFIG';
const FALLBACK_KEY = 'ERPX_NATIVE_MANUFACTURING_CONFIG';
const originals = new Map([CONFIG_KEY, FALLBACK_KEY].map((key) => [key, process.env[key]]));
const ok = (value: unknown) => new Response(JSON.stringify(value), {
  status: 200,
  headers: { 'content-type': 'application/json' },
});

const statement = { sql: 'SELECT o.* FROM manufacturing_orders o WHERE o.company_id=?', values: ['company-1'] };

describe('native Manufacturing read-plan transport', () => {
  beforeEach(() => {
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44994',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
    });
  });
  afterEach(() => {
    for (const [key, value] of originals) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    vi.unstubAllGlobals();
  });

  it('posts the closed kind and bounded scope to the exact Holding route', async () => {
    let url = '';
    let init: RequestInit | undefined;
    vi.stubGlobal('fetch', vi.fn(async (u: URL, i: RequestInit) => {
      url = String(u);
      init = i;
      return ok({ data: { kind: 'orders', caller: 'manufacturing.workspace', statement } });
    }));
    const planned = await nativeManufacturingPlan('orders', {
      companyId: 'company-1', branchId: undefined,
    });
    expect(planned.sql).toBe(statement.sql);
    expect(planned.values).toEqual(['company-1']);
    expect(url).toBe('http://127.0.0.1:44994/api/v1/holdings/acme/manufacturing/read-plan');
    expect(init?.method).toBe('POST');
    expect((init?.headers as Headers).get('host')).toBe('acme.example.com');
    expect((init?.headers as Headers).get('origin')).toBe('https://acme.example.com');
    expect(JSON.parse(String(init?.body))).toEqual({
      kind: 'orders',
      scope: { companyId: 'company-1' },
    });
  });

  it('executes the owner statement on the caller unit, not on the transport', async () => {
    const prepares: string[] = [];
    const binds: unknown[][] = [];
    const db = {
      prepare(sql: string) {
        prepares.push(sql);
        return {
          bind(...values: unknown[]) {
            binds.push(values);
            return { /* marker for batch */ sql, values };
          },
        };
      },
      batch: async () => [{ results: [{ id: 'order-1' }], success: true }],
    } as never;
    vi.stubGlobal('fetch', vi.fn(async () => ok({
      data: { kind: 'orders', caller: 'manufacturing.workspace', statement },
    })));
    const result = await nativeManufacturingReadAll<{ id: string }>('orders', {
      companyId: 'company-1',
    }, db);
    expect(result.results).toEqual([{ id: 'order-1' }]);
    expect(prepares).toEqual([statement.sql]);
    expect(binds).toEqual([['company-1']]);
  });

  it('fails closed for unknown kinds, absent config and rejected or malformed responses', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(nativeManufacturingPlan('bogus.read')).rejects.toMatchObject({
      code: 'MANUFACTURING_READ_PLAN_INVALID',
    });
    await expect(nativeManufacturingPlan('specification', { id: 'x'.repeat(201) }))
      .rejects.toMatchObject({ code: 'MANUFACTURING_READ_PLAN_INVALID' });
    delete process.env[CONFIG_KEY];
    delete process.env[FALLBACK_KEY];
    await expect(nativeManufacturingPlan('specification'))
      .rejects.toMatchObject({ code: 'MANUFACTURING_NATIVE_READ_UNAVAILABLE', status: 503 });
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44994',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme' }],
    });
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({
      error: { code: 'ORIGIN_FORBIDDEN', message: 'Use the registered application origin.' },
    }), { status: 403 })));
    await expect(nativeManufacturingPlan('order-events'))
      .rejects.toMatchObject({ code: 'ORIGIN_FORBIDDEN', status: 403 });
    vi.stubGlobal('fetch', vi.fn(async () => ok({
      data: { kind: 'order-events', caller: 'records.detail',
        statement: { sql: 'DROP TABLE manufacturing_orders', values: [] } },
    })));
    await expect(nativeManufacturingPlan('order-events'))
      .rejects.toMatchObject({ code: 'MANUFACTURING_NATIVE_READ_UNAVAILABLE' });
  });

  it('admits the five r22 detail kinds and forwards their exact bounded scope', async () => {
    const cases = [
      ['order-specification-lines', { specificationId: 'spec-1' },
        'SELECT l.* FROM manufacturing_specification_lines l WHERE l.specification_id=?', ['spec-1']],
      ['material-reservations', { orderId: 'order-1' },
        'SELECT r.* FROM manufacturing_material_reservations r WHERE r.order_id=?', ['order-1']],
      ['order-postings', { orderId: 'order-1' },
        'SELECT p.* FROM manufacturing_order_postings p WHERE p.order_id=?', ['order-1']],
      ['order-operations', { orderId: 'order-1', specificationId: 'spec-1' },
        'SELECT op.* FROM manufacturing_specification_operations op WHERE e.order_id=? AND op.specification_id=?', ['order-1', 'spec-1']],
      ['lot-genealogy', { orderId: 'order-1' },
        'SELECT g.* FROM manufacturing_lot_genealogy g WHERE g.order_id=?', ['order-1']],
    ] as const;
    for (const [kind, scope, sql, values] of cases) {
      let body: unknown;
      vi.stubGlobal('fetch', vi.fn(async (_u: URL, i: RequestInit) => {
        body = JSON.parse(String(i.body));
        return ok({ data: { kind, caller: 'records.detail', statement: { sql, values } } });
      }));
      const planned = await nativeManufacturingPlan(kind, scope);
      expect(planned.sql, kind).toBe(sql);
      expect(planned.values, kind).toEqual(values);
      expect(body, kind).toEqual({ kind, scope });
    }
  });

  it('admits the six byte-identical identity read kinds and forwards exact bounded scope', async () => {
    const cases = [
      ['specification', { id: 'spec-1', companyId: 'company-1' },
        'SELECT * FROM manufacturing_specifications WHERE id=? AND company_id=?', ['spec-1', 'company-1']],
      ['specification-version', { id: 'spec-1', companyId: 'company-1', version: 3 },
        'SELECT * FROM manufacturing_specifications WHERE id=? AND company_id=? AND version=?', ['spec-1', 'company-1', '3']],
      ['specification-lines', { specificationId: 'spec-1' },
        'SELECT * FROM manufacturing_specification_lines WHERE specification_id=? ORDER BY ordinal', ['spec-1']],
      ['order-events', { orderId: 'order-1' },
        'SELECT * FROM manufacturing_order_events WHERE order_id=? ORDER BY version', ['order-1']],
      ['product-genealogy', { orderId: 'order-1' },
        'SELECT * FROM manufacturing_genealogy WHERE order_id=?', ['order-1']],
      ['accounting-profiles', { companyId: 'company-1' },
        'SELECT id,status FROM manufacturing_accounting_profiles WHERE company_id=?', ['company-1']],
    ] as const;
    for (const [kind, scope, sql, values] of cases) {
      let body: unknown;
      vi.stubGlobal('fetch', vi.fn(async (_u: URL, i: RequestInit) => {
        body = JSON.parse(String(i.body));
        return ok({ data: { kind, caller: 'records.detail', statement: { sql, values } } });
      }));
      const planned = await nativeManufacturingPlan(kind, scope);
      expect(planned.sql, kind).toBe(sql);
      expect(planned.values, kind).toEqual(values);
      expect(body, kind).toEqual({ kind, scope });
    }
  });

  it('routes the identity read callers to native kinds with no replaced TS SQL', () => {
    const caller = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/production-command-sources.ts'), 'utf8');
    expect(caller).not.toContain('manufacturingAccountingProfileSelect');
    expect(caller).toContain("nativeManufacturingReadFirst<Row>('specification-version'");
    expect(caller).toContain("nativeManufacturingReadFirst<Row>('specification',");
    for (const kind of [
      'specification-lines',
      'order-events',
      'product-genealogy',
      'accounting-profiles',
    ]) expect(caller).toContain(`nativeManufacturingReadAll<Row>('${kind}'`);
    expect(caller).not.toContain('manufacturingRowsSelect("manufacturing_specification_lines"');
    expect(caller).not.toContain('manufacturingRowsSelect("manufacturing_order_events"');
    expect(caller).not.toContain('manufacturingRowsSelect("manufacturing_genealogy"');
  });

  // Guard planning negatives are pinned through nativeManufacturingGuard in
  // native-manufacturing-guard-context.test.ts (bogus kind, non-guard
  // response, 24576 cap, oversized scope); no direct GuardPlan pin remains.

  it('rejects oversized or empty witness/modules binds before any fetch', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    const wideWitness = { witness: 'w'.repeat(16385), modulesJson: '[]' };
    await expect(nativeManufacturingPlan('attachment-purchase-allowed-read', wideWitness))
      .rejects.toMatchObject({ code: 'MANUFACTURING_READ_PLAN_INVALID' });
    await expect(nativeManufacturingPlan('attachment-purchase-allowed-read', { witness: 'w', modulesJson: 'x'.repeat(513) }))
      .rejects.toMatchObject({ code: 'MANUFACTURING_READ_PLAN_INVALID' });
    await expect(nativeManufacturingPlan('attachment-purchase-allowed-read', { witness: '', modulesJson: '[]' }))
      .rejects.toMatchObject({ code: 'MANUFACTURING_READ_PLAN_INVALID' });
    await expect(nativeManufacturingPlan('attachment-purchase-allowed-read', { witness: 'w', modulesJson: '' }))
      .rejects.toMatchObject({ code: 'MANUFACTURING_READ_PLAN_INVALID' });
    // Byte (Rust `String::len`) bounds, not JS code-unit length: 'é' is
    // 2 UTF-8 bytes, so these pass a char-count check but exceed the owner cap.
    await expect(nativeManufacturingPlan('attachment-purchase-allowed-read', { witness: 'é'.repeat(8193), modulesJson: '[]' }))
      .rejects.toMatchObject({ code: 'MANUFACTURING_READ_PLAN_INVALID' });
    await expect(nativeManufacturingPlan('specifications', { companyId: 'é'.repeat(101) }))
      .rejects.toMatchObject({ code: 'MANUFACTURING_READ_PLAN_INVALID' });
  });

  it('rejects malformed configuration before any fetch', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:3100', timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme' }],
    });
    await expect(nativeManufacturingPlan('specification'))
      .rejects.toMatchObject({ code: 'MANUFACTURING_NATIVE_READ_CONFIG_INVALID' });
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44994', timeoutMs: 1000,
      holdings: [{ origin: 'http://acme.example.com', holdingSlug: 'acme' }],
    });
    await expect(nativeManufacturingPlan('specification'))
      .rejects.toMatchObject({ code: 'MANUFACTURING_NATIVE_READ_CONFIG_INVALID' });
  });
});

describe('native Manufacturing caller-unit fixed-write plan', () => {
  const orderStep = 'UPDATE manufacturing_orders SET version=version+1,updated_at=? WHERE id=? AND version=?';
  const specificationStep = 'UPDATE manufacturing_specifications SET version=version+1,updated_at=? WHERE id=? AND version=?';

  beforeEach(() => {
    process.env[CONFIG_KEY] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44994',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
    });
  });
  afterEach(() => {
    for (const [key, value] of originals) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    vi.unstubAllGlobals();
  });

  it('plans lazily through the owner write-plan route and executes on the caller unit', async () => {
    const { nativeManufacturingWrite, MANUFACTURING_WRITE_ORDER_VERSION_STEP, MANUFACTURING_WRITE_SPECIFICATION_VERSION_STEP } =
      await import('../../../modules/manufacturing/server/src/adapters/native-manufacturing-plan');
    const calls: Array<{ url: string; body: unknown }> = [];
    vi.stubGlobal('fetch', vi.fn(async (u: URL, i: RequestInit) => {
      const body = JSON.parse(String(i?.body)) as { kind: string; values: unknown[] };
      calls.push({ url: String(u), body });
      const sql = body.kind === MANUFACTURING_WRITE_ORDER_VERSION_STEP ? orderStep : specificationStep;
      return ok({ data: { statements: [{ sql, values: body.values }] } });
    }));
    const prepared: Array<{ sql: string; values: unknown[] }> = [];
    const db = {
      prepare(sql: string) {
        return { bind(...values: unknown[]) { prepared.push({ sql, values }); return { run: async () => ({ results: [], success: true, meta: { changes: 1, duration: 0 } }) }; } };
      },
    };
    const order = nativeManufacturingWrite(MANUFACTURING_WRITE_ORDER_VERSION_STEP, db as never, [1000, 'order-1', 3]);
    const specification = nativeManufacturingWrite(MANUFACTURING_WRITE_SPECIFICATION_VERSION_STEP, db as never, [2000, 'spec-1', 4]);
    // Lazy: nothing is planned or prepared until the descriptor runs.
    expect(prepared).toEqual([]);
    expect(calls).toEqual([]);
    await (order as unknown as { run(): Promise<unknown> }).run();
    await (specification as unknown as { run(): Promise<unknown> }).run();
    expect(calls.map(c => c.url)).toEqual([
      'http://127.0.0.1:44994/api/v1/holdings/acme/manufacturing/write-plan',
      'http://127.0.0.1:44994/api/v1/holdings/acme/manufacturing/write-plan',
    ]);
    expect(calls.map(c => c.body)).toEqual([
      { kind: MANUFACTURING_WRITE_ORDER_VERSION_STEP, values: [1000, 'order-1', 3] },
      { kind: MANUFACTURING_WRITE_SPECIFICATION_VERSION_STEP, values: [2000, 'spec-1', 4] },
    ]);
    expect(prepared).toEqual([
      { sql: orderStep, values: [1000, 'order-1', 3] },
      { sql: specificationStep, values: [2000, 'spec-1', 4] },
    ]);
  });

  it('fails closed on unknown kinds and wrong bind counts', async () => {
    const { nativeManufacturingWrite, MANUFACTURING_WRITE_ORDER_VERSION_STEP } =
      await import('../../../modules/manufacturing/server/src/adapters/native-manufacturing-plan');
    const db = { prepare() { throw new Error('must not prepare'); } };
    expect(() => nativeManufacturingWrite('manufacturing_write_bogus', db as never, []))
      .toThrow(expect.objectContaining({ code: 'MANUFACTURING_NATIVE_PLAN_UNAVAILABLE' }) as never);
    expect(() => nativeManufacturingWrite(MANUFACTURING_WRITE_ORDER_VERSION_STEP, db as never, [1, 'order-1']))
      .toThrow(expect.objectContaining({ code: 'MANUFACTURING_NATIVE_PLAN_UNAVAILABLE' }) as never);
  });
});
