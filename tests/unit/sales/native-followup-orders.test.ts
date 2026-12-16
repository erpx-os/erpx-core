import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registry = read('native_sales_read_sql.rs');
const purchases = read('followup-purchases.ts');
const transport = read('native-sales-read.ts');
const obligations = read('package-obligations.ts');

function rustSql(constant: string): string {
  const marker = `const ${constant}: &str = "`;
  const at = registry.indexOf(marker);
  expect(at).toBeGreaterThanOrEqual(0);
  const end = registry.indexOf('";', at + marker.length);
  expect(end).toBeGreaterThan(at);
  return registry.slice(at + marker.length, end).replace(/\\"/g, '"');
}

describe('native Sales followup orders source', () => {
  test('retired orders literal is byte-identical in the Rust registry', () => {
    const sql = rustSql('SQL_FOLLOWUP_ORDERS');
    expect(sql).toHaveLength(476);
    expect(createHash('sha256').update(sql).digest('hex')).toBe(
      '08324423ee9ace5ba060076c8e19d2dc1515d11675e68c33ff2f366ad38ec8b0',
    );
    expect((sql.match(/\?/g) ?? []).length).toBe(0);
    expect(sql).toContain("actual.kind IN ('quote','sales')");
    expect(registry).toContain('"sales_rd_followup_orders"');
    expect(registry).toContain('bind_count: 0,');
    expect(sql.toUpperCase()).not.toMatch(/INSERT|UPDATE |DELETE|LOCK TABLE/);
  });

  test('TS composes the owner-planned source with no SQL mirror', () => {
    expect(transport).not.toContain('SALES_RD_FOLLOWUP_ORDERS');
    expect(purchases).not.toContain('followupOrders');
    expect(purchases).not.toContain('followupPurchaseRows');
    // The follow-up filter read is native-owned now; both TS composers retired.
    expect((purchases.match(/await followupOrders\(\)/g) ?? []).length).toBe(0);
    expect((purchases.match(/await followupPurchaseRows\(\)/g) ?? []).length).toBe(0);
    expect(purchases).toContain("'sales_rd_followup_filter_purchase_read_sales'");
    expect(purchases).not.toContain('const orders=`SELECT');
    expect(purchases).not.toContain('crmCommerceOrderSources');
    expect(purchases).not.toContain('crmFinanceCustomerSources');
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
    expect(purchases).not.toContain('const followupExists=');
    expect(purchases.match(/LOCK TABLE/g) ?? []).toHaveLength(0);
    expect(purchases).not.toContain('LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE');
    expect(obligations).toContain("'sales_lock_package_obligations'");
  });
});
