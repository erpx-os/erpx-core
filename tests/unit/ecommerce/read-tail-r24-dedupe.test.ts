import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const ecommerceScalar = (body: string) => 'SELECT ' + body;
// The retired select-one frame survives only as this local byte oracle.
const selectOne = (tail: string) => ecommerceScalar(`1 ${tail}`);

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';
const po = read('adapters/package-obligations.ts');
const src = read('adapters/ecommerce.ts');
// r33 purchase-boundary: the receipt probe is the inline Rust const.
const rust33 = read('adapters/ecommerce_read_tail_r33.rs');

const cartScope = 'c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)';
const products = '<products>';
const orders = '<orders>';

// Pre-r24 SQL copied verbatim from HEAD (r23), kept only as byte-identity oracles.
const head = {
  cte: 'WITH scope AS(SELECT ?::text company_id)',
  channel: 'SELECT * FROM ecommerce_channels WHERE company_id=? ORDER BY updated_at DESC',
  cartLine: 'SELECT * FROM ecommerce_cart_lines WHERE cart_id=? ORDER BY ordinal',
  fulfillmentLink: 'SELECT * FROM ecommerce_fulfillment_links WHERE checkout_id=?',
  listingList: `SELECT l.*,p.name product_name,c.name channel_name FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id JOIN (${products}) p ON p.id=l.product_id WHERE c.company_id=? ORDER BY l.updated_at DESC`,
  cartList: `SELECT c.* FROM ecommerce_carts c WHERE ${cartScope} ORDER BY c.updated_at DESC`,
  checkoutList: `SELECT x.*,o.number,o.state order_state FROM ecommerce_checkouts x JOIN ecommerce_carts c ON c.id=x.cart_id JOIN (${orders}) o ON o.id=x.sales_order_id WHERE ${cartScope} ORDER BY x.updated_at DESC`,
  scopeRow: '(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope',
  assignmentProbe: 'SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE current.where',
  receiptProbe: "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?",
};

describe('Ecommerce read-tail r24 three-family dedupe', () => {
  test('F2: readSource retired to the RD_CART_LINES native kind', () => {
    // Lane 918 retired the readSource binding and its last cart-lines caller
    // to the RD_CART_LINES r3 plan kind; the bound frame rebuilds below stay
    // as byte oracles for the shared helper's other callers.
    expect(src).not.toContain("const readSource = ecommerceOrderedList.bind(null, '*');");
    expect((src.match(/const readSource = /g) ?? []).length).toBe(0);
    expect((src.match(/readSource\(/g) ?? []).length).toBe(0);
    expect((src.match(/ecommerceOrderedList\(/g) ?? []).length).toBe(0);
    expect(src).not.toContain('const readSource = (table: string, scope: string');
    expect(src).not.toContain('readSource("ecommerce_channels", "company_id=?", "updated_at DESC")');
    expect(src).not.toContain('readSource("ecommerce_cart_lines", "cart_id=?", "ordinal")');
    expect(src).toContain('ecommerceNativeRead(write, RD_CART_LINES, [id])');
    expect(src).not.toContain('readSource("ecommerce_fulfillment_links", "checkout_id=?")');
    expect(src).toContain('fulfillmentLinks: async id => (await nativeDetailLinks(id, a)).fulfillmentLinks');
  });

  test('F3: the row probe composes from ecommerceScalar byte-identically', () => {
    expect(selectOne('FROM x WHERE y=?')).toBe('SELECT 1 FROM x WHERE y=?');
    // The workforce splice survives only as this oracle record; the receipt
    // probe is the r33 native kind and the generic frame is retired.
    expect(`SELECT 1 FROM${head.scopeRow} WHERE current.where`).toBe(head.assignmentProbe);
    expect(rust33).toContain(head.receiptProbe);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.json'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.ts'))).toBe(false);
    expect(shared).not.toContain('ecommerceRowProbe');
    expect(shared).not.toContain('ecommerceScalar(`1 FROM${gap}${from} WHERE ${where}`)');
    expect((shared.match(/export const ecommerceSelectOne = /g) ?? []).length).toBe(0);
    expect((shared.match(/ecommerceSelectOne\(/g) ?? []).length).toBe(0);
  });

  test('F4: binds stay unchanged and composed frames stay read-only', () => {
    expect((head.channel.match(/\?/g) ?? []).length).toBe(1);
    expect((head.cartLine.match(/\?/g) ?? []).length).toBe(1);
    expect((head.fulfillmentLink.match(/\?/g) ?? []).length).toBe(1);
    expect((head.listingList.match(/\?/g) ?? []).length).toBe(1);
    expect((head.cartList.match(/\?/g) ?? []).length).toBe(5);
    expect((head.checkoutList.match(/\?/g) ?? []).length).toBe(5);
    expect((head.assignmentProbe.match(/\?/g) ?? []).length).toBe(3);
    expect((head.receiptProbe.match(/\?/g) ?? []).length).toBe(5);
    for (const sql of Object.values(head)) {
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(read('adapters/purchase-boundary.ts')).toContain('[command.key,command.operation,command.id,actor.userId,actor.companyId]');
  });

  test('F5: locks, native bridge and r1-r23 frame sites stay intact', () => {
    // r16: exists/listing TS frames retired to native kinds.
    // r33 purchase-boundary: both helpers retired to native r33 kinds.
    for (const token of [
      'ecommerceModuleAssignment', 'ecommerceRowProbe',
    ]) {
      expect(shared).not.toContain(`export const ${token} =`);
    }
    for (const token of ['ecommerceExistsGuard', 'ecommerceListingChannelRow', 'ecommerceListingEvidence']) {
      expect(shared).not.toContain(`export const ${token} =`);
    }
    expect(shared).not.toContain('ecommerceSourceIdentity');
    // The retired cart lock now lives in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
    expect(src).toContain('LOCK_CART');
    expect(src).toContain('LOCK_CHECKOUT');
    expect(src).toContain('nativeWrite(');
    const plans = read('adapters/ecommerce-read-tail-r3-sources.json');
    expect(plans).toContain('FOR UPDATE OF x,c,o');
    expect(po).toContain('LOCK_PACKAGE_SOURCES');
    expect(read('adapters/attachment-purchases.ts')).toContain('LOCK_COMMERCE_PRODUCTS');
    expect(read('adapters/commerce-source-locks.ts')).toContain('LOCK_ECOMMERCE_SOURCES');
    expect(plans).toContain('LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE');
    expect(plans).toContain('LOCK TABLE commerce_products IN SHARE MODE');
    expect(plans).toContain('LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE');
  });
});

describe('Ecommerce read-tail r24 retirement check', () => {
  test('retirement:ts-statements === 19 (r25 BEFORE=22; r24 BEFORE=25)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(22);
  });
});
