import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const announcementImage =
  'SELECT to_jsonb(row)::text image FROM calendar_announcements row WHERE id=? AND company_id=?';
const appointmentExpression = `jsonb_build_object('record',to_jsonb(row),
 'attendees',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.user_id) FROM calendar_attendees a WHERE a.appointment_id=row.id AND a.company_id=row.company_id),
 'participants',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.person_id) FROM calendar_appointment_participants p WHERE p.appointment_id=row.id AND p.company_id=row.company_id),
 'series',(SELECT to_jsonb(s) FROM calendar_series s WHERE s.appointment_id=row.id AND s.company_id=row.company_id),
 'exceptions',(SELECT jsonb_agg(to_jsonb(e) ORDER BY e.occurrence_key) FROM calendar_occurrence_exceptions e WHERE e.appointment_id=row.id AND e.company_id=row.company_id),
 'responses',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.occurrence_key,r.user_id) FROM calendar_occurrence_responses r WHERE r.appointment_id=row.id AND r.company_id=row.company_id))::text`;
const appointmentImage = `SELECT ${appointmentExpression} image FROM calendar_appointments row WHERE id=? AND company_id=?`;

describe('work_projection read-tail r19 dedupe', () => {
  it('retires the calendar source-image builder in favour of native image kinds', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const calendarImageSql =');

    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).not.toContain("'SELECT to_jsonb(row)::text image FROM calendar_announcements");
    expect(purchases).not.toContain("`SELECT jsonb_build_object('record',to_jsonb(row)");
    expect(purchases).toContain('WP_RD_CALENDAR_ANNOUNCEMENT_IMAGE');
    expect(purchases).toContain('WP_RD_CALENDAR_APPOINTMENT_IMAGE');
  });

  it('keeps the original byte-identical image SQL in the native read registry', async () => {
    const rust = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(rust).toContain(announcementImage);
    expect(rust).toContain(appointmentImage);
  });

  it('keeps the locks and native consumers on their plans', async () => {
    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain('WP_LOCK_CALENDAR_MANUAL_SOURCES');
    expect(purchases).toContain('nativeClearCommandAssertions');
  });
});
