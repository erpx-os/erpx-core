import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const notifications = read('notifications.ts');
const pricing = read('pricing.ts');
const registry = read('native_sales_read_sql.rs');

describe('Sales read-tail r19 byKey single-key read family retired', () => {
  test('the settings point read is owned by the native plan registry', () => {
    expect(registry).toContain('pub const RD_NOTIFICATION_SETTINGS: &str = "sales_rd_notification_settings";');
    expect(registry).toContain('SELECT * FROM commerce_customer_notification_settings WHERE company_id=?');
    expect(notifications).toContain("nativeSalesReadRows<Row>('sales_rd_notification_settings',[actor.companyId])");
    expect(notifications).not.toContain("byKey('commerce_customer_notification_settings','company_id')");
    expect(notifications).not.toContain('SELECT * FROM commerce_customer_notification_settings');
  });

  test('the price-list item point read remains native', () => {
    expect(pricing).toContain("nativeSalesReadRows<Row>('sales_rd_pricing_items_by_list_products',[id,distinct.join(',')])");
    expect(pricing).not.toContain('SELECT * FROM sales_price_list_items');
  });

  test('no unplanned single-key helper remains', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/by-key.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/point-read.ts'))).toBe(false);
  });

  test('retirement:ts-statements stays strictly below the r19 BEFORE=68 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(68);
  });
});
