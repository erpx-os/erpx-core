import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const SQL = 'SELECT * FROM pms_booking_payments WHERE id=?';
const REGISTRY = 'adapters/native_read_sql.rs';
const CONST = 'PMS_BOOKING_PAYMENT_BY_ID_SQL';
const CALL_SITES = [
  'adapters/pms-booking.ts',
  'adapters/pms-booking-refunds.ts',
];

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r18 byte-identical point-read dedupe', () => {
  it('retires the shared SQL text to the native booking-payment kind', async () => {
    const names = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(names).not.toContain('pms-read-tail-r18-sql.ts');
    expect(await src(REGISTRY)).toContain(`const SQL_BOOKING_PAYMENT_BY_ID: &str = "${SQL}";`);
  });

  it('retires every point-read call site to the native booking-payment kind', async () => {
    for (const name of CALL_SITES) {
      const text = await src(name);
      expect(text).not.toContain(CONST);
      expect(text).not.toContain(`'${SQL}'`);
    }
    expect(await src('adapters/pms-booking.ts')).toContain("'pms_rd_booking_payment_by_id'");
    expect(await src('adapters/pms-booking-refunds.ts')).toContain("'pms_rd_refund_by_id'");
  });

  it('keeps the fragment read-only and leaves FOR UPDATE locks in the Rust lock registry', async () => {
    expect(SQL).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    const booking = await src('adapters/pms-booking.ts');
    expect(booking).toContain("nativePmsLockFirst<BookingPaymentRow>('pms_lock_booking_payment_by_id'");
    expect(booking).not.toContain('FOR UPDATE');
    const refunds = await src('adapters/pms-booking-refunds.ts');
    expect(refunds).toContain("'pms_lock_booking_payment_property'");
    expect(refunds).not.toContain('PMS_LOCK_BOOKING_PAYMENT_STATUS');
    expect(refunds).not.toContain('FOR UPDATE');
    const registry = await src(REGISTRY);
    expect(registry).toContain('SELECT * FROM pms_booking_payments WHERE id=? FOR UPDATE');
    expect(registry).toContain('SELECT status FROM pms_booking_payments WHERE id=? FOR UPDATE');
  });

  it('lowers the pms owner SELECT KPI strictly below the r17 after=490 baseline', async () => {
    let count = 0;
    for (const file of await tsFiles(dir)) count += (await readFile(file, 'utf8')).split('SELECT ').length - 1;
    // r19 deduped the two 4x import-batches/postings projection fragments below r18 after=487;
    // r20 deduped the 3x pms_properties and 3x pms_records projections below r19 after=481.
    // r21 deduped the 4x parameterized recipient cross-join fragment below r20 after=477.
    expect(count).toBe(26);
    expect(count).toBeLessThan(490);
  });
});
