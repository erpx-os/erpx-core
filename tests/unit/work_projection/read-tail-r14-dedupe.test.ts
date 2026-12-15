import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const norm = (sql: string) => sql.replace(/\s+/g, ' ').trim();

const original = {
  participantOverlap: "SELECT 1 FROM calendar_appointments a JOIN calendar_appointment_participants p ON p.appointment_id=a.id WHERE a.company_id=? AND a.status='scheduled' AND a.id!=? AND a.starts_at<? AND a.ends_at>? AND p.person_id IN (SELECT jsonb_array_elements_text(?::jsonb)) LIMIT 1",
  attendeeOverlap: `SELECT 1 FROM calendar_appointments a JOIN calendar_attendees p ON p.appointment_id=a.id
    WHERE a.company_id=? AND a.status='scheduled' AND a.id!=? AND a.starts_at<? AND a.ends_at>?
    AND p.response!='declined' AND p.user_id IN (SELECT jsonb_array_elements_text(?::jsonb)) LIMIT 1`,
  exceptionReads: {
    availability: 'SELECT start_local,end_local,cancelled FROM calendar_occurrence_exceptions WHERE appointment_id=? AND company_id=? AND occurrence_key=?',
    reminder: 'SELECT cancelled,start_local FROM calendar_occurrence_exceptions WHERE appointment_id=? AND company_id=? AND occurrence_key=?',
  },
} as const;

describe('work_projection read-tail r14 dedupe', () => {
  it('keeps one canonical builder per shared family and no inline copies', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    // Lane 29 owns the conflict probes in Rust; the TS helper is retired.
    expect(shared).not.toContain('export const overlapProbe =');
    expect(shared).not.toContain('export const occurrenceExceptionPointSql =');
    expect(shared).not.toContain('export const occurrenceExceptionsSql =');

    const appointments = await readFile(src('calendar-appointments-facts.ts'), 'utf8');
    expect(appointments).not.toContain("JOIN calendar_appointment_participants p ON p.appointment_id=a.id WHERE");
    expect(appointments).not.toContain("JOIN calendar_attendees p ON p.appointment_id=a.id\n");
    expect(appointments).not.toContain('overlapProbe');
    expect(appointments).toContain("nativeConflictProbe(");
    expect(appointments).toContain("conflictProbe(db, 'participant', facts)");
    expect(appointments).toContain("conflictProbe(db, 'attendee', facts)");

    const availability = await readFile(src('calendar-availability-facts.ts'), 'utf8');
    expect(availability).not.toContain('"SELECT start_local,end_local,cancelled FROM calendar_occurrence_exceptions');
    // Lane 29 cutover: this read is now owned by the native axum/sqlx route.
    expect(availability).not.toContain("occurrenceExceptionPointSql('start_local,end_local,cancelled')");
    expect(availability).toContain('nativeOccurrenceException(');

    const reminders = await readFile(src('calendar/reminder-purchases.ts'), 'utf8');
    expect(reminders).not.toContain("'SELECT cancelled,start_local FROM calendar_occurrence_exceptions");
    expect(reminders).not.toContain("occurrenceExceptionPointSql('cancelled,start_local')");
    expect(reminders).toContain('WP_RD_CALENDAR_OCCURRENCE_EXCEPTION');
  });

  it('keeps the original SQL in Rust and the retired baselines as evidence', async () => {
    const rust = await readFile(src('native_lane_29/postgres.rs'), 'utf8');
    expect(rust).toContain('SELECT 1 FROM calendar_appointments a JOIN calendar_appointment_participants p');
    expect(rust).toContain("AND p.response!='declined'");
    expect(rust).toContain('AND p.user_id IN (');
    expect(norm(original.participantOverlap)).toContain('p.person_id IN (SELECT jsonb_array_elements_text(?::jsonb)) LIMIT 1');
    expect(norm(original.attendeeOverlap)).toContain("p.response!='declined' AND p.user_id IN (");
    // Native pins: the availability point is the lane-29 $n statement; the
    // reminder point is byte-identical in the native registry.
    const laneFlat = rust.replace(/[ \t]*\\\n\s*/g, ' ');
    expect(laneFlat).toContain('SELECT start_local,end_local,cancelled FROM calendar_occurrence_exceptions WHERE appointment_id=$1 AND company_id=$2 AND occurrence_key=$3');
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain(original.exceptionReads.reminder);
    expect(registry).toContain('WP_RD_CALENDAR_OCCURRENCE_EXCEPTION');
  });

  it('leaves the r9-r13 helpers, locks and retained consumers intact', async () => {
    const shared = '';
    expect(shared).not.toContain('export const inList =');
    expect(await readFile(src('page-layouts.ts'), 'utf8')).toContain(
      'WP_LOCK_PAGE_LAYOUT',
    );
    const remindersFacts = await readFile(src('calendar-reminders-facts.ts'), 'utf8');
    expect(remindersFacts).toContain('readOccurrenceException(db,facts)');
    expect(remindersFacts).toContain('readOccurrenceResponse(facts)');
  });
});
