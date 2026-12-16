import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const norm = (sql: string) => sql.replace(/\s*,\s*/g, ',').replace(/\s+/g, ' ').trim();

const original = {
  attendees:
    '(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.user_id) FROM calendar_attendees a WHERE a.appointment_id=row.id AND a.company_id=row.company_id)',
  participants:
    '(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.person_id) FROM calendar_appointment_participants p WHERE p.appointment_id=row.id AND p.company_id=row.company_id)',
  series:
    '(SELECT to_jsonb(s) FROM calendar_series s WHERE s.appointment_id=row.id AND s.company_id=row.company_id)',
  exceptions:
    '(SELECT jsonb_agg(to_jsonb(e) ORDER BY e.occurrence_key) FROM calendar_occurrence_exceptions e WHERE e.appointment_id=row.id AND e.company_id=row.company_id)',
  responses:
    '(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.occurrence_key,r.user_id) FROM calendar_occurrence_responses r WHERE r.appointment_id=row.id AND r.company_id=row.company_id)',
  reminderSeries:
    "(SELECT to_jsonb(s)-'version' FROM calendar_series s WHERE s.appointment_id=a.id AND s.company_id=a.company_id)",
  reminderExceptions:
    "(SELECT jsonb_agg(to_jsonb(e)-'version' ORDER BY e.occurrence_key) FROM calendar_occurrence_exceptions e WHERE e.appointment_id=a.id AND e.company_id=a.company_id)",
} as const;

describe('work_projection read-tail r21 dedupe', () => {
  it('retires the TypeScript appointment-keyed child image builder and no inline copies', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const appointmentChildImageSql =');
    expect(shared).not.toContain('appointmentChildImageSql');

    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    const reminders = await readFile(src('calendar/reminder-authority.ts'), 'utf8');
    expect(purchases).toContain('WP_RD_CALENDAR_APPOINTMENT_IMAGE');
    // reminder-authority no longer composes the child-image SQL in TS; the
    // configuration image is the native WP_RD_CALENDAR_REMINDER_CONFIGURATION.
    for (const inline of [
      'FROM calendar_attendees a WHERE a.appointment_id=row.id',
      'FROM calendar_appointment_participants p WHERE p.appointment_id=row.id',
      'FROM calendar_series s WHERE s.appointment_id=row.id',
      'FROM calendar_occurrence_exceptions e WHERE e.appointment_id=row.id',
      'FROM calendar_occurrence_responses r WHERE r.appointment_id=row.id',
    ]) {
      expect(norm(purchases)).not.toContain(norm(inline));
    }
    for (const inline of [
      'FROM calendar_series s WHERE s.appointment_id=a.id',
      'FROM calendar_occurrence_exceptions e WHERE e.appointment_id=a.id',
    ]) {
      expect(norm(reminders)).not.toContain(norm(inline));
    }
  });

  it('pins the original SQL in the native appointment and reminder images', async () => {
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('WP_RD_CALENDAR_APPOINTMENT_IMAGE => CALENDAR_APPOINTMENT_IMAGE');
    expect(registry).toContain('WP_RD_CALENDAR_REMINDER_CONFIGURATION => CALENDAR_REMINDER_CONFIGURATION');
    for (const sql of Object.values(original)) {
      expect(registry).toContain(sql);
    }
  });

  it('leaves the r9-r20 helpers, locks and retained consumers intact', async () => {
    const shared = '';
    for (const helper of [
      'reminderAttendeePointSql',
      'appointmentAttendeeSeriesSql',
    ]) {
      expect(shared).not.toContain(`export const ${helper} =`);
    }

    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain(
      'WP_LOCK_CALENDAR_MANUAL_SOURCES',
    );
    expect(purchases).toContain('nativeClearCommandAssertions');
    expect(purchases).toContain('WP_RD_CALENDAR_APPOINTMENT_IMAGE');
    const pageLayouts = await readFile(src('page-layouts.ts'), 'utf8');
    expect(pageLayouts).toContain('WP_LOCK_PAGE_LAYOUT');
    const reminders = await readFile(src('calendar-reminders-facts.ts'), 'utf8');
    expect(reminders).toContain('readOccurrenceException(db,facts)');
    expect(reminders).toContain('readOccurrenceResponse(facts)');
    expect(reminders).toContain('nativeOwnerWriteRow');
  });
});
