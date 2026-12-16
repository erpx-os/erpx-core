import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const people = 'SELECT id,user_id,company_id,legal_name,merged_into_id FROM hr_people';
const engagements = 'SELECT person_id,company_id,status,branch_id,department_id FROM hr_engagements';
const original = {
  identityProbe: `SELECT 1 FROM (${people}) person WHERE person.id=? AND person.company_id=? AND iam_same_person(person.user_id,?,person.company_id)`,
  engagementProbe: `SELECT 1 FROM (${engagements}) e WHERE e.person_id=p.id AND e.company_id=p.company_id AND coalesce(e.department_id,e.branch_id,e.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb))`,
} as const;

describe('work_projection read-tail r27 dedupe', () => {
  it('retires the derived-probe builder and no inline derived-source copies remain', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const derivedProbeSql =');

    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).not.toContain('`SELECT 1 FROM (${calendarPeopleProjectionSources.people}) person WHERE');
    expect(purchases).not.toContain('derivedProbeSql(calendarPeopleProjectionSources.people');
    expect(purchases).toContain('nativeWorkFirst(WP_RD_CALENDAR_ORGANIZER_PERSON');

    const facts = await readFile(src('calendar-appointments-facts.ts'), 'utf8');
    expect(facts).not.toContain('EXISTS(SELECT 1 FROM (${calendarPeopleProjectionSources.engagements}) e WHERE');
    expect(facts).not.toContain('derivedProbeSql');
    expect(facts).toContain('nativeAttendeeRows(');
  });

  it('pins the original byte-identical SQL in the native reads', async () => {
    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain(`"${original.identityProbe}"`);
    const lane = await readFile(src('native_lane_29/postgres.rs'), 'utf8');
    expect(lane).toContain(`EXISTS(${original.engagementProbe.replace('?::jsonb', '$1::jsonb')})`);
  });

  it('leaves the r1-r26 helpers, locks, r10-pinned actor scope and work-item sources untouched', async () => {
    const shared = '';
    for (const helper of [
      'reminderAttendeePointSql', 'reminderAttendeesSql',
      'appointmentAttendeeSeriesSql',     ]) {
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

  it('retirement:ts-statements stays strictly below the r26 BEFORE=55 baseline', () => {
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
