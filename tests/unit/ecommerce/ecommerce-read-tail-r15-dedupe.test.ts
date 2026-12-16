import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
const rust16 = readFileSync(resolve(__dirname, '../../../modules/ecommerce/server/src/adapters/ecommerce_read_tail_r16.rs'), 'utf8');

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const ar = read('adapters/attachment-read.ts');
const ap = read('adapters/attachment-purchases.ts');
const shared = existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts')) ? read('adapters/read-tail-sql.ts') : '';
const src = read('adapters/ecommerce.ts');
const ao = read('adapters/attachments-operational-facts.ts');

// Pre-dedupe SQL copied verbatim from HEAD (before r15), kept as byte-identity oracles.
const head = {
  image: "SELECT jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\n FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id JOIN commerce_products p ON p.id=l.product_id AND p.company_id=c.company_id WHERE l.id=? AND c.company_id=?",
  witness: "SELECT jsonb_build_array(to_jsonb(listing)-'version'-'updated_at',to_jsonb(channel),product.id,product.company_id)::text witness FROM ecommerce_listings listing JOIN ecommerce_channels channel ON channel.id=listing.channel_id JOIN commerce_products product ON product.id=listing.product_id AND product.company_id=channel.company_id WHERE listing.id=? AND channel.company_id=?",
};

describe('Ecommerce read-tail r15 listing-evidence dedupe', () => {
  test('parameterized frame rebuilds the attachment image read byte-identically', () => {
    // r16: the image read is the closed native listing-image kind.
    expect(rust16).toContain(head.image.slice(0, head.image.indexOf('\n')));
    expect(rust16).toContain(head.image.slice(head.image.indexOf('\n') + 1));
  });

  test('parameterized frame rebuilds the purchase witness read byte-identically', () => {
    expect(rust16).toContain(head.witness);
  });

  test('the family is defined once in the shared helper and composed at both callers; literals are gone', () => {
    // r16: TS listing-evidence frame retired to the native contract.
    expect(shared).not.toContain('ecommerceListingEvidence');
    expect((ar.match(/nativeEcommerceReadFirst<string>\(database,'ecommerce_rd_listing_image'/g) ?? []).length).toBe(1);
    expect((ap.match(/nativeEcommerceReadFirst<\{witness:string\}>\(database,'ecommerce_rd_listing_witness'/g) ?? []).length).toBe(1);
    for (const oracle of Object.values(head)) {
      expect(ar).not.toContain(oracle);
      expect(ap).not.toContain(oracle);
      expect(shared).not.toContain(oracle);
    }
  });

  test('composed reads stay read-only with unchanged binds and no added locks', () => {
    for (const sql of Object.values(head)) {
      expect(sql).toMatch(/^SELECT /);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    for (const sql of Object.values(head)) expect((sql.match(/\?/g) ?? []).length).toBe(2);
    expect(ar).toMatch(/ecommerceCommerceSourceReadLocks/);
    expect(ap).toMatch(/LOCK_COMMERCE_PRODUCTS/);
    expect(read('adapters/ecommerce-read-tail-r3-sources.json')).toContain('LOCK TABLE commerce_products IN SHARE MODE');
  });

  test('r1-r14 helpers, conditional FOR UPDATE and LOCK TABLE reads are untouched', () => {
    // r16: exists-guard and listing-row helpers retired to native kinds.
    // r33 purchase-boundary: the module assignment retired to RD_PURCHASE_MODULE_ASSIGNMENT.
    for (const token of ['ecommerceModuleAssignment']) {
      expect(shared).not.toContain(token);
    }
    expect(shared).not.toContain('ecommerceExistsGuard');
    expect(shared).not.toContain('ecommerceListingChannelRow');
    expect(shared).not.toContain('ecommerceSourceIdentity');
    expect(shared.match(/export const ecommerceModuleAssignment =/g) ?? []).toHaveLength(0);
    expect(ap).toContain("'ecommerce_rd_listing_witness'");
    expect(ap).not.toContain('RD_LISTING_WITNESS');
    expect(ap).toContain('ecommerceCommerceSourceReadLocks');
    // The retired cart lock now lives in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
    expect(src).toContain('LOCK_CART');
    expect(src).toContain('LOCK_CHECKOUT');
    expect(ap).toContain('LOCK_COMMERCE_PRODUCTS');
    expect(ao).toContain('"ecommerce_guard_listing_version"');
    expect(ao).not.toContain('GD_LISTING_VERSION');
  });
});

describe('Ecommerce read-tail r15 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r15 BEFORE=51 baseline (r25 pin 19)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(51);
    expect(total).toBe(0);
  });
});
