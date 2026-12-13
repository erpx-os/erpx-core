import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registry = read('native_sales_read_sql.rs');
const source = existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts')) ? read('followup-source-sql.ts') : ''; // lane400 retired
const pricing = read('pricing-purchases.ts');
const purchases = read('followup-purchases.ts');
const metric = read('metric-purchases.ts');
const obligations = read('package-obligations.ts');

const literals = {
  actor: '(SELECT ?::text company_id,?::text branch_id,?::text department_id)',
  company: '(SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id)',
  scope: '(SELECT ?::text company_id)',
} as const;
const preRendered = {
  sales: '6e58228f3864bfe8bc0af13a59ec45bb2682081a8c83fef082f610a8a4c9ba5f',
  ecommerce: '3706e17efee2b1ca4f41237de188b66864314297adc4c11a5d7c5ab3e4a29684',
} as const;
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

function rustSql(constant: string): string {
  const start = registry.indexOf(`const ${constant}: &str`);
  expect(start).toBeGreaterThanOrEqual(0);
  let index = registry.indexOf('"', start) + 1;
  let value = '';
  while (index < registry.length) {
    if (registry[index] === '\\') { value += registry[index + 1] === 'n' ? '\n' : registry[index + 1]; index += 2; continue; }
    if (registry[index] === '"') break;
    value += registry[index++];
  }
  return value;
}

describe('Sales read-tail r29 scope-tuple family retired', () => {
  test('the inline scope tuple generator is deleted', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r29-sql.ts'))).toBe(false);
    expect(source).not.toContain('scopeTuple');
    expect(pricing).not.toContain('scopeTuple');
    for (const literal of Object.values(literals)) {
      expect(source).not.toContain(literal);
      expect(pricing).not.toContain(literal);
      expect(obligations).not.toContain(literal);
    }
  });

  test.each(Object.entries(preRendered) as ['sales' | 'ecommerce', string][])(
    '%s full settlement statement stays byte-identical to the pre-r27 render',
    (selection, expected) => {
      const constant = selection === 'sales' ? 'SQL_PACKAGE_SETTLEMENT_SALES' : 'SQL_PACKAGE_SETTLEMENT_ECOMMERCE';
      expect(sha(rustSql(constant))).toBe(expected);
    },
  );

  test('authority callers use the native tuple-bearing reads', () => {
    expect(pricing).toContain('sales_rd_pricing_scope_read');
    expect(purchases).toContain("'sales_rd_followup_authority'");
    expect(metric).toContain("'sales_rd_metric_authority'");
    expect(source).not.toContain('export const tableRead='); // retired lane400
  });

  test('retirement:ts-statements stays strictly below the r28 BEFORE=56 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    // lane400: tableRead composer retired with sales commercial projection (-1).
    expect(total).toBe(0);
    expect(total).toBeLessThan(56);
  });
});
