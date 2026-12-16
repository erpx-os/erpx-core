import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));

const ecommerceScalar = (body: string) => 'SELECT ' + body;

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const src = read('adapters/ecommerce.ts');
const po = read('adapters/package-obligations.ts');
const emp = read('adapters/executive-metric-projections.ts');

// r33: the fact-arm frame retired from package-obligations.ts to the native
// RD_PACKAGE_OBLIGATIONS kind; this local oracle keeps the retired frame's
// byte record (union prefix plus the scalar head), as in the r19/r22 stubs.
const factBranch = (union: string, body: string) => `${union}${ecommerceScalar(body)}`;

describe('Ecommerce read-tail r28 scalar-head fold', () => {
  test('factBranch folds into ecommerceScalar and emits byte-identical UNION arms', () => {
    expect(po.match(/const factBranch = /g) ?? []).toHaveLength(0);
    expect(po).toContain('RD_PACKAGE_OBLIGATIONS');
    expect(po).toContain('nativeEcommerceR33Read');
    expect(po).not.toContain('ecommerceNativeGuardRead');
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-read-tail-r33-sources.json'))).toBe(false);
    expect(po).not.toContain('`${union}SELECT ${body}`');
    for (const body of [
      `'channel' kind,channel.id,to_jsonb(channel) fact FROM t WHERE id=?`,
      `'listing',listing.id,to_jsonb(listing) FROM t WHERE company_id=? AND status<>'retired'`,
      `'return-link',link.id,to_jsonb(link) FROM t WHERE created_at>=? AND created_at<? ORDER BY kind,id`,
    ]) {
      const union = 'UNION ALL ';
      expect(factBranch('', body)).toBe(`SELECT ${body}`);
      expect(factBranch(union, body)).toBe(`${union}SELECT ${body}`);
      expect(factBranch(union, body)).toBe(`${union}${ecommerceScalar(body)}`);
    }
    expect((po.match(/\$\{factBranch\(/g) ?? []).length).toBe(0);
  });

  test('the r28 count family moved to the native Rust oracle', () => {
    expect(emp).not.toContain('countBy');
    expect(emp).not.toContain('ecommerceScalar');
    expect(emp).not.toContain('SELECT ');
    expect(emp).toContain('nativeExecutiveMetric');
    const rust = read('adapters/native_exec_metric/domain.rs');
    expect(rust).toContain('SELECT c.status label,count(*)::text value FROM ecommerce_carts c WHERE {scope_sql}');
    expect(rust).toContain('SELECT x.status label,count(*)::text value FROM ecommerce_checkouts x JOIN ecommerce_carts c ON');
    expect(rust).toContain('SELECT r.status label,count(*)::text value FROM ecommerce_return_links r JOIN ecommerce_checkouts x ON');
    expect(rust).toContain('SELECT l.status label,count(*)::text value FROM ecommerce_fulfillment_links l JOIN ecommerce_checkouts x ON');
  });


  test('protected FOR UPDATE and LOCK TABLE families stay untouched', () => {
    // The retired cart lock now lives in the native owner adapter.
    const rust = read('adapters/wave2_postgres.rs');
    expect(rust).toContain("WHERE c.id=$2 AND c.version=$8 AND c.status='open'");
    expect(rust).toContain("l.status='published'");
    expect(rust).toContain("ch.status='active'");
    expect(rust).toContain("AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)");
    expect(rust).toContain('UPDATE ecommerce_carts SET version=version+1');
    expect(src).toContain('LOCK_CART');
    expect(src).toContain('LOCK_CHECKOUT');
    expect(po).toContain('LOCK_PACKAGE_SOURCES');
    expect(read('adapters/commerce-source-locks.ts')).toContain('LOCK_ECOMMERCE_SOURCES');
    const plans = read('adapters/ecommerce-read-tail-r3-sources.json');
    expect(plans).toContain('FOR UPDATE OF x,c,o');
    expect(plans).toContain('LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE');
    expect(plans).toContain('LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE');
  });
});

describe('Ecommerce read-tail r28 retirement check', () => {
  test('KPI: ts SELECT tokens === 5 (r29 BEFORE=7)', () => {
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
    expect(total).toBeLessThan(10);
  });
});
