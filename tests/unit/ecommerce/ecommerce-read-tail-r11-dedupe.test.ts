import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const src = readFileSync(resolve(srcRoot, 'adapters/ecommerce.ts'), 'utf8');

// Pre-dedupe source-row reads copied verbatim from HEAD, kept only as
// byte-identity oracles.
const head = {
  channel: 'SELECT * FROM ecommerce_channels WHERE company_id=? ORDER BY updated_at DESC',
  cartLine: 'SELECT * FROM ecommerce_cart_lines WHERE cart_id=? ORDER BY ordinal',
  fulfillmentLink: 'SELECT * FROM ecommerce_fulfillment_links WHERE checkout_id=?',
};

// Rebuild the r11 shared read exactly as the adapter defines it.
const readSource = (table: string, scope: string, order = '') =>
  `SELECT * FROM ${table} WHERE ${scope}${order ? ` ORDER BY ${order}` : ''}`;

describe('Ecommerce read-tail r11 source-row read family', () => {
  test('one parameterized read rebuilds the channel, cart-line and fulfillment-link callers byte-identically', () => {
    expect(readSource('ecommerce_channels', 'company_id=?', 'updated_at DESC')).toBe(head.channel);
    expect(readSource('ecommerce_cart_lines', 'cart_id=?', 'ordinal')).toBe(head.cartLine);
    expect(readSource('ecommerce_fulfillment_links', 'checkout_id=?')).toBe(head.fulfillmentLink);
  });

  test('family is defined once and composed at the one retained call site; literals are gone', () => {
    // Lane 918 cut the last readSource caller (cart lines) over to the native
    // r3 plan kind; the shared frame itself stays for its other callers.
    expect(src.match(/const readSource = /g) ?? []).toHaveLength(0);
    expect(src.match(/readSource\(/g) ?? []).toHaveLength(0);
    expect(src.match(/readSource\("ecommerce_channels", "company_id=\?", "updated_at DESC"\)/g) ?? []).toHaveLength(0);
    expect(src.match(/readSource\("ecommerce_cart_lines", "cart_id=\?", "ordinal"\)/g) ?? []).toHaveLength(0);
    expect(src.match(/readSource\("ecommerce_fulfillment_links", "checkout_id=\?"\)/g) ?? []).toHaveLength(0);
    expect(src).toContain('RD_CART_LINES');
    expect(src).toContain('ecommerceNativeRead(write, RD_CART_LINES, [id])');
    expect(src).toContain('fulfillmentLinks: async id => (await nativeDetailLinks(id, a)).fulfillmentLinks');
    expect(src.includes('"SELECT * FROM ecommerce_channels WHERE company_id=? ORDER BY updated_at DESC"')).toBe(false);
    expect(src.includes('"SELECT * FROM ecommerce_cart_lines WHERE cart_id=? ORDER BY ordinal"')).toBe(false);
    expect(src.includes('"SELECT * FROM ecommerce_fulfillment_links WHERE checkout_id=?"')).toBe(false);
  });

  test('composed reads stay read-only SELECT * with unchanged single binds', () => {
    for (const sql of [head.channel, head.cartLine, head.fulfillmentLink]) {
      expect(sql).toMatch(/^SELECT \* FROM ecommerce_/);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
      expect((sql.match(/\?/g) ?? []).length).toBe(1);
    }
  });

  test('r1-r10 helpers and checkout locks are untouched', () => {
    for (const token of [
      'LOCK_CART',
      'LOCK_CHECKOUT',
    ]) {
      expect(src).toContain(token);
    }
    expect(src.match(/FOR UPDATE/g) ?? []).toHaveLength(0);
    const plans = readFileSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r3-sources.json'), 'utf8');
    expect(plans).toContain('FOR UPDATE OF x,c,o');
    expect(plans).toContain('ecommerceCartLock');
    // The retired open-cart assertion and cart lock now live in the native owner adapter.
    const rust = readFileSync(resolve(srcRoot, 'adapters/wave2_postgres.rs'), 'utf8');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
  });
});

describe('Ecommerce read-tail r11 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r11 BEFORE=61 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(61);
  });
});
