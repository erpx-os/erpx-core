import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const src = readFileSync(resolve(srcRoot, 'adapters/package-obligations.ts'), 'utf8');

describe('Sales read-tail r13 allRows generator family', () => {
  test('the family is retired: no allRows generator or settlement sources remain', () => {
    expect(src).not.toContain('salesPackageSettlementSources');
    expect(src.match(/const allRows=/g) ?? []).toHaveLength(0);
    expect(src.match(/allRows\('/g) ?? []).toHaveLength(0);
    expect(src).not.toMatch(/'SELECT \* FROM (customer_followups|commerce_customer_notifications|sales_notification_execution_authorizations)/);
  });

  test('source locks stay independent and untouched', () => {
    expect(src).toContain("'sales_lock_package_obligations'");
    expect(src).toContain('salesCommerceSettlementSourceReadLocks(database)');
    expect(src).toContain('crmFinanceSourceReadLocks(database)');
    // Lane 264: the r7-r26 TS generator locals are retired; the native
    // settlement registry owns the statements.
    expect(src).not.toContain('const factKind=');
    expect((src.match(/SELECT/g) ?? []).length).toBe(0);
    expect(src).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
});

describe('Sales read-tail r13 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r13 BEFORE=97 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(97);
  });
});
