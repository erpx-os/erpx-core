import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registry = read('native_sales_read_sql.rs');
const workflow = read('workflow-notification-source.ts');
const followups = read('followups.rs');
const followupDetail = read('native_r3_followup_detail/domain.rs');

describe('Sales read-tail r20 pointRead single-key family retired', () => {
  test('both point reads are owned by the native plan registry', () => {
    expect(registry).toContain('pub const RD_NOTIFICATION_BY_FULFILLMENT: &str = "sales_rd_notification_by_fulfillment";');
    expect(registry).toContain('SELECT id FROM commerce_customer_notifications WHERE fulfillment_id=?');
    expect(registry).toContain('pub const RD_FOLLOWUP_EVENTS: &str = "sales_rd_followup_events";');
    expect(registry).toContain('SELECT * FROM customer_followup_events WHERE followup_id=? AND (?::text IS NULL OR version<?) ORDER BY version DESC LIMIT ?');
  });

  test('callers transport identities and keep the retired literals out of TS', () => {
    expect(workflow).toContain("nativeSalesReadRows<{id:string}>('sales_rd_notification_by_fulfillment',[fulfillmentId])");
    expect(workflow).not.toContain('SALES_RD_NOTIFICATION_BY_FULFILLMENT');
    expect(followupDetail).toContain('customer_followup_events');
    expect(followupDetail).toContain('ORDER BY version DESC');
    expect(workflow).not.toContain('SELECT id FROM commerce_customer_notifications');
    expect(followups).not.toContain('SELECT * FROM customer_followup_events');
    expect(existsSync(resolve(srcRoot, 'adapters/point-read.ts'))).toBe(false);
  });

  test('retirement:ts-statements stays strictly below the r20 BEFORE=67 baseline', () => {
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
    expect(total).toBeLessThan(67);
  });
});
