import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const attendeeSql =
  'SELECT 1 FROM calendar_attendees WHERE appointment_id=? AND company_id=? AND user_id=?';
const appointmentPrefix = 'SELECT 1 FROM calendar_appointments WHERE id=? AND company_id=?';

describe('work_projection read-tail r12 dedupe', () => {
  it('retires the inline probes in favour of the native owner kinds', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const invitedAttendeeSql =');
    expect(shared).not.toContain('export const appointmentProbe =');
    for (const name of ['calendar/purchases.ts']) {
      const source = await readFile(src(name), 'utf8');
      expect(source).not.toContain(attendeeSql);
      expect(source).not.toContain(appointmentPrefix);
      expect(source).toMatch(/WP_RD_(?:CALENDAR_INVITED_ATTENDEE|CALENDAR_APPOINTMENT|COLLABORATION_CALENDAR_)/);
    }
    // Patch B: the TS inbox reader is deleted; its calendar visibility now
    // lives in the native Rust inbox write owner, which retains both
    // collaboration-calendar kinds with `$n` binds (no `?` inline probes).
    const inbox = await readFile(
      new URL('../../../modules/collaboration/server/src/adapters/inbox_write.rs', import.meta.url),
      'utf8',
    );
    expect(inbox).not.toContain(attendeeSql);
    expect(inbox).not.toContain(appointmentPrefix);
    expect(inbox).toContain('SELECT 1 FROM calendar_attendees WHERE appointment_id=$1 AND company_id=$2 AND user_id=$3');
    expect(inbox).toMatch(/wp_rd_collaboration_calendar_(?:appointment|recipient)/);
  });

  it('keeps the original probe SQL in the native read registry', async () => {
    const rust = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(rust).toContain(attendeeSql);
    expect(rust).toContain('SELECT id,version FROM calendar_appointments WHERE id=? AND company_id=?');
    expect(rust).toContain('SELECT 1 FROM calendar_appointments WHERE id=? AND company_id=? AND created_by=?');
  });

  it('keeps the calendar and page-layout locks on native plans', async () => {
    expect(await readFile(src('calendar/purchases.ts'), 'utf8')).toContain(
      'WP_LOCK_CALENDAR_MANUAL_SOURCES',
    );
    expect(await readFile(src('daily-plan.ts'), 'utf8')).toContain(
      "nativeOwnerWrite('wp_daily_plan_write'",
    );
    expect(await readFile(src('page-layouts.ts'), 'utf8')).toContain('WP_LOCK_PAGE_LAYOUT');
  });
});
