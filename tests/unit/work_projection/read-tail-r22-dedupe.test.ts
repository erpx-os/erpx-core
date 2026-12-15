import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const original = {
  purchase:
    "SELECT 1 FROM command_receipts WHERE command_id=? AND actor_id=? AND operation=? AND record_id=? AND authority_json::jsonb->>'companyId'=?",
} as const;

describe('work_projection read-tail r22 dedupe', () => {
  it('retires the command receipt builder in favour of the native plan', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const commandReceiptSql =');

    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    const reminders = await readFile(src('calendar/reminder-authority.ts'), 'utf8');
    expect(purchases).not.toContain('commandReceiptSql(');
    expect(purchases).toContain('WP_RD_CALENDAR_COMMAND_RECEIPT');
    expect(reminders).not.toContain('commandReceiptSql(');
    expect(reminders).toContain('wp_cal_reminder_receipt_read');
    expect(purchases).not.toContain('FROM command_receipts WHERE');
    expect(reminders).not.toContain('FROM command_receipts r WHERE');
  });

  it('keeps the original purchase receipt SQL in the native read registry', async () => {
    const rust = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(rust).toContain(original.purchase);
  });

  it('keeps the native locks and retained consumers', async () => {
    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain('WP_LOCK_CALENDAR_MANUAL_SOURCES');
    expect(purchases).toContain('WP_RD_CALENDAR_APPOINTMENT_IMAGE');
    const layouts = await readFile(src('page-layouts.ts'), 'utf8');
    expect(layouts).toContain('WP_LOCK_PAGE_LAYOUT');
  });

  it('retirement:ts-statements stays strictly below the r22 BEFORE=60 baseline', () => {
    let grepOut = '';
    try {
      grepOut = execFileSync(
        'git',
        ['grep', '-I', '-o', '-E', 'SELECT', '--', ':(glob)modules/work-projection/server/src/**/*.ts'],
        { encoding: 'utf8' },
      );
    } catch (error) {
      if ((error as { status?: number }).status !== 1) throw error;
    }
    const count = grepOut.trim() ? grepOut.trim().split('\n').filter(Boolean).length : 0;
    expect(count).toBeLessThan(60);
  });
});
