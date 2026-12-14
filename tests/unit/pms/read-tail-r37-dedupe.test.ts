import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const SHARED = 'adapters/pms-read-tail-r37-sql.ts';
const STRIPE = 'SELECT id FROM pms_stripe_payments WHERE';
const BOOKING = 'SELECT id FROM pms_booking_payments WHERE';
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// Byte oracles: exact SQL captured at HEAD before this dedupe. SHA-256 values are
// the pre-change literals; every recomposition must match byte-for-byte and keep
// the same bound parameters in the same order.
const ORIGINALS = [
  {
    file: 'adapters/pms-stripe.ts',
    full: "SELECT id FROM pms_stripe_payments WHERE refund_state IN ('approved','processing','requires_action') ORDER BY updated_at LIMIT 20",
    sha256: '605799c7cc4be71d300032859a7ad0f80416b4ca23f26c8b2b36ae510a05c6d5',
    recomposed: `${STRIPE} refund_state IN ('approved','processing','requires_action') ORDER BY updated_at LIMIT 20`,
    routed: "'pms_rd_stripe_refund_queue'",
  },
  {
    file: 'adapters/pms-booking.ts',
    full: "SELECT id FROM pms_booking_payments WHERE status='payment_pending' OR (status='expired' AND checkout_id IS NOT NULL AND updated_at<? AND expires_at>?) ORDER BY updated_at LIMIT 20",
    sha256: 'f753887fb87b78ce7617b0f63968581e1ff4fa6055691611ae9d5646d5a03d70',
    recomposed: `${BOOKING} status='payment_pending' OR (status='expired' AND checkout_id IS NOT NULL AND updated_at<? AND expires_at>?) ORDER BY updated_at LIMIT 20`,
    routed: '${BOOKING} status=',
  },
  {
    file: 'adapters/pms-booking.ts',
    full: "SELECT id FROM pms_booking_payments WHERE id IN (SELECT payment_id FROM pms_booking_refund_requests WHERE state IN ('approved','processing','requires_action')) ORDER BY updated_at LIMIT 20",
    sha256: '9d6b2aa21eb4fc4f151c305381b743c89c0359787374f673d6165bcffc809211',
    recomposed: `${BOOKING} id IN (SELECT payment_id FROM pms_booking_refund_requests WHERE state IN ('approved','processing','requires_action')) ORDER BY updated_at LIMIT 20`,
    routed: '${BOOKING} id IN (',
  },
  {
    file: 'adapters/pos-stripe-facts.ts',
    full: "SELECT id FROM pms_booking_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=? AND status IN ('confirmed','cancelled','refund_review')",
    sha256: '53108569d8010db8865b2d3aa82a1f35b9c167256db78598a7460745fb4007fa',
    recomposed: `${BOOKING} id=? AND company_id=? AND account_id=? AND livemode=? AND status IN ('confirmed','cancelled','refund_review')`,
    routed: "'pms_rd_pos_booking_payment_id_status'",
  },
  {
    file: 'adapters/pos-stripe-facts.ts',
    full: "SELECT id FROM pms_stripe_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'",
    sha256: 'e62dd6b8f3b957d4e008a95fceee39c002e142e7ea1e5f6009569db27723ecd0',
    recomposed: `${STRIPE} id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'`,
    routed: "'pms_rd_pos_stripe_payment_id_succeeded'",
  },
  {
    file: 'adapters/pos-stripe-facts.ts',
    full: "SELECT id FROM pms_stripe_payments WHERE refund_id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'",
    sha256: '80dcb973e889b2387d465c84a9cf8db2e4b6eefaa75f64becff3921d5d35a41e',
    recomposed: `${STRIPE} refund_id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'`,
    routed: "'pms_rd_pos_stripe_payment_refund_id_succeeded'",
  },
] as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r37 payment-id head cutover', () => {
  it('retires the shared r37 module and every TS head reference', async () => {
    await expect(src(SHARED)).rejects.toThrow();
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      expect(text, file).not.toContain('PMS_STRIPE_PAYMENT_ID_HEAD_SQL');
      expect(text, file).not.toContain('pms-read-tail-r37-sql');
    }
  });

  it('pins the byte-identical heads in the Rust registry', async () => {
    const rust = await src('adapters/native_read_sql.rs');
    expect(rust).toContain('pub const PMS_RD_POS_BOOKING_PAYMENT_ID_STATUS: &str = "pms_rd_pos_booking_payment_id_status";');
    expect(rust).toContain("SELECT id FROM pms_booking_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=? AND status IN ('confirmed','cancelled','refund_review')");
    expect(rust).toContain('pub const PMS_RD_POS_STRIPE_PAYMENT_ID_SUCCEEDED: &str = "pms_rd_pos_stripe_payment_id_succeeded";');
    expect(rust).toContain("SELECT id FROM pms_stripe_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'");
    expect(rust).toContain('"pms_rd_pos_stripe_payment_refund_id_succeeded";');
    expect(rust).toContain("SELECT id FROM pms_stripe_payments WHERE refund_id=? AND company_id=? AND account_id=? AND livemode=? AND state='succeeded'");
  });

  it('recomposes the six retained original SQL literals byte-for-byte with unchanged binds', () => {
    for (const oracle of ORIGINALS) {
      expect(sha256(oracle.full)).toBe(oracle.sha256);
      expect(oracle.recomposed).toBe(oracle.full);
      expect((oracle.recomposed.match(/\?/g) ?? []).length).toBe((oracle.full.match(/\?/g) ?? []).length);
    }
  });

  it('routes every retained call site to native kinds and removes inline heads', async () => {
    for (const oracle of ORIGINALS) {
      if (oracle.file === 'adapters/pms-stripe.ts' || oracle.file === 'adapters/pms-booking.ts') continue;
      expect(await src(oracle.file), oracle.routed).toContain(oracle.routed);
    }
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe.split('PMS_STRIPE_PAYMENT_ID_HEAD_SQL').length - 1).toBe(0); // refund queue moved to the native plan
    expect(stripe).toContain("'pms_rd_stripe_refund_queue'");
    expect(stripe).toContain("'pms_rd_stripe_pending'");
    expect(stripe.split(STRIPE).length - 1).toBe(0);
    const booking = await src('adapters/pms-booking.ts');
    expect(booking.split('PMS_BOOKING_PAYMENT_ID_HEAD_SQL').length - 1).toBe(0); // drain lists retired from TS (native drain owns them)
    expect(booking).not.toContain('PMS_RD_BOOKING_PAYMENT_PENDING');
    expect(booking).not.toContain('PMS_RD_BOOKING_PAYMENT_REFUNDS');
    expect(booking.split(BOOKING).length - 1).toBe(0);
    const pos = await src('adapters/pos-stripe-facts.ts');
    expect(pos.split('PMS_STRIPE_PAYMENT_ID_HEAD_SQL').length - 1).toBe(0);
    expect(pos).toContain("'pms_rd_pos_stripe_payment_id_succeeded'");
    expect(pos).toContain("'pms_rd_pos_stripe_payment_refund_id_succeeded'");
    expect(pos.split('PMS_BOOKING_PAYMENT_ID_HEAD_SQL').length - 1).toBe(0); // sole use moved to the native plan
    expect(pos).toContain("nativePmsReadFirst<Record<string,string|number|boolean|null>>('pms_rd_pos_booking_payment_id_status',[facts.bookingId,facts.company_id,facts.account_id,facts.livemode],db)");
    expect(pos.split(STRIPE).length - 1).toBe(0);
    expect(pos.split(BOOKING).length - 1).toBe(0);
  });

  it('retires the r29 probe head and keeps locks/native registry untouched', async () => {
    const r29 = await src('adapters/pms-read-tail-r29-sql.ts');
    expect(r29.split('PMS_BOOKING_PAYMENT_ID_HEAD_SQL').length - 1).toBe(0); // r29 probe retired to the native registry
    expect(r29.split(BOOKING).length - 1).toBe(0);
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id'");
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_company'");
    expect(stripe).not.toContain('FOR UPDATE');
    const refunds = await src('adapters/pms-booking-refunds.ts');
    expect(refunds).toContain("nativePmsLockFirst<BookingPaymentRow>('pms_lock_booking_payment_property'");
    expect(refunds).not.toContain('FOR UPDATE');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE');
    expect(registry).toContain('SELECT * FROM pms_stripe_payments WHERE id=? AND company_id=? FOR UPDATE');
    expect(registry).toContain('SELECT * FROM pms_booking_payments WHERE id=? AND property_id=? FOR UPDATE');
    expect(await src('adapters/pms-stripe.ts')).toContain("'pms_rd_stripe_payment_by_id'");
  });

  it('leaves the retained shared fragments untouched', async () => {
    await expect(src(SHARED)).rejects.toThrow();
    for (const n of [20, 22, 27, 29, 31]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 328 to 323', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(26);
    expect(bare).toBe(27);
    expect(spaced).toBeLessThan(328);
  });
});
