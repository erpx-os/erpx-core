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

describe('native Sales followup metric reads', () => {
  test('retired fragment kinds are gone from the Rust registry', () => {
    expect(registry).not.toContain('"sales_rd_followup_metric_projection"');
    expect(registry).not.toContain('"sales_rd_followup_metric_source"');
    expect(registry).not.toContain('RD_FOLLOWUP_METRIC_PROJECTION');
    expect(registry).not.toContain('RD_FOLLOWUP_METRIC_SOURCE');
    expect(registry).toContain('"sales_rd_followup_metric_prefix"');
  });

  test('TS adapter returns gate-checked binds and plans nothing', () => {
    expect(transport).toContain('export async function nativeSalesPlan(');
    expect(transport).not.toContain('SALES_RD_FOLLOWUP_METRIC_PROJECTION');
    expect(transport).not.toContain('SALES_RD_FOLLOWUP_METRIC_SOURCE');
    expect(metric).not.toContain('nativeSalesPlan');
    expect(metric).not.toContain('sales_rd_followup_metric_projection');
    expect(metric).not.toContain('sales_rd_followup_metric_source');
    expect(metric).toContain('return {sql:"",args:enforced?[actor.assignmentId,actor.userId,actor.role,actor.assignmentId]:[] as unknown[]};');
    expect(metric).not.toContain('WITH sales_metric_clock');
    expect(metric).not.toContain('purchasedCapabilityPredicate');
    expect(metric).toContain("'sales_rd_metric_authority'");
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
