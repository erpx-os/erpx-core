import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { resolve } from 'node:path';
import { afterAll, describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { commercialOwnerProjectionSources as commerce } from '@erpx/commerce-server/public/commercial-owner-projection-sources';
import { createSalesPricingApplication } from '../../../modules/sales/server/src/application/pricing';

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registry = read('native_sales_read_sql.rs');
const pricing = read('pricing.ts');
const transport = read('native-sales-read.ts');
const obligations = read('package-obligations.ts');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const commercePlans = readFileSync(resolve(srcRoot, '../../../commerce/server/src/adapters/native_commerce_read_sql.rs'), 'utf8');
const projection = readFileSync(resolve(srcRoot, '../../../commerce/server/src/adapters/commercial-owner-projection-sources.ts'), 'utf8');
const rustRaw = (constant: string) => {
  const marker = `const ${constant}: &str = r#"`;
  const start = commercePlans.indexOf(marker);
  if (start < 0) throw new Error(`missing ${constant}`);
  const valueStart = start + marker.length;
  const end = commercePlans.indexOf('"#;', valueStart);
  if (end < 0) throw new Error(`unterminated ${constant}`);
  return commercePlans.slice(valueStart, end);
};
const sqlByKind: Record<string, string> = {
  commerce_rd_dedupe_fulfillments: rustRaw('SQL_DEDUPE_FULFILLMENTS'),
  commerce_rd_dedupe_orders: rustRaw('SQL_DEDUPE_ORDERS'),
  commerce_rd_dedupe_products: rustRaw('SQL_DEDUPE_PRODUCTS'),
  commerce_rd_dedupe_returns: rustRaw('SQL_DEDUPE_RETURNS'),
  commerce_rd_dedupe_settings: rustRaw('SQL_DEDUPE_SETTINGS'),
  commerce_rd_dedupe_warehouses: rustRaw('SQL_DEDUPE_WAREHOUSES'),
};
const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);
const planServer = createServer((req, res) => {
  const chunks: Buffer[] = [];
  req.on('data', (chunk: Buffer) => chunks.push(chunk));
  req.on('end', () => {
    const parsed: unknown = JSON.parse(Buffer.concat(chunks).toString('utf8'));
    const kind = isRecord(parsed) && typeof parsed.kind === 'string' ? parsed.kind : undefined;
    const sql = kind === undefined ? undefined : sqlByKind[kind];
    if (sql === undefined || !req.url?.endsWith('/commerce/command-plan')) {
      res.writeHead(404, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ error: { code: 'COMMERCE_READ_FAILED', message: 'unknown kind' } }));
      return;
    }
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ data: { statements: [{ sql, values: [] }] } }));
  });
});
await new Promise<void>((done) => planServer.listen(0, '127.0.0.1', () => done()));
const address = planServer.address();
if (address === null || typeof address === 'string') throw new Error('commerce plan stub has no port');
process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG = JSON.stringify({ privateBaseUrl: `http://127.0.0.1:${address.port}`, host: 'acme.example.com', holdingSlug: 'acme', origin: 'https://acme.example.com', timeoutMs: 1000 });
afterAll(async () => {
  delete process.env.ERPX_NATIVE_COMMERCE_OWNER_WRITE_CONFIG;
  await new Promise<void>((done) => planServer.close(() => done()));
});

/** Pre-cut rendered TypeScript statements, recomputed from the owner-local
 * Commerce settings projection. No column, bind or order may drift. */
const settings = (await commerce()).commerce_settings;
const currency = `(SELECT currency FROM (${settings}) commerce_settings WHERE company_id=?)`;
const head = (tail: string) => `SELECT * FROM sales_price_lists ${tail}`;
const byId = head('WHERE id=? AND company_id=?');
const byIdActive = `${byId} AND status='active' AND currency=${currency} AND valid_from<=? AND valid_until>=? AND (customer_id IS NULL OR customer_id=?) LIMIT 1`;
const active = head(`WHERE company_id=? AND status='active' AND currency=${currency} AND valid_from<=? AND valid_until>=? AND (customer_id=? OR customer_id IS NULL) ORDER BY CASE WHEN customer_id=? THEN 0 ELSE 1 END,valid_from DESC,activated_at DESC LIMIT 1`);
const items = 'SELECT * FROM sales_price_list_items WHERE price_list_id=?';
const itemsProducts = "SELECT * FROM sales_price_list_items WHERE price_list_id=? AND product_id=ANY(string_to_array(?::text,',')) ORDER BY ordinal,id";

const families = [
  ['byIdActive', 'sales_rd_pricing_list_active_by_id', byIdActive, 6, 501, '50eca101a7984e90d2ed965b144e04a5a8750a67c1258925672d8265755ebdba'],
  ['active', 'sales_rd_pricing_list_active', active, 6, 577, '56372974db963b1381b116eb44c6e341906f1fc5fe6eb66df4d43f92ba635efd'],
  ['itemsProducts', 'sales_rd_pricing_items_by_list_products', itemsProducts, 2, 127, '06187d2b36c9743f75cb2812102fcbf2e0fd6b5eaf7a07724b6aea47c1390d5b'],
] as const;

describe('native Sales pricing resolution reads', () => {
  test.each(families)('%s is byte-identical in the Rust command-plan registry', (_name, kind, sql, binds, length, hash) => {
    expect((sql.match(/\?/g) ?? []).length).toBe(binds);
    expect(sql).toHaveLength(length);
    expect(sha(sql)).toBe(hash);
    const escaped = sql.replace(/\\/g, '\\\\').replace(/"/g, '\\"');
    expect(registry).toContain(`"${kind}"`);
    expect(registry).toContain(`"${escaped}"`);
    expect(registry).toContain(`bind_count: ${binds},`);
    for (const word of ['INSERT', 'UPDATE ', 'DELETE', 'LOCK TABLE']) expect(sql.toUpperCase()).not.toContain(word);
  });

  // Family-12 (retire.sales.next-read-family-12): the unfiltered items
  // kind retired from READS (zero production callers; successor is
  // itemsProducts above); its constants stay #[cfg(test)] byte oracles.
  test('retired items kind is a cfg(test) oracle absent from READS', () => {
    expect(registry).toContain('#[cfg(test)]\npub const RD_PRICING_ITEMS_BY_LIST:');
    expect(registry).toContain('#[cfg(test)]\nconst SQL_PRICING_ITEMS_BY_LIST:');
    expect(registry).toContain(`"${items}"`);
    const readsAt = registry.indexOf('const READS');
    const readsSection = registry.slice(readsAt, registry.indexOf('];', readsAt));
    expect(readsSection).not.toContain('READ_PRICING_ITEMS_BY_LIST,');
    expect(readsSection).toContain('READ_PRICING_ITEMS_BY_LIST_PRODUCTS,');
    expect(registry.split(`"${items}";`).length - 1).toBe(1);
  });

  test('TS transport sends only bounded identities and keeps no SQL head', () => {
    expect(transport).not.toContain('SALES_RD_PRICING_LIST_BY_ID');
    expect(transport).not.toContain('SALES_RD_PRICING_LIST_ACTIVE_BY_ID');
    expect(transport).not.toContain('SALES_RD_PRICING_LIST_ACTIVE');
    expect(transport).not.toContain('SALES_RD_PRICING_ITEMS_BY_LIST');
    expect(pricing).not.toContain('SALES_RD_PRICING_LIST_BY_ID');
    expect(pricing).toContain("nativeSalesReadRows<Row>('sales_rd_pricing_list_active_by_id',[input.priceListId,actor.companyId,actor.companyId,input.orderDate,input.orderDate,input.partyId])");
    expect(pricing).toContain("nativeSalesReadRows<Row>('sales_rd_pricing_list_active',[actor.companyId,actor.companyId,input.orderDate,input.orderDate,input.partyId,input.partyId])");
    expect(pricing).toContain("nativeSalesReadRows<Row>('sales_rd_pricing_items_by_list_products',[id,distinct.join(',')])");
    expect(pricing).not.toContain('nativeSalesReadFirst');
    expect(pricing).not.toContain('nativeSalesReadAll');
    expect(pricing).not.toContain('resolveSalesPricing(db');
    // Fail-closed CSV guards: an id that would corrupt the joined bind,
    // or more distinct ids than the transport cap, never reaches SQL.
    expect(pricing).toContain("distinct.length>500||distinct.some(productId=>!productId||productId.includes(','))");
    expect(pricing).toContain("throw new ApiError(503,'SALES_NATIVE_READ_UNAVAILABLE'");
    expect(pricing).not.toContain('priceListSelect');
    expect(pricing).not.toContain('activeCurrencySql');
    expect(pricing).not.toContain('byKey(');
    expect(projection).toContain('planCached("commerce_rd_dedupe_settings")');
    expect(projection).toContain('commerce_settings: settings,');
    expect(commercePlans).toContain('pub const RD_DEDUPE_SETTINGS: &str = "commerce_rd_dedupe_settings";');
    expect(commercePlans).toContain('sql: SQL_DEDUPE_SETTINGS,');
    expect(() => read('pricing-source-sql.ts')).toThrow();
  });

  test('filtered items: deduped product ids reach the port; a miss still fails pricing', async () => {
    const requested: string[][] = [];
    const resolve = createSalesPricingApplication({
      list: async () => ({ id: 'list-1', max_auto_discount_bps: 10000 }),
      items: async (_id, productIds) => {
        requested.push(productIds);
        return [];
      },
    });
    await expect(
      resolve({
        kind: 'sales',
        partyId: 'customer',
        orderDate: '2026-11-15',
        lines: [
          { productId: 'p1', price: '1', taxBps: 700 },
          { productId: 'p1', price: '1', taxBps: 700 },
          { productId: 'p2', price: '1', taxBps: 700 },
        ],
      }),
    ).rejects.toMatchObject({ status: 422, code: 'PRICE_LIST_ITEM_REQUIRED' });
    expect(requested).toEqual([['p1', 'p2']]);
  });

  test('purchase kind performs zero pricing reads', async () => {
    const resolve = createSalesPricingApplication({
      list: async () => {
        throw new Error('list read must not run for purchase');
      },
      items: async () => {
        throw new Error('items read must not run for purchase');
      },
    });
    await expect(
      resolve({ kind: 'purchase', partyId: 'supplier', orderDate: '2026-11-15', lines: [] }),
    ).resolves.toEqual({ list: null, items: new Map(), requiresApproval: false });
  });

  test('r7-r17 generators and source locks stay untouched', () => {
    for (const literal of [
      'const orderDeliveryExistsSql=',
      'const commandAuditPrefixSql=',
      'const factKind=',
      'const scopedSource=',
      'const ecommerceOrderScope=',
    ]) expect(obligations).not.toContain(literal);
    expect(obligations).not.toContain('const allRows=');
    expect(read('followup-purchases.ts')).not.toContain('const followupExists=');
    expect(read('followup-purchases.ts').match(/LOCK TABLE/g) ?? []).toHaveLength(0);
    expect(obligations).toContain("'sales_lock_package_obligations'");
  });
});
