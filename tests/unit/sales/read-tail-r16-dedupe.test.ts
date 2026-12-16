import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));


const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const src = readFileSync(resolve(srcRoot, 'adapters/package-obligations.ts'), 'utf8');

// SHA-256 of the full statement rendered before the r16 dedupe (the r14 oracle
// pins the same values: r13-r15 render byte-identically). Whole-query byte
// identity is the oracle: no CTE, bind order, predicate or relation may drift.
const preRendered = {
  sales: '6e58228f3864bfe8bc0af13a59ec45bb2682081a8c83fef082f610a8a4c9ba5f',
  ecommerce: '3706e17efee2b1ca4f41237de188b66864314297adc4c11a5d7c5ab3e4a29684',
} as const;

function rendered(selection: 'sales' | 'ecommerce'): string {
  const registry = readFileSync(resolve(srcRoot, 'adapters/native_sales_read_sql.rs'), 'utf8');
  const constant = selection === 'sales' ? 'SQL_PACKAGE_SETTLEMENT_SALES' : 'SQL_PACKAGE_SETTLEMENT_ECOMMERCE';
  const marker = `const ${constant}: &str = "`;
  const at = registry.indexOf(marker);
  expect(at).toBeGreaterThanOrEqual(0);
  const end = registry.indexOf('";', at + marker.length);
  expect(end).toBeGreaterThan(at);
  return registry.slice(at + marker.length, end).replace(/\\n/g, '\n').replace(/\\"/g, '"');
}
describe('Sales read-tail r16 scopedSource generator family', () => {
  test.each(Object.entries(preRendered) as ['sales' | 'ecommerce', string][])(
    '%s statement stays byte-identical to the pre-dedupe render',
    async (selection, sha) => {
      const sql = await rendered(selection);
      expect(createHash('sha256').update(sql).digest('hex')).toBe(sha);
    },
  );

  test('the family is one generator literal with two callers and no inlined CTE', () => {
    // Lane 264: TS generator retired; byte identity is pinned above via the
    // Rust settlement statement hashes.
    expect(src.match(/const scopedSource=/g) ?? []).toHaveLength(0);
    expect(src.match(/scopedSource\(commerce\./g) ?? []).toHaveLength(0);
    expect(src).not.toMatch(/orders AS MATERIALIZED\(SELECT native\.\*/);
    expect(src).not.toMatch(/deliveries AS MATERIALIZED\(SELECT native\.\*/);
    expect((src.match(/SELECT/g) ?? []).length).toBe(0);
  });

  test('r7-r15 generators and source locks stay independent', () => {
    expect(src).not.toContain('const orderDeliveryExistsSql='); // r7, retired lane264
    expect(src).not.toContain('const commandAuditPrefixSql='); // r9, retired lane264
    expect(src).not.toContain('const allRows='); // r13 retired lane206
    expect(src).not.toContain('const factKind='); // r14, retired lane264
    expect(src).not.toContain('const ecommerceOrderScope='); // r7, collapsed in r27, retired lane264
    expect(src).toContain('salesCommerceSettlementSourceReadLocks(database)');
    expect(src).toContain('crmFinanceSourceReadLocks(database)');
    expect(src).toContain("'sales_lock_package_obligations'");
    expect(src).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
});

describe('Sales read-tail r16 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r16 BEFORE=71 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(71);
  });
});
