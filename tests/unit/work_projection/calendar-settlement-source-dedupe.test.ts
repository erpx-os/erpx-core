import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';

const adapter = () =>
  new URL('../../../modules/work-projection/server/src/adapters/work-calendar-package-obligation-sources.ts', import.meta.url);
const pub = () =>
  new URL('../../../modules/work-projection/server/src/public/work-calendar-package-obligation-sources.ts', import.meta.url);
const registry = () =>
  new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url);

// The eight former TypeScript settlement source tables, byte-identical in the
// native lock (which also locks calendar_appointment_participants).
const lockSql =
  'LOCK TABLE calendar_announcements,calendar_appointments,calendar_appointment_participants,calendar_attendees,calendar_series,calendar_occurrence_exceptions,calendar_occurrence_responses,calendar_reminder_deliveries,calendar_history IN SHARE MODE';

describe('work calendar settlement source dedupe', () => {
  it('keeps no TypeScript settlement source selection or map', async () => {
    const source = await readFile(adapter(), 'utf8');
    expect(source).not.toContain('SELECT');
    expect(source).not.toContain('settlementSourceRows');
    expect(source).not.toContain('workCalendarSettlementSources');
    expect(source).toContain('nativeWorkLock(WP_LOCK_CALENDAR_SETTLEMENT_SOURCES,[],database)');
    expect(await readFile(pub(), 'utf8')).not.toContain('workCalendarSettlementSources');
    expect(await readFile(pub(), 'utf8')).toContain('lockWorkCalendarSettlementSources');
  });

  it('pins the former source tables byte-identically in the native lock', async () => {
    const rust = await readFile(registry(), 'utf8');
    expect(rust).toContain(`"${lockSql}"`);
    expect(rust).toContain('WP_LOCK_CALENDAR_SETTLEMENT_SOURCES => LOCK_CALENDAR_SETTLEMENT_SOURCES');
    for (const table of [
      'calendar_announcements', 'calendar_appointments', 'calendar_attendees',
      'calendar_series', 'calendar_occurrence_exceptions', 'calendar_occurrence_responses',
      'calendar_reminder_deliveries', 'calendar_history',
    ]) expect(lockSql).toContain(table);
  });
});
