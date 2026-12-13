import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));


const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registry = read('native_sales_read_sql.rs');
const purchases = read('notification-purchases.ts');
const transport = read('native-sales-read.ts');
const obligations = read('package-obligations.ts');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const unescape = (value: string) =>
  value.replace(/\\n/g, '\n').replace(/\\"/g, '"').replace(/\\\\/g, '\\');
function rustSql(constant: string): string {
  const marker = `const ${constant}: &str = "`;
  const at = registry.indexOf(marker);
  expect(at).toBeGreaterThanOrEqual(0);
  const end = registry.indexOf('";', at + marker.length);
  expect(end).toBeGreaterThan(at);
  return unescape(registry.slice(at + marker.length, end));
}

const families = [
  ['DEV', 'SQL_NOTIFICATION_SOURCE_DEV', 'sales_rd_notification_source_dev', 1438, '6e7549ae15e02405837a5c54303e1586b55d8bdb56fae07350577f4172af1d50'],
  ['PROD', 'SQL_NOTIFICATION_SOURCE_PROD', 'sales_rd_notification_source_prod', 1439, 'c1c3cacfdd40fb256879ac629c66a776dad7791086467ed0f84b774c77491d68'],
] as const;

describe('native Sales notification source reads', () => {
  test.each(families)('%s statement is byte-identical and allow-listed', (_name, constant, kind, length, hash) => {
    const sql = rustSql(constant);
    expect(sql).toHaveLength(length);
    expect(sha(sql)).toBe(hash);
    expect((sql.match(/\?/g) ?? []).length).toBe(1);
    expect(sql).toContain('FROM commerce_customer_notifications n');
    expect(registry).toContain(`"${kind}"`);
    expect(registry).toContain('bind_count: 1,');
    for (const word of ['INSERT', 'UPDATE ', 'DELETE', 'LOCK TABLE']) expect(sql.toUpperCase()).not.toContain(word);
  });

  test('the two environment variants differ only in the feature predicate', () => {
    const dev = rustSql('SQL_NOTIFICATION_SOURCE_DEV');
    const prod = rustSql('SQL_NOTIFICATION_SOURCE_PROD');
    expect(dev.length + 1).toBe(prod.length);
    expect(dev.replace('TRUE release_ready', 'FALSE release_ready')).toBe(prod);
    expect(prod).toContain('release_ready');
  });

  test('TS adapter selects the owner kind by environment with no SQL mirror', () => {
    expect(transport).not.toContain('SALES_RD_NOTIFICATION_SOURCE_DEV');
    expect(transport).not.toContain('SALES_RD_NOTIFICATION_SOURCE_PROD');
    expect(purchases).toContain("const kind=process.env.NODE_ENV==='production'?'sales_rd_notification_source_prod':'sales_rd_notification_source_dev';");
    expect(purchases).toContain('nativeSalesReadRows<SalesNotificationSource>(kind,[id])');
    expect(purchases).not.toContain('jsonb_build_array(n.id');
    expect(purchases).not.toContain('scheduledFeaturePredicate');
    expect(purchases).not.toContain('salesNotificationDeliverySources');
    expect(purchases).not.toContain('salesNotificationCustomerSources');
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
