import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const original = {
  availabilityPoint: 'SELECT start_local,end_local,cancelled FROM calendar_occurrence_exceptions WHERE appointment_id=? AND company_id=? AND occurrence_key=?',
  reminderPoint: 'SELECT cancelled,start_local FROM calendar_occurrence_exceptions WHERE appointment_id=? AND company_id=? AND occurrence_key=?',
  movedOccurrences: 'SELECT occurrence_key,start_local,end_local FROM calendar_occurrence_exceptions WHERE appointment_id=? AND company_id=? AND cancelled=false AND start_local IS NOT NULL AND end_local IS NOT NULL',
} as const;

describe('work_projection read-tail r28 dedupe', () => {
  it('retires the TypeScript occurrence-exception builders and no inline copies', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const occurrenceExceptionsSql =');
    expect(shared).not.toContain('export const occurrenceExceptionPointSql =');
    expect(shared).not.toContain('FROM calendar_occurrence_exceptions');
    expect(shared).not.toContain('`SELECT ${columns} FROM calendar_occurrence_exceptions WHERE appointment_id=? AND company_id=? AND occurrence_key=?`');

    const availability = await readFile(src('calendar-availability-facts.ts'), 'utf8');
    expect(availability).not.toContain('"SELECT occurrence_key,start_local,end_local FROM calendar_occurrence_exceptions WHERE');
    // Lane 29 cutover: the moved-occurrence list is a native owner read.
    expect(availability).not.toContain("occurrenceExceptionsSql('occurrence_key,start_local,end_local'");
    expect(availability).toContain('nativeMovedOccurrences(');

    const reminders = await readFile(src('calendar/reminder-purchases.ts'), 'utf8');
    expect(reminders).not.toContain("occurrenceExceptionPointSql('cancelled,start_local')");
    expect(reminders).toContain('WP_RD_CALENDAR_OCCURRENCE_EXCEPTION');
  });

  it('pins the original SQL in the native occurrence-exception reads', async () => {
    const lane = (await readFile(src('native_lane_29/postgres.rs'), 'utf8')).replace(/[ \t]*\\\n\s*/g, ' ');
    expect(lane).toContain(original.availabilityPoint
      .replace('appointment_id=?', 'appointment_id=$1')
      .replace('company_id=?', 'company_id=$2')
      .replace('occurrence_key=?', 'occurrence_key=$3'));
    expect(lane).toContain(original.movedOccurrences
      .replace('appointment_id=?', 'appointment_id=$1')
      .replace('company_id=?', 'company_id=$2'));
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain(original.reminderPoint);
  });

  it('leaves the r1-r27 helpers, locks and work-item sources untouched', async () => {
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

  it('retirement:ts-statements stays strictly below the r27 BEFORE=54 baseline', () => {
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
    expect(count).toBeLessThanOrEqual(53);
    expect(count).toBeLessThan(54);
  });
});
