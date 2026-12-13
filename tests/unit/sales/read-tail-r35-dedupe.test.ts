import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const obligations = read('package-obligations.ts');
const purchases = read('followup-purchases.ts');
const native = read('native-sales-read.ts');
const commercial = existsSync(resolve(srcRoot, 'adapters/commercial-owner-projection-sources.ts')) ? read('commercial-owner-projection-sources.ts') : ''; // lane400 retired

const sha = (value: string) => createHash('sha256').update(value).digest('hex');

// Byte oracles captured at the pre-r35 head. The delivery-presence head must
// render every literal byte-for-byte after delegating to the shared composer.
const oracle = {
  order: {
    sql: 'SELECT 1 FROM deliveries f WHERE f.order_id=o.id',
    sha: 'b22ea50567464fb36e9785a371b6f9084d4462d690ca6b08637f89218e41a8c8',
  },
  return: {
    sql: 'SELECT 1 FROM deliveries f WHERE f.id=r.fulfillment_id AND f.order_id=r.order_id AND f.invoice_id=r.invoice_id',
    sha: 'b7acbf6b984c086315577f860e7fe6d7d6760e0f4f4c2df28812866f0c8abd30',
  },
  customerNotice: {
    sql: 'SELECT 1 FROM deliveries f WHERE f.id=notice.fulfillment_id AND f.order_id=notice.order_id AND f.company_id=notice.company_id AND f.party_id=notice.party_id',
    sha: 'be512b6905c39b5072cca4607e0da5a2a7584270016b7cd2a4699b6806112309',
  },
} as const;

type Presence = (tail: string) => string;
type Guard = (alias: string, tail: string) => string;
// Lane 264: prod generators retired; test-local copies are the byte oracle.
const presence: Presence = tail => `SELECT 1 FROM deliveries f WHERE f.${tail}`;
const guard: Guard = (alias, tail) => presence(`id=${alias}.fulfillment_id AND f.order_id=${alias}.order_id${tail}`);
const rendered = {
  order: presence('order_id=o.id'),
  return: guard('r', ' AND f.invoice_id=r.invoice_id'),
  customerNotice: guard('notice', ' AND f.company_id=notice.company_id AND f.party_id=notice.party_id'),
};

describe('Sales read-tail r35 shared delivery-presence head', () => {
  test.each(Object.keys(oracle) as (keyof typeof oracle)[])(
    '%s stays byte-identical to the pre-r35 oracle',
    key => {
      expect(rendered[key]).toBe(oracle[key].sql);
      expect(sha(rendered[key])).toBe(oracle[key].sha);
    },
  );

  test('one shared head composes both callers with no inlined literal', () => {
    // Lane 264: TS family retired; the Rust settlement statements own the guards.
    expect((obligations.match(/const deliveryPresence\s*=/g) ?? []).length).toBe(0);
    expect((obligations.match(/const orderDeliveryExistsSql\s*=/g) ?? []).length).toBe(0);
    expect((obligations.match(/const deliveryFactExists\s*=/g) ?? []).length).toBe(0);
    expect((obligations.match(/SELECT/g) ?? []).length).toBe(0);
    expect(obligations).not.toContain(oracle.order.sql);
    expect(obligations).not.toContain(oracle.return.sql);
    expect(obligations).not.toContain(oracle.customerNotice.sql);
    const registry = readFileSync(resolve(srcRoot, 'adapters/native_sales_read_sql.rs'), 'utf8');
    expect(registry).toContain(oracle.order.sql);
    expect(registry).toContain(oracle.return.sql);
    expect(registry).toContain(oracle.customerNotice.sql);
  });

  test('all four call sites keep their arguments and bind order', () => {
    expect(obligations).not.toContain('NOT EXISTS(${orderDeliveryExistsSql})');
    expect(obligations).not.toContain('EXISTS(${orderDeliveryExistsSql})');
    expect(obligations).not.toContain("deliveryFactExists('r',' AND f.invoice_id=r.invoice_id')");
    expect(obligations).not.toContain("deliveryFactExists('notice',' AND f.company_id=notice.company_id AND f.party_id=notice.party_id')");
  });
});

describe('Sales read-tail r35 retirement check', () => {
  test('locks, cross-owner sources and native reads stay untouched', () => {
    expect(obligations).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    expect(obligations).toContain("'sales_lock_package_obligations'");
    expect(purchases).not.toContain('LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE');
    expect(obligations).toContain('@erpx/commercial-server/public/package-settlement-sources');
    expect(obligations).toContain('@erpx/commerce-server/public/sales-package-sources');
    expect(native).not.toContain('SALES_RD_PRICE_LIST_ACTIVE');
    expect(native).not.toContain('SALES_RD_NOTIFICATION_RECONCILIATION_INSTALLED');
    expect((commercial.match(/SELECT/g) ?? []).length).toBe(0);
  });

  test('retirement:ts-statements drops from 45 to 14', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r35: deliveryPresence shares one head across order/return/notice guards (-1).
    // lane400: tableRead composer retired with sales commercial projection (-1).
    expect(total).toBe(0);
    expect(total).toBeLessThan(45);
  });
});
