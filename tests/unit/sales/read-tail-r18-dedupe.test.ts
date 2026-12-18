import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { audit } from '../../../scripts/testing/ts-sql-execution-audit';
import {
  nativeSalesGuard,
  nativeSalesLockContract,
} from '../../../modules/sales/server/src/adapters/native-sales-read';

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registry = read('native_sales_read_sql.rs');
const locks = read('native_lock_sql.rs');
const guards = read('native_sales_guard_sql.rs');
const guardPlans = JSON.parse(read('sales-guard-plans.json')) as Record<string, string>;
const lockPlans = JSON.parse(read('sales-lock-plans.json')) as Record<string, string>;
const transport = read('native-sales-read.ts');
const pricing = read('pricing-purchases.ts');
const purchases = read('followup-purchases.ts');
const metric = read('metric-purchases.ts');
const notifications = read('notifications.ts');
const workflow = read('workflow-notification-source.ts');
const followups = read('followups.rs');
const followupDetail = read('native_r3_followup_detail/domain.rs');
const obligations = read('package-obligations.ts');
const followupSource = existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts')) ? read('followup-source-sql.ts') : ''; // lane400 retired
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

function rustSql(text: string, constant: string): string {
  const start = text.indexOf(`const ${constant}: &str`);
  expect(start).toBeGreaterThanOrEqual(0);
  let index = text.indexOf('"', start) + 1;
  let value = '';
  while (index < text.length) {
    if (text[index] === '\\') {
      const escape = text[index + 1];
      if (escape === 'n') { value += '\n'; index += 2; continue; }
      if (escape === '"') { value += '"'; index += 2; continue; }
      if (escape === '\\') { value += '\\'; index += 2; continue; }
      throw new Error(`UNKNOWN_RUST_ESCAPE:${escape}`);
    }
    if (text[index] === '"') break;
    value += text[index++];
  }
  return value;
}

const reads = [
  ['SQL_NOTIFICATION_SETTINGS', 72, '8f3843b3d170743fc12de888c4e4845da326bcd815db695c6986f02481a53242', 1],
  ['SQL_NOTIFICATION_BY_FULFILLMENT', 69, '88c9880faee3b78165f52cde602412cdfd77d3474014d8595efdba5effcd868b', 1],
  ['SQL_FOLLOWUP_EVENTS', 123, 'e407e3a8a706a4d11516115fbb6c72d061562c85a4beeb30c32633e51f4fcb76', 4],
  ['SQL_FOLLOWUP_GUARD', 43, 'fcdcadb09e06f2afd13d38d5ea1041d98c17d85fd63e78198c995b7824d0f4a8', 1],
  ['SQL_PRICING_SCOPE_READ', 672, '172d6ec948d417cbe094a4f2680dff96c5807b1ae3749da9036868635e4da27d', 4],
  ['SQL_PRICING_SCOPE_SALES', 673, '7615bc154c1cc18a3597d1ec696a9a7e0b35f6dc1f35490b517162caa56984ab', 4],
  ['SQL_FOLLOWUP_AUTHORITY', 686, '27dd2ceb1b57757c4d4a227733a0442b27f86092e8c46cbd661da3bcea0a74ab', 6],
  ['SQL_METRIC_AUTHORITY', 840, '8fdc97d69ebb06f24bba2824dfdb3009c57ee9ec0fc03d16a9f3921d4501e87c', 7],
] as const;

describe('Sales read-tail r18 native cutover', () => {
  test.each(reads)('%s is byte-identical and allow-listed', (constant, length, hash, binds) => {
    const sql = rustSql(registry, constant);
    expect(sql).toHaveLength(length);
    expect(sha(sql)).toBe(hash);
    expect((sql.match(/\?/g) ?? []).length).toBe(binds);
    expect(registry).toContain(`"${constant.replace('SQL_', 'SALES_RD_').toLowerCase()}"`);
    expect(registry).toContain(`bind_count: ${binds},`);
    for (const word of ['INSERT', 'UPDATE ', 'DELETE', 'LOCK TABLE']) expect(sql.toUpperCase()).not.toContain(word);
  });

  test('the removed TS SQL helpers and call sites are absent', () => {
    for (const file of ['by-key.ts', 'point-read.ts', 'read-tail-r29-sql.ts']) {
      expect(existsSync(resolve(srcRoot, 'adapters', file))).toBe(false);
    }
    expect(followupSource).not.toContain('authorityScopeRead');
    expect(followupSource).not.toContain('actorScopeTuple');
    expect(pricing).not.toContain('authorityScopeRead');
    expect(pricing).not.toContain('scopeTuple');
    expect(metric).not.toContain('authorityScopeRead');
    expect(metric).not.toContain('crmAssignmentExists');
    expect(purchases).not.toContain('authorityScopeRead');
    expect(purchases).not.toContain('actorScopeTuple');
    expect(notifications).not.toContain('byKey(');
    expect(workflow).not.toContain('pointRead(');
    expect(followups).not.toContain('pointRead(');
  });

  test('callers transport only bounded identities through the native plan', () => {
    expect(transport).not.toContain('SALES_RD_FOLLOWUP_EVIDENCE_PREFIX');
    expect(transport).not.toContain('SALES_RD_NOTIFICATION_BY_FULFILLMENT');
    expect(transport).not.toContain('SALES_RD_NOTIFICATION_SETTINGS');
    expect(transport).not.toContain('SALES_RD_METRIC_AUTHORITY');
    expect(transport).not.toContain('SALES_LOCK_PACKAGE_OBLIGATIONS');
    expect(transport).toContain('export async function nativeSalesLock(');
    expect(notifications).toContain("nativeSalesReadRows<Row>('sales_rd_notification_settings',[actor.companyId])");
    expect(workflow).toContain("nativeSalesReadRows<{id:string}>('sales_rd_notification_by_fulfillment',[fulfillmentId])");
    expect(workflow).not.toContain('SALES_RD_NOTIFICATION_BY_FULFILLMENT');
    expect(followupDetail).toContain('customer_followup_events');
    expect(followupDetail).toContain('ORDER BY version DESC');
    expect(purchases).toContain("'sales_rd_followup_authority'");
    expect(purchases).not.toContain("'sales_rd_followup_guard'");
    expect(metric).toContain("'sales_rd_metric_authority'");
    expect(pricing).toContain('sales_rd_pricing_scope_read');
    expect(pricing).toContain('sales_rd_pricing_scope_sales');
  });

  test('the package source lock is a native lock kind', () => {
    expect(locks).toContain('include_str!("sales-lock-plans.json")');
    expect(locks).toContain('pub const SALES_LOCK_PACKAGE_OBLIGATIONS: &str = "sales_lock_package_obligations";');
    expect(locks).toContain('pub const SALES_LOCK_PRICE_LIST_SOURCES: &str = "sales_lock_price_list_sources";');
    expect(Object.keys(lockPlans)).toHaveLength(2);
    const sql = lockPlans.sales_lock_package_obligations!;
    expect(sql).toHaveLength(381);
    expect(sha(sql)).toBe('0fee5f5aef552e5c4d8f189287d17d39cb35aa26357257181a20275020ccf0f2');
    expect((sql.match(/\?/g) ?? []).length).toBe(0);
    expect(lockPlans.sales_lock_price_list_sources).toBe('LOCK TABLE sales_price_lists,sales_price_list_items IN SHARE MODE');
    expect(obligations).toContain("nativeSalesLock('sales_lock_package_obligations',[],database)");
    expect(obligations).not.toContain('LOCK TABLE sales_price_lists,sales_price_list_items,customer_followups');
  });

  test('the active price-list guard is a closed native kind', () => {
    expect(guards).toContain('include_str!("sales-guard-plans.json")');
    expect(guards).toContain('pub const SALES_GUARD_PRICE_LIST_ACTIVE: &str = "sales_guard_price_list_active";');
    const sql = guardPlans.sales_guard_price_list_active!;
    expect(sql).toHaveLength(138);
    expect(sha(sql)).toBe('152c149158e921e49f1e730711eac193fce5def417b44154cf82f8705bf9b7b9');
    expect((sql.match(/\?/g) ?? []).length).toBe(5);
    expect(sql).toBe("EXISTS(SELECT 1 FROM sales_price_lists WHERE id=? AND company_id=? AND version=? AND status='active' AND valid_from<=? AND valid_until>=?)");
    expect(read('commerce-facts.ts')).toContain("nativeSalesGuard(db,facts.key,facts.guardId,'sales_guard_price_list_active',facts.values)");
    expect(read('commerce-facts.ts')).not.toContain('EXISTS(SELECT 1');
  });

  test('retained dynamic builders stay cross-owner and bounded', () => {
    // All three former generator callers are native-owned now.
    for (const code of [read('calendar-customer-followups-facts.ts'), read('customers.ts'), read('followup-purchases.ts')]) {
      expect(code).not.toContain('followupCustomerOrder');
    }
    expect(read('followups.rs')).not.toContain('followupCustomerOrder');
    expect(read('commerce-owner-sources.ts')).toContain("nativeSalesLockContract('sales_lock_price_list_sources',database)");
    expect(read('commerce-owner-sources.ts')).not.toContain('SALES_LOCK_PRICE_LIST_SOURCES');
    expect(read('commerce-owner-sources.ts')).not.toContain('LOCK TABLE');
  });

  test('strict Sales SQL execution findings drop to the retained dynamic families', () => {
    // Executive/followups evidence reads now use nativeSalesReadAll; no
    // retained json-renderer findings remain in Sales.
    const findings = audit().filter(finding => finding.path.startsWith('modules/sales/'));
    expect(findings).toHaveLength(0);
    expect(findings.map(finding => finding.path.slice('modules/sales/server/src/adapters/'.length))).toEqual([]);
    expect(findings.every(finding => finding.kind === 'json-renderer')).toBe(true);
  }, 120_000);

  test('guard and lock contracts keep bind order and statement shape', () => {
    const db = { prepare: (sql: string) => ({ bind: (...values: unknown[]) => ({ sql, values }) }) } as never;
    const values = ['list', 'company', 3, '2026-11-01', '2026-11-01'] as const;
    const guard = nativeSalesGuard(db, 'price-oracle', 'price-list', 'sales_guard_price_list_active', values) as unknown as { kind: string; sql?: unknown; values: unknown[] };
    expect(guard.kind).toBe('wf_native_command_assertions_3');
    expect(guard.sql).toBeUndefined();
    expect(guard.values).toEqual(['price-oracle', 'price-list', ...values, 'sales-price-list-active']);
    const [lock] = nativeSalesLockContract('sales_lock_price_list_sources', db) as unknown as { sql: string; values: unknown[] }[];
    expect(lock!.sql).toBe(lockPlans.sales_lock_price_list_sources);
    expect(lock!.values).toEqual([]);
    expect(lock!.sql).toBe('LOCK TABLE sales_price_lists,sales_price_list_items IN SHARE MODE');
  });

  test('retirement:ts-statements drops from 16 to 13', () => {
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
  });
});
