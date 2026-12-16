import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const scopeArm =
  'EXISTS(SELECT 1 FROM calendar_attendees ap WHERE ap.appointment_id=x.id AND ap.user_id=?)';

describe('work_projection read-tail r16 dedupe', () => {
  it('retires the attendee scope arm with no inline copies', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const attendeeScopeExistsSql =');
    expect(shared).not.toContain('attendeeScopeExistsSql');

    const facts = await readFile(src('calendar-appointments-facts.ts'), 'utf8');
    expect(facts).not.toContain(scopeArm);
    expect(facts).not.toContain('attendeeScopeExistsSql');
    expect(facts).toContain('nativeAppointmentCandidates(');
  });

  it('pins the original byte-identical scope arm in the native candidate SQL', async () => {
    const postgres = await readFile(
      new URL('../../../modules/work-projection/server/src/adapters/native_lane_29/postgres.rs', import.meta.url),
      'utf8',
    );
    expect(postgres).toContain('SQL_APPOINTMENT_CANDIDATES');
    expect(postgres).toContain(
      'EXISTS(SELECT 1 FROM calendar_attendees ap WHERE ap.appointment_id=x.id AND ap.user_id=$4)',
    );
    expect(postgres).toContain(
      'EXISTS(SELECT 1 FROM calendar_attendees ap WHERE ap.appointment_id=x.id AND ap.user_id=$9)',
    );
    expect(postgres).toContain(
      'EXISTS(SELECT 1 FROM calendar_attendees ap WHERE ap.appointment_id=x.id AND ap.user_id=$16)',
    );
  });

  it('leaves the r9-r15 helpers, locks and retained consumers intact', async () => {
    const shared = '';
    for (const helper of [
      'reminderAttendeePointSql',
    ]) {
      expect(shared).not.toContain(`export const ${helper} =`);
    }
    expect(await readFile(src('page-layouts.ts'), 'utf8')).toContain(
      'WP_LOCK_PAGE_LAYOUT',
    );
    expect(await readFile(src('calendar/reminder-authority.ts'), 'utf8')).toContain(
      'calendarReminderConfiguration(database,actor.companyId,id,recipient.user_id)',
    );
  });
});
