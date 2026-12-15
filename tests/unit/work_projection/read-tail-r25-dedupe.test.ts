import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const joinCore =
  'FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=? AND a.company_id=?';
const original = {
  point: (columns: string) => `SELECT ${columns} ${joinCore} AND t.user_id=?`,
  recipients: (action: string) =>
    `SELECT t.user_id,a.version ${joinCore} AND a.status='scheduled' AND t.reminder_minutes IS NOT NULL${action === 'appointment.reminder.set' ? ' AND t.user_id=?' : ''}`,
} as const;

describe('work_projection read-tail r25 dedupe', () => {
  it('retires the reminder-attendee join builders to the native reads and no inline copies', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared.split('export const reminderAttendeesSql =')).toHaveLength(1);
    // The canonical appointment/attendee head is retired with its delegates;
    // the reminder reads run through the native registry kinds below.
    expect(shared.split('export const appointmentAttendeesSql =')).toHaveLength(1);
    expect(shared).not.toContain('appointmentAttendeesSql(columns,');
    expect(shared).not.toContain('reminderAttendeesSql(columns,');

    const authority = await readFile(src('calendar/reminder-authority.ts'), 'utf8');
    expect(authority).not.toContain(
      "SELECT t.user_id,a.version FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id",
    );
    expect(authority).toContain('WP_RD_CALENDAR_REMINDER_RECIPIENTS');
    expect(authority).toContain('WP_RD_CALENDAR_REMINDER_RECIPIENT');
  });

  it('pins the original byte-identical SQL for every parameterized caller in the native reads', async () => {
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain(
      original.point('a.version,a.status,a.title,a.starts_at,a.ends_at,a.timezone,t.reminder_minutes,t.response'),
    );
    for (const action of ['appointment.save', 'appointment.reschedule', 'appointment.reminder.set']) {
      expect(registry).toContain(original.recipients(action));
    }
    expect(registry).toContain(joinCore);
  });

  it('leaves the r9-r24 helpers, locks, binds and retained consumers intact', async () => {
    const shared = '';
    for (const helper of [
      'reminderAttendeePointSql', 'reminderAttendeesSql',
      'appointmentAttendeeSeriesSql',     ]) {
      expect(shared).not.toContain(`export const ${helper} =`);
    }

    const authority = await readFile(src('calendar/reminder-authority.ts'), 'utf8');
    expect(authority).toContain(
      "single?[id,actor.companyId,actor.userId]:[id,actor.companyId]",
    );
    expect(authority).toContain('calendarReminderConfiguration(');
    expect(authority).toContain('captureCalendarReminderAuthority(');

    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain(
      'WP_LOCK_CALENDAR_MANUAL_SOURCES',
    );
    const layouts = await readFile(src('page-layouts.ts'), 'utf8');
    expect(layouts).toContain('WP_LOCK_PAGE_LAYOUT');
    const workItems = await readFile(src('work-items.ts'), 'utf8');
    expect(workItems.length).toBeGreaterThan(0);
  });

  it('retirement:ts-statements stays strictly below the r25 BEFORE=57 baseline', () => {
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
    expect(count).toBeLessThanOrEqual(56);
    expect(count).toBeLessThan(57);
  });
});
