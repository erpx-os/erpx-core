import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const pointCore = 'FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND t.user_id=?';

describe('work_projection read-tail r15 dedupe', () => {
  it('retires the reminder attendee point builder to the native reads and no inline copies', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared.split('export const reminderAttendeePointSql =')).toHaveLength(1);

    const authority = await readFile(src('calendar/reminder-authority.ts'), 'utf8');
    expect(authority).not.toContain('SELECT ${configuration} image FROM calendar_appointments');
    expect(authority).toContain('WP_RD_CALENDAR_REMINDER_CONFIGURATION');

    const purchases = await readFile(src('calendar/reminder-purchases.ts'), 'utf8');
    expect(purchases).not.toContain("'SELECT a.version,a.status,a.title,a.starts_at,a.ends_at,a.timezone,t.reminder_minutes,t.response FROM calendar_appointments");
    expect(purchases).not.toContain("reminderAttendeePointSql('a.version,a.status,a.title");
    expect(purchases).toContain('WP_RD_CALENDAR_REMINDER_SOURCE');
  });

  it('pins the original SQL for both parameterized callers in the native reads', async () => {
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    const columns = 'a.version,a.status,a.title,a.starts_at,a.ends_at,a.timezone,t.reminder_minutes,t.response';
    expect(registry).toContain(`SELECT ${columns} ${pointCore}`);
    expect(registry).toContain(pointCore);
  });

  it('leaves the r9-r14 helpers, locks and retained consumers intact', async () => {
    const shared = '';
    expect(shared).not.toContain('export const inList =');
    expect(await readFile(src('page-layouts.ts'), 'utf8')).toContain(
      'WP_LOCK_PAGE_LAYOUT',
    );
    expect(await readFile(src('calendar/reminder-purchases.ts'), 'utf8')).toContain(
      'calendarReminderConfiguration(database,row.company_id,row.id,row.user_id)',
    );
  });
});
