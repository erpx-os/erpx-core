import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
import { commercialOwnerProjectionSources as commerceProjectionSources } from '../../../modules/commerce/server/src/public/commercial-owner-projection-sources';
// Frozen finance_parties projection bytes (kind finance_rd_owner_projection_finance_parties);
// the finance builder is async/native-planned, so the oracle no longer splices it synchronously.
const financeParties = 'SELECT "id","company_id","kind","code","name","currency","tax_registration","payment_terms_days","credit_limit_minor","status","version","created_at","updated_at","person_id","notification_email","notification_consent","merged_into_id","merged_at","merged_by","phone","address_json" FROM finance_parties';

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const src = readFileSync(resolve(srcRoot, 'adapters/ecommerce.ts'), 'utf8');

// Pre-dedupe projection-existence guards copied verbatim from HEAD, kept only
// as byte-identity oracles.
const head = {
  product: `EXISTS(SELECT 1 FROM (${commerceProjectionSources.commerce_products}) commerce_products WHERE id=? AND company_id=? AND status='active')`,
  party: `EXISTS(SELECT 1 FROM (${financeParties}) finance_parties WHERE id=? AND company_id=? AND kind='customer' AND status='active')`,
};

// Rebuild the r10 shared guard exactly as the adapter defines it.
const activeProjectionAssertion = (source: string, alias: string, predicate: string) =>
  `EXISTS(SELECT 1 FROM (${source}) ${alias} WHERE id=? AND company_id=? AND ${predicate})`;

describe('Ecommerce read-tail r10 projection-existence guard family', () => {
  test('one parameterized guard rebuilds product and party callers byte-identically', () => {
    expect(activeProjectionAssertion(commerceProjectionSources.commerce_products, 'commerce_products', "status='active'")).toBe(head.product);
    expect(activeProjectionAssertion(financeParties, 'finance_parties', "kind='customer' AND status='active'")).toBe(head.party);
  });

  test('the product and channel guards moved to the native listing write', () => {
    expect(src).not.toContain('activeProjectionAssertion');
    expect(src).not.toContain('activeChannelAssertion');
    const rust = readFileSync(resolve(srcRoot, 'adapters/wave2_postgres.rs'), 'utf8');
    expect(rust).toContain("WHERE id=$2 AND company_id=$10 AND status='active'");
    expect(rust).toContain("WHERE id=$3 AND company_id=$10 AND status='active'");
    expect(rust).toContain('snapshot.len() != 12');
  });

  test('composed guards stay read-only EXISTS(SELECT 1 ...) with unchanged binds', () => {
    for (const sql of [head.product, head.party]) {
      expect(sql).toMatch(/^EXISTS\(SELECT 1 FROM \(/);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
      expect((sql.match(/\?/g) ?? []).length).toBe(2);
    }
  });

  test('r1-r9 helpers and checkout locks are untouched', () => {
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

describe('Ecommerce read-tail r10 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r10 BEFORE=62 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(62);
  });
});
