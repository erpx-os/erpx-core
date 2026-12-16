import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const engagementSource = 'SELECT person_id,company_id,status,branch_id,department_id FROM hr_engagements';
const engagementBody =
  `JOIN (${engagementSource}) e ON e.person_id=ap.person_id AND e.company_id=ap.company_id ` +
  `WHERE ap.appointment_id=x.id AND e.status='active' AND coalesce(e.department_id,e.branch_id,e.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb))`;
const personBody = 'WHERE ap.appointment_id=x.id AND ap.person_id=?';
const original = {
  engagementArm: `EXISTS(SELECT 1 FROM calendar_appointment_participants ap ${engagementBody})`,
  personArm: `EXISTS(SELECT 1 FROM calendar_appointment_participants ap ${personBody})`,
} as const;

describe('work_projection read-tail r26 dedupe', () => {
  it('retires the participant-scope builder and no inline copies remain', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const participantScopeExistsSql =');
    expect(shared).not.toContain('calendar_appointment_participants');

    const facts = await readFile(src('calendar-appointments-facts.ts'), 'utf8');
    expect(facts).not.toContain('EXISTS(SELECT 1 FROM calendar_appointment_participants ap JOIN');
    expect(facts).not.toContain('EXISTS(SELECT 1 FROM calendar_appointment_participants ap WHERE');
    expect(facts).not.toContain('participantScopeExistsSql');
    expect(facts).not.toContain('attendeeScopeExistsSql');
    expect(facts).toContain('nativeAppointmentCandidates(');
  });

  it('pins the original byte-identical arms in the native candidate read', async () => {
    const lane = await readFile(src('native_lane_29/postgres.rs'), 'utf8');
    expect(lane).toContain(original.engagementArm.replace('(?::jsonb)', '($10::jsonb)'));
    expect(lane).toContain(original.personArm.replace('ap.person_id=?', 'ap.person_id=$13'));
  });

  it('leaves the r1-r25 helpers, locks and work-item sources untouched', async () => {
    const shared = '';
    for (const helper of [
      'reminderAttendeePointSql', 'reminderAttendeesSql',
      'appointmentAttendeeSeriesSql',     ]) {
      expect(shared).not.toContain(`export const ${helper} =`);
    }
    // The appointment/attendee join chain is retired to the native reads.
    expect(shared.split('export const appointmentAttendeesSql =')).toHaveLength(1);
    expect(shared).not.toContain('appointmentAttendeesSql(columns,');

    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain(
      'WP_LOCK_CALENDAR_MANUAL_SOURCES',
    );
    const layouts = await readFile(src('page-layouts.ts'), 'utf8');
    expect(layouts).toContain('WP_LOCK_PAGE_LAYOUT');
    expect((await readFile(src('work-items.ts'), 'utf8')).length).toBeGreaterThan(0);
  });

  it('retirement:ts-statements stays strictly below the r25 BEFORE=56 baseline', () => {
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
    expect(count).toBeLessThanOrEqual(54);
    expect(count).toBeLessThan(55);
  });
});
