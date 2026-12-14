import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const SHARED = 'adapters/pms-read-tail-r34-sql.ts';

const HEADS = {
  requestId: 'SELECT r.id FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id',
  count: 'SELECT count(*) n FROM pms_booking_refund_requests r\n    JOIN pms_booking_payments p ON p.id=r.payment_id',
  detail: 'SELECT r.id,p.property_id,r.amount_minor,p.status,r.state refund_state,r.created_at,r.last_error,r.reason FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id',
} as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r34 refund/payment join-head cutover', () => {
  it('retires the shared r34 module and every TS join-head call site', async () => {
    await expect(src(SHARED)).rejects.toThrow();
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      expect(text, file).not.toContain('pmsRefundPaymentJoinHeadSql');
      expect(text, file).not.toContain('pms-read-tail-r34-sql');
    }
  });

  it('pins the requestId head byte-identically in the Rust registry', async () => {
    const rust = await src('adapters/native_read_sql.rs');
    expect(rust).toContain('pub const PMS_RD_POS_BOOKING_REFUND_REQUEST: &str = "pms_rd_pos_booking_refund_request";');
    expect(rust).toContain(`const SQL_POS_BOOKING_REFUND_REQUEST: &str = "${HEADS.requestId} WHERE r.provider_id=? AND p.company_id=? AND p.account_id=? AND p.livemode=?";`);
  });

  it('retires every refund join-head call site to native kinds', async () => {
    const pos = await src('adapters/pos-stripe-facts.ts');
    expect(pos).toContain("'pms_rd_pos_booking_refund_request'");
    expect(pos).not.toContain(HEADS.requestId);
    const controls = await src('adapters/hospitality-day-controls.ts');
    expect(controls).toContain("'pms_rd_failed_booking_refunds'");
    expect(controls).toContain("'pms_rd_failed_counter_refunds'");
    expect(controls).not.toContain(HEADS.count);
    const details = await src('adapters/pms/record-details.ts');
    expect(details).toContain("'pms_rd_refund_detail_booking'");
    expect(details).toContain("'pms_rd_refund_detail_counter'");
    expect(details).not.toContain(HEADS.detail);
    const pms = await src('adapters/pms.ts');
    expect(pms).toContain("'pms_rd_refund_detail_receipts'");
    const refunds = await src('adapters/pms-booking-refunds.ts');
    expect(refunds).not.toContain('PMS_RD_REFUND_PROPERTY');
    expect(refunds).not.toContain('PMS_RD_REFUND_RECEIPTS');
    const booking = await src('adapters/pms-booking.ts');
    expect(booking).toContain("'pms_rd_refund_brief'");
  });

  it('leaves locks in the Rust registry and r18-r32 fragments untouched', async () => {
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id'");
    expect(stripe).not.toContain('FOR UPDATE');
    const refunds = await src('adapters/pms-booking-refunds.ts');
    expect(refunds).toContain("nativePmsLockFirst<BookingPaymentRow>('pms_lock_booking_payment_property'");
    expect(refunds).not.toContain('FOR UPDATE');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE');
    expect(registry).toContain('SELECT * FROM pms_booking_payments WHERE id=? AND property_id=? FOR UPDATE');
    expect(await src('adapters/hospitality-day-controls.ts')).toContain("'pms_rd_charge_correction_pending_count'");
    for (const n of [20, 22, 27, 29, 31]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI strictly below the r33 after=344 baseline', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(17);
    expect(bare).toBe(18);
    expect(spaced).toBeLessThan(344);
  });
});
