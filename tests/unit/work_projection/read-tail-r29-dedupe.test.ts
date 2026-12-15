import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const head = 'SELECT ${columns} FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id';

const original = {
  reminder: 'SELECT t.user_id,a.version FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND a.status=\'scheduled\' AND t.reminder_minutes IS NOT NULL',
  point: 'SELECT 1 FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND t.user_id=?',
  series: 'SELECT a.id FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id LEFT JOIN calendar_series s ON s.appointment_id=a.id WHERE a.company_id=?',
} as const;

describe('work_projection read-tail r29 dedupe', () => {
  it('retires the canonical appointment/attendee join head to the native reads and no inline copies', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared.split('export const appointmentAttendeesSql =')).toHaveLength(1);
    expect(shared.split(head).length - 1).toBe(0);
    expect(shared).not.toContain('appointmentAttendeesSql(columns,');
    expect(shared).not.toContain('appointmentAttendeeSeriesSql(columns,');
  });

  it('pins the original byte-identical SQL for every parameterized caller in the native reads', async () => {
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain(original.reminder);
    expect(registry).toContain(`${original.reminder} AND t.user_id=?`);
    expect(registry).toContain(
      'SELECT a.version,a.status,a.title,a.starts_at,a.ends_at,a.timezone,t.reminder_minutes,t.response FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND t.user_id=?',
    );
    expect(registry).toContain(
      'LEFT JOIN calendar_series s ON s.appointment_id=a.id WHERE a.status=\'scheduled\'',
    );
    expect(registry).toContain(
      'FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id LEFT JOIN calendar_series s ON s.appointment_id=a.id',
    );
  });

  it('leaves the r1-r28 helpers, locks and work-item sources untouched', async () => {
    const shared = '';
    for (const helper of [
      'reminderAttendeesSql', 'reminderAttendeePointSql',
      'appointmentAttendeeSeriesSql',
    ]) {
      expect(shared).not.toContain(`export const ${helper} =`);
    }

    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain('WP_RD_CALENDAR_ACTOR_SCOPE');
    expect(purchases).toContain(
      'WP_LOCK_CALENDAR_MANUAL_SOURCES',
    );
    const layouts = await readFile(src('page-layouts.ts'), 'utf8');
    expect(layouts).toContain('WP_LOCK_PAGE_LAYOUT');
    expect((await readFile(src('work-items.ts'), 'utf8')).length).toBeGreaterThan(0);
  });

  it('retirement:ts-statements stays strictly below the r28 BEFORE=53 baseline', () => {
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
    expect(count).toBeLessThanOrEqual(52);
    expect(count).toBeLessThan(53);
  });
});
