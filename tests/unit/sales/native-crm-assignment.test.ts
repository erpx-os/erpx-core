import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registry = read('native_sales_read_sql.rs');
const metric = read('metric-purchases.ts');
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

const families = [
  ['PLAIN', 'SQL_CRM_ASSIGNMENT_PLAIN', 'sales_rd_crm_assignment_plain', '5bc9629ac3f8ebadd9419e0170858bafe2041a1c5fda556ee1aae7ce20941288'],
  ['ALIASED', 'SQL_CRM_ASSIGNMENT_ALIASED', 'sales_rd_crm_assignment_aliased', '5aeb0f3f81af8be5e4ab51fbff65336915defd1278688c67dc4c586ff039cb10'],
] as const;

describe('native Sales CRM assignment predicates', () => {
  test.each(families)('%s predicate is byte-identical and allow-listed', (_name, constant, kind, hash) => {
    const sql = rustSql(constant);
    expect(createHash('sha256').update(sql).digest('hex')).toBe(hash);
    expect((sql.match(/\?/g) ?? []).length).toBe(1);
    expect(registry).toContain(`"${kind}"`);
    expect(registry).toContain('bind_count: 0,');
    expect(sql.toUpperCase()).not.toMatch(/INSERT|UPDATE |DELETE|LOCK TABLE/);
  });

  test('TS metric adapter plans both predicates in Rust', () => {
    expect(transport).not.toContain('SALES_RD_CRM_ASSIGNMENT_PLAIN');
    expect(transport).not.toContain('SALES_RD_CRM_ASSIGNMENT_ALIASED');
    expect(metric).toContain("'sales_rd_metric_authority'");
    expect(metric).toContain('nativeSalesReadRows<{allowed:boolean}>');
    expect(metric).not.toContain('crmAssignmentExists');
    expect(metric).not.toContain('jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array');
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
    expect(read('followup-purchases.ts')).not.toContain('const followupExists=');
    expect(read('followup-purchases.ts').match(/LOCK TABLE/g) ?? []).toHaveLength(0);
    expect(obligations).toContain("'sales_lock_package_obligations'");
  });
});
