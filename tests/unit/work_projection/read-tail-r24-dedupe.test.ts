import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const original = {
  appointment:
    'SELECT company_id,branch_id,department_id,created_by,organizer_person_id FROM calendar_appointments WHERE id=? AND company_id=?',
  announcement:
    'SELECT company_id,branch_id,department_id,created_by FROM calendar_announcements WHERE id=? AND company_id=?',
} as const;

describe('work_projection read-tail r24 dedupe', () => {
  it('retires the source-row probe builder in favour of native authority kinds', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const appointmentProbe =');

    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).not.toContain('SELECT company_id,branch_id,department_id,created_by');
    expect(purchases).toContain('WP_RD_CALENDAR_APPOINTMENT_AUTHORITY');
    expect(purchases).toContain('WP_RD_CALENDAR_ANNOUNCEMENT_AUTHORITY');
  });

  it('keeps the original byte-identical source-row SQL in the native read registry', async () => {
    const rust = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(rust).toContain(original.appointment);
    expect(rust).toContain(original.announcement);
    expect(rust).toContain('SELECT 1 FROM calendar_appointments WHERE id=? AND company_id=?');
    expect(rust).toContain('SELECT id,version FROM calendar_appointments WHERE id=? AND company_id=?');
  });

  it('keeps the native locks and retained consumers', async () => {
    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain('WP_LOCK_CALENDAR_MANUAL_SOURCES');
    expect(purchases).toContain('calendarManualSourceReadLocks');
    expect(purchases).toContain('WP_RD_CALENDAR_COMMAND_RECEIPT');
    expect(purchases).toContain('WP_RD_CALENDAR_APPOINTMENT_EXISTS');
    expect(purchases).toContain('WP_RD_CALENDAR_APPOINTMENT_VERSION');
    const layouts = await readFile(src('page-layouts.ts'), 'utf8');
    expect(layouts).toContain('WP_LOCK_PAGE_LAYOUT');
  });

  it('retirement:ts-statements stays strictly below the r24 BEFORE=58 baseline', () => {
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
    expect(count).toBeLessThan(58);
  });
});
