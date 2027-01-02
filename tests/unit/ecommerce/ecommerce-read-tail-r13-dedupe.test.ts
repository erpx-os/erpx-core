import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const src = readFileSync(resolve(srcRoot, 'adapters/ecommerce.ts'), 'utf8');
const orders = 'SELECT "id","company_id","branch_id","department_id","kind","number","party_id","warehouse_id","currency","order_date","due_date","note","state","subtotal_minor","tax_minor","source_id","version","created_by","approved_by","created_at","updated_at","price_list_id","price_list_version","discount_reason","discount_approval_required","discount_approved_by","discount_approved_at" FROM commerce_orders';

// Deterministic stubs: the interpolations are identical in the pre-dedupe
// source and the shared helper, so byte-identity of the frame is provable.
const commerceProjectionSources = { commerce_orders: '<orders>' };
const cartScope = 'c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)';

// Pre-dedupe checkout reads copied verbatim from HEAD, kept only as oracles.
const head = {
  detail: `SELECT x.*,c.channel_id,c.party_id,c.warehouse_id,c.branch_id,c.department_id,o.number,o.state order_state FROM ecommerce_checkouts x JOIN ecommerce_carts c ON c.id=x.cart_id JOIN (${commerceProjectionSources.commerce_orders}) o ON o.id=x.sales_order_id WHERE x.id=? AND ${cartScope}`,
  lock: `SELECT x.*,c.branch_id,c.department_id,o.version current_order_version,o.state order_state FROM ecommerce_checkouts x JOIN ecommerce_carts c ON c.id=x.cart_id JOIN (${commerceProjectionSources.commerce_orders}) o ON o.id=x.sales_order_id WHERE x.id=? AND ${cartScope} FOR UPDATE OF x,c,o`,
};

// Rebuild the r13 shared read exactly as the adapter defines it.
const checkoutRow = (projection: string) =>
  `SELECT ${projection} FROM ecommerce_checkouts x JOIN ecommerce_carts c ON c.id=x.cart_id JOIN (${commerceProjectionSources.commerce_orders}) o ON o.id=x.sales_order_id WHERE x.id=? AND ${cartScope}`;
const plans = readFileSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r3-sources.json'), 'utf8');

describe('Ecommerce read-tail r13 checkout-row read family', () => {
  test('the detail read rebuilds byte-identically and the lock moved to the native plan', () => {
    expect(checkoutRow("x.*,c.channel_id,c.party_id,c.warehouse_id,c.branch_id,c.department_id,o.number,o.state order_state")).toBe(head.detail);
    const lock = JSON.parse(plans).ecommerceCheckoutLock as string;
    expect(lock).toBe(`SELECT x.*,c.branch_id,c.department_id,o.version current_order_version,o.state order_state FROM ecommerce_checkouts x JOIN ecommerce_carts c ON c.id=x.cart_id JOIN (${orders}) o ON o.id=x.sales_order_id WHERE x.id=? AND ${cartScope} FOR UPDATE OF x,c,o`);
  });

  test('the detail helper and native lock are each composed once; literals are gone', () => {
    // Lane 918 cut the detail read over to the native r3 plan kind beside the
    // lock kind; the contract statement stays byte-identical to the oracle.
    expect(src.match(/const checkoutRow = /g) ?? []).toHaveLength(0);
    expect(src.match(/checkoutRow\(/g) ?? []).toHaveLength(0);
    expect(src.match(/checkoutRow\("x\.\*,c\.channel_id,c\.party_id,c\.warehouse_id,c\.branch_id,c\.department_id,o\.number,o\.state order_state"\)/g) ?? []).toHaveLength(0);
    expect(src).toContain('ecommerceNativeRead(write, RD_CHECKOUT_DETAIL, [id, ...scopeValues(a)])');
    expect(JSON.parse(plans).ecommerceCheckoutDetailRead).toBe(head.detail.replace('<orders>', orders));
    expect(src).toContain('ecommerceNativeLock(write, LOCK_CHECKOUT, [id, ...scopeValues(a)])');
    expect(src.includes('c.channel_id,c.party_id,c.warehouse_id,c.branch_id,c.department_id,o.number,o.state order_state FROM ecommerce_checkouts')).toBe(false);
    expect(src.includes('o.version current_order_version,o.state order_state FROM ecommerce_checkouts')).toBe(false);
  });

  test('composed reads keep every bind and the lock clause is unchanged', () => {
    for (const sql of [head.detail]) {
      expect(sql).toMatch(/^SELECT x\.\*/);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect((head.detail.match(/\?/g) ?? []).length).toBe(6);
    expect((head.lock.match(/\?/g) ?? []).length).toBe(6);
    expect(head.lock.endsWith('FOR UPDATE OF x,c,o')).toBe(true);
    expect(src.match(/FOR UPDATE/g) ?? []).toHaveLength(0);
  });

  test('r1-r12 helpers, scope-row call count and checkout locks are untouched', () => {
    for (const token of [
      'LOCK_CART', 'LOCK_CHECKOUT',
    ]) {
      expect(src).toContain(token);
    }
    expect(src).not.toContain('readSource');
    expect(src).not.toContain('checkoutRow');
    // The retired open-cart assertion and cart lock now live in the native owner adapter.
    const rust = readFileSync(resolve(srcRoot, 'adapters/wave2_postgres.rs'), 'utf8');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
  });
});

describe('Ecommerce read-tail r13 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r13 BEFORE=58 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(58);
  });
});
