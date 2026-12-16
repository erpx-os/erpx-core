import { describe, expect, test, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
import {
  LOCK_CART,
  LOCK_CHECKOUT,
  LOCK_COMMERCE_PRODUCTS,
  LOCK_ECOMMERCE_SOURCES,
  LOCK_PACKAGE_SOURCES,
  RD_CART,
  RD_CART_LINES,
  RD_CHANNEL_REVIEW,
  RD_CHECKOUT_DETAIL,
  RD_LISTING,
  RD_LISTING_REVIEW,
  RD_SOURCE_CART,
  RD_SOURCE_CHANNEL,
  RD_SOURCE_LISTING,
  RD_SOURCE_CHECKOUT,
  ecommerceNativeLock,
  ecommerceNativeRead,
} from '../../../modules/ecommerce/server/src/adapters/ecommerce-read-tail-r3-sources';
import { ecommerceCommerceSourceReadLocks } from '../../../modules/ecommerce/server/src/adapters/commerce-source-locks';
import {
  GD_FILE_MODULE,
  RD_PURCHASE_MODULE_ASSIGNMENT,
  RD_PURCHASE_RECEIPT,
  RD_PURCHASE_RELEASE,
  nativeEcommerceR33Guard,
  nativeEcommerceR33Read,
  setNativeEcommerceReadTransportForTest,
  OperationalAttachmentEcommerceFacts,
} from '../../../modules/ecommerce/server/src/adapters/attachments-operational-facts';
process.env.ERPX_NATIVE_ECOMMERCE_READ_CONFIG = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:3999',
  timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h1', companyId: 'company-1' }],
});

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const contract = JSON.parse(read('adapters/ecommerce-read-tail-r3-sources.json')) as Record<string, string>;
const cartScope = 'c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)';
const cartRead = `SELECT c.* FROM ecommerce_carts c WHERE c.id=? AND ${cartScope}`;
// The retired plan-SQL accessor now resolves through the JSON contract directly.
const planKeys: Record<string, string> = {
  [RD_CART]: 'ecommerceCartRead',
  [RD_SOURCE_CHANNEL]: 'ecommerceSourceChannelRead',
  [RD_SOURCE_LISTING]: 'ecommerceSourceListingRead',
  [RD_SOURCE_CART]: 'ecommerceSourceCartRead',
  [RD_SOURCE_CHECKOUT]: 'ecommerceSourceCheckoutRead',
  [LOCK_CART]: 'ecommerceCartLock',
  [LOCK_CHECKOUT]: 'ecommerceCheckoutLock',
  [LOCK_COMMERCE_PRODUCTS]: 'ecommerceCommerceProductsLock',
  [LOCK_ECOMMERCE_SOURCES]: 'ecommerceEcommerceSourcesLock',
  [LOCK_PACKAGE_SOURCES]: 'ecommercePackageSourcesLock',
  [RD_LISTING]: 'ecommerceListingRead',
  [RD_CART_LINES]: 'ecommerceCartLinesRead',
  [RD_CHANNEL_REVIEW]: 'ecommerceChannelReviewRead',
  [RD_LISTING_REVIEW]: 'ecommerceListingReviewRead',
  [RD_CHECKOUT_DETAIL]: 'ecommerceCheckoutDetailRead',
};
const ecommercePlanSql = (kind: string): string => contract[planKeys[kind]];

function recorder() {
  const calls: { sql: string; values: unknown[] }[] = [];
  const db = {
    prepare(sql: string) {
      return {
        bind(...values: unknown[]) {
          calls.push({ sql, values });
          return {} as never;
        },
      };
    },
  };
  return { db: db as never, calls };
}

describe('Ecommerce read-tail r3 native plan contract', () => {
  test('the cart read and lock are byte-identical with six ordered binds', () => {
    expect(ecommercePlanSql(RD_CART)).toBe(cartRead);
    expect(ecommercePlanSql(LOCK_CART)).toBe(`${cartRead} FOR UPDATE`);
    expect((ecommercePlanSql(RD_CART).match(/\?/g) ?? []).length).toBe(6);
    expect((ecommercePlanSql(LOCK_CART).match(/\?/g) ?? []).length).toBe(6);
    expect(ecommercePlanSql(LOCK_CHECKOUT).endsWith('FOR UPDATE OF x,c,o')).toBe(true);
    expect((ecommercePlanSql(LOCK_CHECKOUT).match(/\?/g) ?? []).length).toBe(6);
  });

  test('the three source locks stay byte-identical and bind-free', () => {
    expect(ecommercePlanSql(LOCK_COMMERCE_PRODUCTS)).toBe('LOCK TABLE commerce_products IN SHARE MODE');
    expect(ecommercePlanSql(LOCK_ECOMMERCE_SOURCES)).toBe('LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE');
    expect(ecommercePlanSql(LOCK_PACKAGE_SOURCES)).toBe('LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE');
    for (const kind of [LOCK_COMMERCE_PRODUCTS, LOCK_ECOMMERCE_SOURCES, LOCK_PACKAGE_SOURCES]) {
      expect((ecommercePlanSql(kind).match(/\?/g) ?? []).length).toBe(0);
    }
  });

  test('the plan adapter prepares on the caller unit with unchanged binds', () => {
    const readRecorder = recorder();
    ecommerceNativeRead(readRecorder.db, RD_CART, ['cart-1', 'company', null, null, null, null]);
    expect(readRecorder.calls).toEqual([{ sql: cartRead, values: ['cart-1', 'company', null, null, null, null] }]);

    const lockRecorder = recorder();
    ecommerceNativeLock(lockRecorder.db, LOCK_CART, ['cart-1', 'company', 'branch', 'branch', 'department', 'department']);
    expect(lockRecorder.calls[0]).toEqual({
      sql: `${cartRead} FOR UPDATE`,
      values: ['cart-1', 'company', 'branch', 'branch', 'department', 'department'],
    });

    const sourceRecorder = recorder();
    const statements = ecommerceCommerceSourceReadLocks(sourceRecorder.db);
    expect(statements).toHaveLength(1);
    expect(sourceRecorder.calls).toEqual([{ sql: ecommercePlanSql(LOCK_ECOMMERCE_SOURCES), values: [] }]);
  });

  test('the four source-identity reads prepare on the caller unit with one bind', () => {
    for (const [kind, id] of [
      [RD_SOURCE_CHANNEL, 'channel-1'],
      [RD_SOURCE_LISTING, 'listing-1'],
      [RD_SOURCE_CART, 'cart-1'],
      [RD_SOURCE_CHECKOUT, 'checkout-1'],
    ] as const) {
      const { db, calls } = recorder();
      ecommerceNativeRead(db, kind, [id]);
      expect(calls).toEqual([{ sql: ecommercePlanSql(kind), values: [id] }]);
      expect((ecommercePlanSql(kind).match(/\?/g) ?? []).length).toBe(1);
      expect(ecommercePlanSql(kind).trim()).toMatch(/^SELECT /);
    }
    const boundary = read('adapters/purchase-boundary.ts');
    expect(boundary).toContain('ecommerceNativeRead(database,kind,[target.id])');
    expect(boundary).not.toContain('database.prepare(sql)');
  });

  test('the five repository single-row reads are byte-identical and prepare on the caller unit', () => {
    expect(ecommercePlanSql(RD_LISTING)).toBe('SELECT l.*,c.company_id,c.status channel_status FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?');
    expect(ecommercePlanSql(RD_CART_LINES)).toBe('SELECT * FROM ecommerce_cart_lines WHERE cart_id=? ORDER BY ordinal');
    // The channel-review frame keeps its retired double space byte-for-byte.
    expect(ecommercePlanSql(RD_CHANNEL_REVIEW)).toBe('SELECT x.* FROM ecommerce_channels x  WHERE x.id=? AND x.company_id=?');
    expect(ecommercePlanSql(RD_LISTING_REVIEW)).toBe('SELECT x.*,c.company_id FROM ecommerce_listings x JOIN ecommerce_channels c ON c.id=x.channel_id WHERE x.id=? AND c.company_id=?');
    const detail = ecommercePlanSql(RD_CHECKOUT_DETAIL);
    expect(detail).toHaveLength(722);
    expect(detail.startsWith('SELECT x.*,c.channel_id,c.party_id,c.warehouse_id,c.branch_id,c.department_id,o.number,o.state order_state FROM ecommerce_checkouts x JOIN ecommerce_carts c ON c.id=x.cart_id JOIN (SELECT "id","company_id"')).toBe(true);
    expect(detail).toContain(' FROM commerce_orders) o ON o.id=x.sales_order_id');
    expect(detail.endsWith(`WHERE x.id=? AND ${cartScope}`)).toBe(true);
    const cases = [
      [RD_LISTING, ['listing-1', 'company']],
      [RD_CART_LINES, ['cart-1']],
      [RD_CHANNEL_REVIEW, ['channel-1', 'company']],
      [RD_LISTING_REVIEW, ['listing-1', 'company']],
      [RD_CHECKOUT_DETAIL, ['checkout-1', 'company', 'branch', 'branch', 'department', 'department']],
    ] as const;
    for (const [kind, values] of cases) {
      const { db, calls } = recorder();
      ecommerceNativeRead(db, kind, [...values]);
      expect(calls).toEqual([{ sql: ecommercePlanSql(kind), values: [...values] }]);
      expect((ecommercePlanSql(kind).match(/\?/g) ?? []).length).toBe(values.length);
    }
    const src = read('adapters/ecommerce.ts');
    expect(src).not.toContain('.prepare(');
    expect(src).toContain('ecommerceNativeRead(write, RD_LISTING, [id, a.companyId])');
    expect(src).toContain('ecommerceNativeRead(write, RD_CART_LINES, [id])');
    expect(src).toContain('kind === "channel" ? RD_CHANNEL_REVIEW : RD_LISTING_REVIEW');
    expect(src).toContain('ecommerceNativeRead(write, RD_CHECKOUT_DETAIL, [id, ...scopeValues(a)])');
  });

  test('the r33 purchase-boundary kinds plan byte-identical statements with unchanged binds', async () => {
    expect(RD_PURCHASE_MODULE_ASSIGNMENT).toBe('ecommerce_rd_purchase_module_assignment');
    expect(RD_PURCHASE_RECEIPT).toBe('ecommerce_rd_purchase_receipt');
    const templates: Record<string, string> = {
      [RD_PURCHASE_MODULE_ASSIGNMENT]: `SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> '["ecommerce"]'::jsonb)`,
      [RD_PURCHASE_RECEIPT]: `SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?`,
      [RD_PURCHASE_RELEASE]: `SELECT {featurePredicate} allowed FROM (SELECT ?::text company_id) ecommerce_release`,
    };
    setNativeEcommerceReadTransportForTest(async (_url, init) => {
      const body = JSON.parse(init.body as string) as { kind: string; values: unknown[] };
      return new Response(
        JSON.stringify({ data: { statements: [{ sql: templates[body.kind], values: body.values }] } }),
        { status: 200, headers: { 'content-type': 'application/json' } },
      );
    });
    const moduleRead = recorder();
    await nativeEcommerceR33Read(moduleRead.db, RD_PURCHASE_MODULE_ASSIGNMENT, {}, ['assignment-1', 'company-1']);
    expect(moduleRead.calls).toEqual([{
      sql: templates[RD_PURCHASE_MODULE_ASSIGNMENT],
      values: ['assignment-1', 'company-1'],
    }]);
    const receiptRead = recorder();
    await nativeEcommerceR33Read(receiptRead.db, RD_PURCHASE_RECEIPT, {}, ['key-1', 'ecommerce.cart.create', 'record-1', 'user-1', 'company-1']);
    expect(receiptRead.calls).toEqual([{
      sql: templates[RD_PURCHASE_RECEIPT],
      values: ['key-1', 'ecommerce.cart.create', 'record-1', 'user-1', 'company-1'],
    }]);
    const releaseRead = recorder();
    await nativeEcommerceR33Read(releaseRead.db, RD_PURCHASE_RELEASE, { featurePredicate: 'TRUE' }, ['company-1']);
    expect(releaseRead.calls).toEqual([{
      sql: `SELECT TRUE allowed FROM (SELECT ?::text company_id) ecommerce_release`,
      values: ['company-1'],
    }]);
    const boundary = read('adapters/purchase-boundary.ts');
    expect(boundary).toContain('nativeEcommerceR33Read(database,RD_PURCHASE_MODULE_ASSIGNMENT,{},[actor.assignmentId,actor.companyId])');
    expect(boundary).toContain('nativeEcommerceR33Read(database,RD_PURCHASE_RECEIPT,{},[command.key,command.operation,command.id,actor.userId,actor.companyId])');
    expect(boundary).not.toContain('read-tail-sql');
    await expect(nativeEcommerceR33Read(moduleRead.db, RD_PURCHASE_MODULE_ASSIGNMENT, {}, ['only-one'])).rejects.toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    await expect(nativeEcommerceR33Read(receiptRead.db, RD_PURCHASE_RECEIPT, {}, ['key', 'op'])).rejects.toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    await expect(nativeEcommerceR33Read(releaseRead.db, RD_PURCHASE_RELEASE, {}, ['company-1'])).rejects.toThrow('ECOMMERCE_NATIVE_PLAN_FILL_INVALID');
    await expect(nativeEcommerceR33Read(releaseRead.db, GD_FILE_MODULE, { featurePredicate: 'TRUE' }, ['a', 'c', 'c'])).rejects.toThrow('ECOMMERCE_NATIVE_READ_KIND_REQUIRED');
    expect(() => nativeEcommerceR33Guard(moduleRead.db, 'key-1', 'step', RD_PURCHASE_MODULE_ASSIGNMENT, {}, ['a', 'c'])).toThrow('ECOMMERCE_NATIVE_GUARD_KIND_REQUIRED');
    expect(() => nativeEcommerceR33Guard(moduleRead.db, 'key-1', 'step', GD_FILE_MODULE, { featurePredicate: 'TRUE' }, ['a', 'c'])).toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    expect(() => nativeEcommerceR33Guard(moduleRead.db, 'key-1', 'step', GD_FILE_MODULE, {}, ['a', 'c', 'c'])).toThrow('ECOMMERCE_NATIVE_PLAN_FILL_INVALID');
    setNativeEcommerceReadTransportForTest(async (_url, init) => {
      const body = JSON.parse(init.body as string) as { values: unknown[] };
      return new Response(
        JSON.stringify({ data: { statements: [{ sql: 'SELECT 1 FROM assignments WHERE id=?', values: body.values }] } }),
        { status: 200, headers: { 'content-type': 'application/json' } },
      );
    });
    await expect(nativeEcommerceR33Read(moduleRead.db, RD_PURCHASE_MODULE_ASSIGNMENT, {}, ['assignment-1', 'company-1'])).rejects.toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
  });

  test('kind categories and bind arity fail closed', () => {
    const { db } = recorder();
    expect(() => ecommerceNativeRead(db, LOCK_CART, [])).toThrow('ECOMMERCE_NATIVE_READ_KIND_REQUIRED');
    expect(() => ecommerceNativeLock(db, RD_CART)).toThrow('ECOMMERCE_NATIVE_LOCK_KIND_REQUIRED');
    expect(() => ecommerceNativeRead(db, RD_CART, [])).toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
    expect(() => ecommerceNativeLock(db, LOCK_ECOMMERCE_SOURCES, [1])).toThrow('ECOMMERCE_NATIVE_PLAN_BINDS_INVALID');
  });

  test('the attachment version step is planned through the platform helper', async () => {
    const stepSql = 'UPDATE ecommerce_listings SET version=version+1,updated_at=? WHERE id=? AND version=?';
    setNativeEcommerceReadTransportForTest(async (_url, init) => {
      const body = JSON.parse(init.body as string) as { values: unknown[] };
      return new Response(
        JSON.stringify({ data: { statements: [{ sql: stepSql, values: body.values }] } }),
        { status: 200, headers: { 'content-type': 'application/json' } },
      );
    });
    const { db, calls } = recorder();
    const step = OperationalAttachmentEcommerceFacts(db).versionStep('ecommerce_listing', 'listing-1', 3, 7) as unknown as { planStatement(): Promise<unknown> } | null;
    expect(step).not.toBeNull();
    await step!.planStatement();
    expect(calls).toEqual([{
      sql: stepSql,
      values: [7, 'listing-1', 3],
    }]);
    expect(calls).toHaveLength(1);
  });

  test('the Rust contract owns every kind and remains a single statement', () => {
    const rust = read('adapters/ecommerce_read_tail_r3.rs');
    const json = read('adapters/ecommerce-read-tail-r3-sources.json');
    const keys = {
      [RD_CART]: 'ecommerceCartRead',
      [RD_SOURCE_CHANNEL]: 'ecommerceSourceChannelRead',
      [RD_SOURCE_LISTING]: 'ecommerceSourceListingRead',
      [RD_SOURCE_CART]: 'ecommerceSourceCartRead',
      [RD_SOURCE_CHECKOUT]: 'ecommerceSourceCheckoutRead',
      [LOCK_CART]: 'ecommerceCartLock',
      [LOCK_CHECKOUT]: 'ecommerceCheckoutLock',
      [LOCK_COMMERCE_PRODUCTS]: 'ecommerceCommerceProductsLock',
      [LOCK_ECOMMERCE_SOURCES]: 'ecommerceEcommerceSourcesLock',
      [LOCK_PACKAGE_SOURCES]: 'ecommercePackageSourcesLock',
      [RD_LISTING]: 'ecommerceListingRead',
      [RD_CART_LINES]: 'ecommerceCartLinesRead',
      [RD_CHANNEL_REVIEW]: 'ecommerceChannelReviewRead',
      [RD_LISTING_REVIEW]: 'ecommerceListingReviewRead',
      [RD_CHECKOUT_DETAIL]: 'ecommerceCheckoutDetailRead',
    } as const;
    for (const kind of Object.keys(keys) as (keyof typeof keys)[]) {
      expect(rust).toContain(kind);
      expect(contract).toHaveProperty(keys[kind]);
    }
    expect(json).not.toContain(';');
    expect(rust).toContain('include_str!("ecommerce-read-tail-r3-sources.json")');
  });
});
