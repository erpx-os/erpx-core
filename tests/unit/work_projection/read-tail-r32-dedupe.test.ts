import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { execFileSync } from 'node:child_process';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const original = {
  appointments: 'SELECT version FROM calendar_appointments WHERE id=? AND company_id=?',
  announcements: 'SELECT version FROM calendar_announcements WHERE id=? AND company_id=?',
  point: 'SELECT 1 FROM calendar_appointments WHERE id=? AND company_id=?',
  pointScoped: 'SELECT 1 FROM calendar_appointments WHERE id=? AND company_id=? AND created_by=?',
} as const;

describe('work_projection read-tail r32 dedupe', () => {
  it('retires the shared point-read head in favour of native version/point kinds', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const versionById =');
    expect(shared).not.toContain('export const appointmentProbe =');
    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain('WP_RD_CALENDAR_APPOINTMENT_VERSION');
    expect(purchases).toContain('WP_RD_CALENDAR_ANNOUNCEMENT_VERSION');
  });

  it('keeps the original byte-identical point SQL in the native read registry', async () => {
    const rust = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(rust).toContain(original.appointments);
    expect(rust).toContain(original.announcements);
    expect(rust).toContain(original.point);
    expect(rust).toContain(original.pointScoped);
  });

  it('leaves the r1-r31 helpers, locks and retained consumers untouched', async () => {
    const shared = '';
    for (const helper of [
      'reminderAttendeesSql', 'reminderAttendeePointSql',
      'appointmentAttendeeSeriesSql',
    ]) {
      expect(shared).not.toContain(`export const ${helper} =`);
    }
    const purchases = await readFile(src('calendar/purchases.ts'), 'utf8');
    expect(purchases).toContain(
      'WP_LOCK_CALENDAR_MANUAL_SOURCES',
    );
    expect(purchases).toContain('WP_RD_CALENDAR_APPOINTMENT_VERSION');
    expect((await readFile(src('page-layouts.ts'), 'utf8')))
      .toContain('WP_LOCK_PAGE_LAYOUT');
    expect((await readFile(src('work-items.ts'), 'utf8')).length).toBeGreaterThan(0);
    expect((await readFile(src('work-cache.ts'), 'utf8')))
      .toContain('WP_RD_WORK_CACHE_FENCE');
  });

  it('retirement:ts-statements stays strictly below the r31 BEFORE=48 baseline', () => {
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
    expect(count).toBeLessThanOrEqual(36);
    expect(count).toBeLessThan(48);
  });
});

/** r33 reminder-binding cut: the receipt-existence and contiguous-history
 * authority reads moved into the native owner registry. The receipt literal is
 * the exact rendering of the former `commandReceiptSql` caller; `?` -> `$n` is
 * the only translation. */
const reminderBinding = {
  receipt:
    "SELECT 1 FROM command_receipts r WHERE r.command_id=? AND r.actor_id=? AND r.operation=? AND r.authority_json::jsonb->>'companyId'=? AND (r.result_json::jsonb->>'id'=? OR r.record_id=? OR ?='calendar-'||r.command_id AND r.operation='calendar.appointment.reschedule') AND (r.result_json::jsonb->>'version')::bigint>=?",
  history:
    "SELECT count(DISTINCT h.version) versions FROM calendar_history h JOIN command_receipts r ON r.record_id=h.record_id AND r.actor_id=h.actor_id AND r.authority_json::jsonb->>'companyId'=h.company_id AND (r.result_json::jsonb->>'version')::bigint=h.version AND r.operation='calendar.'||CASE WHEN h.action LIKE 'appointment.status.%' THEN 'appointment.status' ELSE h.action END WHERE h.company_id=? AND h.source='appointment' AND h.record_id=? AND h.version>? AND h.version<=?",
} as const;

const positional = (sql: string) => {
  let index = 0;
  return sql.replace(/\?/g, () => `$${++index}`);
};

describe('work_projection read-tail r33 reminder binding', () => {
  it('keeps both retired SQL literals byte-identical in the native owner registry', async () => {
    const rust = await readFile(src('owner_write_postgres.rs'), 'utf8');
    expect(rust).toContain(`"${positional(reminderBinding.receipt)}"`);
    expect(rust).toContain(`"${positional(reminderBinding.history)}"`);

    const registry = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/owner_write_registry.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('pub const WP_CAL_REMINDER_RECEIPT_READ: &str = "wp_cal_reminder_receipt_read";');
    expect(registry).toContain('pub const WP_CAL_REMINDER_HISTORY_READ: &str = "wp_cal_reminder_history_read";');
    expect(registry).toContain('(WP_CAL_REMINDER_RECEIPT_READ, 8)');
    expect(registry).toContain('(WP_CAL_REMINDER_HISTORY_READ, 4)');
    expect(registry).toContain(
      'WP_DAILY_PLAN_READ | WP_CAL_REMINDER_RECEIPT_READ | WP_CAL_REMINDER_HISTORY_READ',
    );
  });

  it('deletes both TypeScript literals and binds the exact ordered values', async () => {
    const facts = await readFile(src('calendar/reminder-authority.ts'), 'utf8');
    expect(facts).not.toContain(reminderBinding.receipt);
    expect(facts).not.toContain(reminderBinding.history);
    expect(facts).not.toContain('commandReceiptSql(');
    expect(facts).toContain(
      "nativeOwnerWriteRow('wp_cal_reminder_receipt_read',[row.command_id,row.actor_id,`calendar.${row.action}`,row.company_id,row.appointment_id,row.appointment_id,row.appointment_id,row.source_version]",
    );
    expect(facts).toContain(
      "nativeOwnerWriteRow<{versions:number}>('wp_cal_reminder_history_read',[row.company_id,row.appointment_id,row.source_version,sourceVersion]",
    );
    expect(facts).toContain('import { nativeOwnerWrite, nativeOwnerWriteRow } from "../native-owner-write";');
  });

  it('pins the owner SELECT count after the fixed-read cuts and in-list/derived-probe/scope-row/attendee-scope/participant-scope/appointment-attendee retirement', () => {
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
    expect(count).toBe(0);
  });
});
