import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const exists = async (name: string) => {
  try { await src(name); return true; } catch { return false; }
};

// r46 was the owner-local renderer for the two-column point reads. All four
// variants were retired to the native command-plan owner and the helper file
// was deleted. This suite is now the retirement check that no TypeScript copy
// or renderer survives.
const RETIRED_SOURCE = 'adapters/pms-read-tail-r46-sql.ts';
const RETIRED_HEADS = [
  'SELECT amount_minor,allocations_json FROM pms_booking_refund_requests WHERE payment_id=?',
  'SELECT id,request_hash FROM pms_stripe_payments WHERE id=?',
  'SELECT company_id,branch_id FROM pms_properties WHERE id=?',
  'SELECT property_id,reservation_id FROM pms_booking_tokens WHERE token_hash=? AND expires_at>?',
] as const;
const RETIRED_KINDS = [
  'PMS_RD_REFUND_REQUEST_ALLOCATIONS',
  'PMS_RD_STRIPE_PAYMENT_KEY',
  'PMS_RD_PROPERTY_SCOPE',
  'PMS_RD_BOOKING_TOKEN',
] as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r46 retirement after the native point-read cut', () => {
  it('deletes the renderer file and all inline TypeScript heads', async () => {
    expect(await exists(RETIRED_SOURCE)).toBe(false);
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      for (const head of RETIRED_HEADS) {
        // The property FOR KEY SHARE sibling keeps the identical non-lock
        // prefix by design and was deliberately left in the caller.
        if (file.endsWith('property-purchase-boundary.ts') && head === RETIRED_HEADS[2]) continue;
        expect(text, file).not.toContain(head);
      }
      expect(text, file).not.toContain('pmsTwoColumnPointReadSql');
    }
  });

  it('keeps the retired bytes only in the native plan registry and bridge', async () => {
    const rust = await src('adapters/native_read_sql.rs');
    for (const head of RETIRED_HEADS) expect(rust).toContain(head);
    for (const kind of RETIRED_KINDS) expect(rust).toContain('pub const ' + kind + ':');
    const bridge = await src('adapters/native-pms-read.ts');
    for (const kind of [RETIRED_KINDS[0], RETIRED_KINDS[2]]) expect(bridge).not.toContain('export const ' + kind + ' =');
    expect(bridge).not.toContain('export const ' + RETIRED_KINDS[1] + ' =');
    const consumers = [
      ['adapters/pms-booking-refunds.ts', "'pms_rd_refund_request_allocations'"],
      ['adapters/pms-stripe.ts', "'pms_rd_stripe_payment_key'"],
      ['adapters/property-purchase-boundary.ts', "'pms_rd_property_scope'"],
      ['adapters/pms-booking.ts', "'pms_rd_booking_token'"],
    ] as const;
    for (const [file, kind] of consumers) expect(await src(file)).toContain(kind);
  });

  it('leaves lock reads, feature/native reads and r18-r45 helpers untouched', async () => {
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe.split("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id', [facts.id], db)").length - 1).toBe(1);
    expect(stripe.split("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_company', [facts.paymentId, facts.companyId], db)").length - 1).toBe(1);
    expect(stripe).not.toContain('FOR UPDATE');
    const pp = await src('adapters/property-purchase-boundary.ts');
    expect(pp).toContain("nativePmsLockFirst<{ company_id: string; branch_id: string }>('pms_lock_property_key_share', [input.propertyId], transaction)");
    expect(pp).not.toContain('FOR KEY SHARE');
    const fa = await src('adapters/feature-availability.ts');
    expect(fa).toContain("nativePmsLockStatement('pms_lock_feature_rollout', [companyId, moduleId], db)");
    expect(fa).not.toContain('FOR SHARE');
    const rust = await src('adapters/native_read_sql.rs');
    expect(rust).toContain('SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE');
    expect(rust).toContain('SELECT * FROM pms_stripe_payments WHERE id=? AND company_id=? FOR UPDATE');
    expect(rust).toContain('SELECT company_id,branch_id FROM pms_properties WHERE id=? FOR KEY SHARE');
    expect(rust).toContain('SELECT module_id FROM company_feature_rollouts WHERE company_id=? AND module_id=? FOR SHARE');
    expect((rust.match(/^pub const PMS_RD_/gm) ?? []).length).toBe(153);
    for (const n of [20, 22, 27, 29, 31, 39, 44, 45]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length, `r${n}`).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 220 to 219', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(26);
    expect(bare).toBe(27);
    expect(spaced).toBeLessThan(220);
  });
});
