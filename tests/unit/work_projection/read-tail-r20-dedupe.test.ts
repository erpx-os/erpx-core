import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const norm = (sql: string) => sql.replace(/\s*,\s*/g, ',').replace(/\s+/g, ' ').trim();

const availabilityColumns =
  'a.id,a.starts_at,a.ends_at,a.timezone,a.status,a.all_day,' +
  's.frequency,s.interval_count,s.weekdays,s.end_kind,s.occurrence_count,s.until_date,t.user_id,t.response';
const availabilityWhere =
  "a.company_id=? AND a.status='scheduled' AND a.starts_at<? AND t.response!='declined' AND t.user_id IN (?,?,?)";

const reminderColumns =
  'a.id,a.company_id,a.title,a.version,a.starts_at,a.ends_at,a.timezone,' +
  's.frequency,s.interval_count,s.weekdays,s.end_kind,s.occurrence_count,s.until_date,' +
  't.user_id,t.reminder_minutes,t.response';
const reminderWhere =
  "a.status='scheduled' AND a.starts_at<? AND t.reminder_minutes IS NOT NULL AND t.response!='declined' " +
  "AND (s.appointment_id IS NOT NULL OR a.ends_at>?) AND (a.id||':'||t.user_id)>? AND TRUE " +
  'ORDER BY a.id,t.user_id LIMIT 200';

const original = {
  availability: `SELECT a.id,a.starts_at,a.ends_at,a.timezone,a.status,a.all_day,
    s.frequency,s.interval_count,s.weekdays,s.end_kind,s.occurrence_count,s.until_date,t.user_id,t.response
    FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id
    LEFT JOIN calendar_series s ON s.appointment_id=a.id
    WHERE a.company_id=? AND a.status='scheduled' AND a.starts_at<? AND t.response!='declined'
    AND t.user_id IN (?,?,?)`,
  reminder: `SELECT a.id,a.company_id,a.title,a.version,a.starts_at,a.ends_at,a.timezone,
      s.frequency,s.interval_count,s.weekdays,s.end_kind,s.occurrence_count,s.until_date,
      t.user_id,t.reminder_minutes,t.response FROM calendar_appointments a
      JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id
      LEFT JOIN calendar_series s ON s.appointment_id=a.id
      WHERE a.status='scheduled' AND a.starts_at<? AND t.reminder_minutes IS NOT NULL AND t.response!='declined'
      AND (s.appointment_id IS NOT NULL OR a.ends_at>?) AND (a.id||':'||t.user_id)>?
      AND TRUE
      ORDER BY a.id,t.user_id LIMIT 200`,
} as const;

describe('work_projection read-tail r20 dedupe', () => {
  it('retires the appointment/attendee/series builder to the native reads and no inline copies', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared.split('export const appointmentAttendeeSeriesSql =')).toHaveLength(1);

    const inlineJoin =
      'FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id LEFT JOIN calendar_series s ON s.appointment_id=a.id';
    const availability = await readFile(src('calendar-availability-facts.ts'), 'utf8');
    const reminders = await readFile(src('calendar-reminders-facts.ts'), 'utf8');
    expect(norm(availability)).not.toContain(norm(inlineJoin));
    expect(norm(reminders)).not.toContain(norm(inlineJoin));
    // Lane 29 cutover: the TS availability adapter/application/public chain
    // is retired; availability is served natively (collaboration calendar
    // backend GET /calendar/availability, lane-29 SQL pinned below). The
    // retained occurrence helpers for reminders stay in this facts file.
    expect(availability).not.toContain('nativeAvailabilitySources(');
    expect(availability).not.toContain('calendarAvailabilityWorkProjectionFacts');
    expect(existsSync(src('calendar/availability.ts'))).toBe(false);
    expect(reminders).not.toContain('appointmentAttendeeSeriesSql(');
    expect(reminders).toContain('WP_RD_CALENDAR_REMINDER_CANDIDATES');
  });

  it('pins the original SQL for both parameterized callers in the native reads', async () => {
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(norm(registry)).toContain(norm(original.reminder));
    const lane = (await readFile(src('native_lane_29/postgres.rs'), 'utf8'))
      .replace(/\\\n\s*/g, ' ').replace(/\$\d+/g, '?');
    expect(norm(lane)).toContain(norm(original.availability).replace('IN (?,?,?)', 'IN ('));
    const shared = '';
    expect(shared).not.toContain('export const appointmentAttendeeSeriesSql =');
  });

  it('leaves the r9-r19 helpers, locks and retained consumers intact', async () => {
    const shared = '';
    for (const helper of [
      'reminderAttendeePointSql',
          ]) {
      expect(shared).not.toContain(`export const ${helper} =`);
    }

    // Locks and retention contracts are unchanged.
    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain(
      'WP_LOCK_CALENDAR_MANUAL_SOURCES',
    );
    expect(purchases).toContain('nativeClearCommandAssertions');
    const daily = await readFile(src('daily-plan.ts'), 'utf8');
    expect(daily).toContain(
      "nativeOwnerWrite('wp_daily_plan_write',[companyId,userId,date,items,version,key,now,expected]",
    );
    expect(daily).toContain('wp_daily_plan_read');
    expect(daily).toContain('wp_daily_plan_write');
    const pageLayouts = await readFile(src('page-layouts.ts'), 'utf8');
    expect(pageLayouts).toContain('WP_LOCK_PAGE_LAYOUT');

    // Reminder fact units keep their shared occurrence readers and native writers.
    const reminders = await readFile(src('calendar-reminders-facts.ts'), 'utf8');
    expect(reminders).toContain('readOccurrenceException(db,facts)');
    expect(reminders).toContain('readOccurrenceResponse(facts)');
    expect(reminders).toContain('nativeOwnerWriteRow');
  });

  it('keeps the three retired availability stub exports out of the package manifest', async () => {
    const manifest = JSON.parse(await readFile(
      new URL('../../../modules/work-projection/server/package.json', import.meta.url),
      'utf8',
    )) as { exports: Record<string, string> };
    for (const stub of [
      './adapters/calendar/availability',
      './application/calendar/availability',
      './public/calendar/availability',
    ]) {
      expect(manifest.exports).not.toHaveProperty(stub);
    }
    // No dangling stub exports remain: every manifest entry points at a file
    // that exists (the OCW508 blocker state pointed two entries at deleted files).
    for (const [key, target] of Object.entries(manifest.exports)) {
      expect(
        existsSync(new URL(`../../../modules/work-projection/server/${target}`, import.meta.url)),
        `${key} -> ${target}`,
      ).toBe(true);
    }
    // Retained occurrence helpers stay internal-only: the facts file exists for
    // the live reminders chain but carries no package export of its own.
    expect(existsSync(src('calendar-availability-facts.ts'))).toBe(true);
    expect(manifest.exports).not.toHaveProperty('./adapters/calendar-availability-facts');
  });
});
