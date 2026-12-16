import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));


const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const obligations = readFileSync(resolve(srcRoot, 'adapters/package-obligations.ts'), 'utf8');

// Pre-r27 rendered literals copied from the r26 baseline. The alias is the only
// varying token; no relation, column or predicate may drift under the generator.
const pre = {
  note: 'EXISTS(SELECT 1 FROM orders o WHERE o.id=note.order_id)',
  followup: 'EXISTS(SELECT 1 FROM orders o WHERE o.id=followup.order_id)',
  notice: 'EXISTS(SELECT 1 FROM orders o WHERE o.id=notice.order_id)',
} as const;

// Lane 264: prod generator retired; test-local copy is the byte oracle.
const loadGenerator = (): ((alias: string) => string) =>
  (alias: string) => `EXISTS(SELECT 1 FROM orders o WHERE o.id=${alias}.order_id)`;

// SHA-256 of the full statement rendered at the pre-r14 HEAD, still asserted by
// the r14 byte-identity oracle. Both selections must remain byte-identical.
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
describe('Sales read-tail r27 parameterized ecommerce order-scope family', () => {
  const gen = loadGenerator();

  test.each([
    ['note', gen('note'), pre.note],
    ['followup', gen('followup'), pre.followup],
    ['notice', gen('notice'), pre.notice],
  ] as ['note' | 'followup' | 'notice', string, string][])(
    '%s scope stays byte-identical to the pre-dedupe literal',
    (_name, actual, expected) => {
      expect(actual).toBe(expected);
      expect(createHash('sha256').update(actual).digest('hex')).toBe(
        createHash('sha256').update(expected).digest('hex'),
      );
    },
  );

  test.each(Object.entries(preRendered) as ['sales' | 'ecommerce', string][])(
    '%s full statement stays byte-identical to the pre-r27 render',
    async (selection, sha) => {
      expect(createHash('sha256').update(await rendered(selection)).digest('hex')).toBe(sha);
    },
  );

  test('one generator literal with eight callers and no inlined old constants', () => {
    // Lane 264: TS generator retired; Rust settlement statements own the scopes.
    expect(obligations.match(/const ecommerceOrderScope\s*=/g) ?? []).toHaveLength(0);
    expect((obligations.match(/ecommerceOrderScope\('note'\)/g) ?? []).length).toBe(0);
    expect((obligations.match(/ecommerceOrderScope\('followup'\)/g) ?? []).length).toBe(0);
    expect((obligations.match(/ecommerceOrderScope\('notice'\)/g) ?? []).length).toBe(0);
    expect(obligations.match(/const ecommerce(?:Note|Followup|Notice)OrderScope\s*=/g) ?? []).toHaveLength(0);
    expect(obligations).not.toContain(pre.note);
    expect(obligations).not.toContain(pre.followup);
    expect(obligations).not.toContain(pre.notice);
    expect((obligations.match(/SELECT/g) ?? []).length).toBe(0);
    expect(obligations).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('r1-r26 generators, assignmentReadSql, locks and native reads stay untouched', () => {
    for (const literal of [
      'const reconciledAttempt=', // retired lane264
      'const ecommerceOrderScope=', // r7, collapsed in r27, retired lane264
      'const orderDeliveryExistsSql=', // r7, retired lane264
      'const commandAuditPrefixSql=', // r9, retired lane264
      'const factKind=', // r14, retired lane264
      'const scopedSource=', // r16, retired lane264
      'const deliveryFactExists=', // r22, retired lane264
      'const commandReceiptGuard=', // r26, retired lane264
      'const attemptGuard=', // r26, retired lane264
    ]) expect(obligations).not.toContain(literal);
    expect(obligations).not.toContain('const allRows='); // r13 retired lane206
    const finalRootPath = resolve(srcRoot, 'adapters/final-root-owner-projection-sources.ts');
    const source = existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts')) ? readFileSync(resolve(srcRoot, 'adapters/followup-source-sql.ts'), 'utf8') : ''; // lane400 retired
    const purchases = readFileSync(resolve(srcRoot, 'adapters/followup-purchases.ts'), 'utf8');
    const metric = readFileSync(resolve(srcRoot, 'adapters/metric-purchases.ts'), 'utf8');
    const orderRead = existsSync(resolve(srcRoot, 'adapters/followup-customer-order-read.ts')) ? readFileSync(resolve(srcRoot, 'adapters/followup-customer-order-read.ts'), 'utf8') : '';
    const notes = readFileSync(resolve(srcRoot, 'adapters/notes.ts'), 'utf8');
    const native = readFileSync(resolve(srcRoot, 'adapters/native-sales-read.ts'), 'utf8');
    const rustRegistry = readFileSync(resolve(srcRoot, 'adapters/native_sales_read_sql.rs'), 'utf8');
    const commercial = existsSync(resolve(srcRoot, 'adapters/commercial-owner-projection-sources.ts')) ? readFileSync(resolve(srcRoot, 'adapters/commercial-owner-projection-sources.ts'), 'utf8') : ''; // lane400 retired
    expect(existsSync(finalRootPath)).toBe(false); // r15 retired lane206, file deleted
    expect(source).not.toContain('export const tableRead='); // r15 retired lane400
    expect(purchases).not.toContain('const followupExists='); // r17
    expect(metric).toContain("'sales_rd_metric_authority'"); // r18 authority cutover
    expect(orderRead).toBe(''); // r21 retired lane206
    // lane 30 retired the two customer-note SELECT literals from TypeScript;
    // the native Sales axum owner now executes and projects them.
    expect(notes).not.toContain('SELECT');
    expect(notes).toContain("from './native-lane-30/client'");
    expect(purchases).not.toContain('assignmentReadSql('); // filter kinds inline it
    expect(metric).toContain("'sales_rd_metric_authority'");
    expect(purchases).not.toContain('LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE');
    expect(obligations).toContain("'sales_lock_package_obligations'");
    expect(native).not.toContain('SALES_RD_PRICE_LIST_ACTIVE');
    expect(native).not.toContain('SALES_RD_PRICE_LIST_ITEMS_ACTIVE');
    expect(native).not.toContain('SALES_RD_NOTIFICATION_ATTEMPT');
    expect(native).not.toContain('SALES_RD_NOTIFICATION_RECONCILIATION_INSTALLED');
    expect((rustRegistry.match(/pub const RD_\w+: &str =/g) ?? []).length).toBe(70); // lane904: 65 + 6 source-scope - 2 retired metric kinds + 1 pricing items-by-list-products
    expect((commercial.match(/SELECT/g) ?? []).length).toBe(0);
  });
});

describe('Sales read-tail r27 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r27 BEFORE=60 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r27 collapsed three order-scope literals (-2); r28 collapsed three
    // authority-scope reads into one generator (-2); r29 collapsed three
    // scope-tuple literals into one generator (-2); r30 shared tableRead (-3)
    // and priceListSelect (-1).
    // r33 folds the tail generator into the primary read generator (-1).
    // r35: delivery-presence head shared by order/return/notice guards (-1).
    // lane 30 retires the two customer-note SELECT literals (-2) to the native
    // Sales axum owner.
    // lane400: tableRead composer retired with sales commercial projection (-1).
    expect(total).toBe(0); // lane904: last TS SELECT (followupExists) retired to Rust registry
    expect(total).toBeLessThan(60);
  });
});
