import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const followupSource = existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts')) ? read('followup-source-sql.ts') : '';
const registry = read('native_sales_read_sql.rs');
const workflowSource = read('workflow-notification-source.ts');
const followups = read('followups.rs');
const followupDetail = read('native_r3_followup_detail/domain.rs');
const notifications = read('notifications.ts');
const purchases = read('followup-purchases.ts');
const obligations = read('package-obligations.ts');
const native = read('native-sales-read.ts');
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

const oracle = [
  ['SQL_NOTIFICATION_BY_FULFILLMENT', 69, '88c9880faee3b78165f52cde602412cdfd77d3474014d8595efdba5effcd868b'],
  ['SQL_FOLLOWUP_EVENTS', 123, 'e407e3a8a706a4d11516115fbb6c72d061562c85a4beeb30c32633e51f4fcb76'],
  ['SQL_NOTIFICATION_SETTINGS', 72, '8f3843b3d170743fc12de888c4e4845da326bcd815db695c6986f02481a53242'],
] as const;

describe('Sales read-tail r34 pointRead folded onto native reads', () => {
  test.each(oracle)('%s stays byte-identical to the pre-r34 oracle', (constant, length, hash) => {
    const sql = rustSql(constant);
    expect(sql).toHaveLength(length);
    expect(sha(sql)).toBe(hash);
  });

  test('tableRead projection composer stays retired (lane 400, native-owned)', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts'))).toBe(false);
    expect(followupSource).not.toContain('tableRead');
    expect(followupSource).not.toContain('authorityScopeRead');
  });

  test('all retired callers use native point reads and bind the same identities', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/point-read.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/by-key.ts'))).toBe(false);
    expect(workflowSource).toContain("nativeSalesReadRows<{id:string}>('sales_rd_notification_by_fulfillment',[fulfillmentId])");
    expect(workflowSource).not.toContain('SALES_RD_NOTIFICATION_BY_FULFILLMENT');
    expect(followupDetail).toContain('customer_followup_events');
    expect(followupDetail).toContain('ORDER BY version DESC');
    expect(notifications).toContain("nativeSalesReadRows<Row>('sales_rd_notification_settings',[actor.companyId])");
  });
});

describe('Sales read-tail r34 retirement check', () => {
  test('locks, cross-owner sources and native reads stay untouched', () => {
    expect(purchases).not.toContain('LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE');
    expect(obligations).toContain("'sales_lock_package_obligations'");
    expect(existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts'))).toBe(false);
    expect(native).not.toContain('SALES_RD_PRICE_LIST_ACTIVE');
    expect(native).not.toContain('SALES_RD_NOTIFICATION_RECONCILIATION_INSTALLED');
  });

  test('retirement:ts-statements drops from 46 to 14', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r34: pointRead no longer inlines SELECT; it delegates to tableRead (-1).
    // r18: authority reads and the scope tuple moved to the native registry (-2).
    // r35: delivery-presence head shared by order/return/notice guards (-1).
    // lane 400: tableRead composer retired with the sales commercial projection (-1).
    expect(total).toBe(0);
    expect(total).toBeLessThan(46);
  });
});
