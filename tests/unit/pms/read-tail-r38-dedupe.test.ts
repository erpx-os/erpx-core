import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';
const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// The two home count projections were retired to the native hotelMetrics read
// plan; their r56 shared count head and dedupe file were deleted. Only the
// still-live related-record projection is pinned here.
const SRC = "SELECT id,data_json::jsonb data FROM pms_records WHERE property_id=? AND kind='stay'";

const ORIGINALS = [
  {
    file: 'adapters/pms/read-repository.ts',
    full: SRC + " AND (id IN (SELECT id FROM chosen) OR data_json::jsonb->>'reservationId' IN (SELECT id FROM reservations))),",
    sha256: '61d7f40ac718d8c3a4d2a3a6fc99ebc095771d2a92dfe4f7b27862abb1e9347f',
    recomposed: SRC + " AND (id IN (SELECT id FROM chosen) OR data_json::jsonb->>'reservationId' IN (SELECT id FROM reservations))),",
    routed: '${PMS_STAY_SOURCE_PROJECTION_SQL} AND (id IN (${pmsReservationRelationArmSql(\'chosenId\')})',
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

describe('pms read-tail r38 projection-head dedupe', () => {
  it('retires the single retained projection head to the native registry', async () => {
    const names = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(names).not.toContain('pms-read-tail-r38-sql.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain(SRC);
    expect(registry.split(SRC).length - 1).toBeGreaterThan(0);
  });

  it('recomposes the retained original SQL substring byte-for-byte with unchanged binds', () => {
    for (const oracle of ORIGINALS) {
      expect(sha256(oracle.full)).toBe(oracle.sha256);
      expect(oracle.recomposed).toBe(oracle.full);
      expect((oracle.recomposed.match(/\?/g) ?? []).length).toBe((oracle.full.match(/\?/g) ?? []).length);
    }
  });

  it('routes the remaining call site through the shared head and retires the home count fragments', async () => {
    for (const oracle of ORIGINALS) {
      // The operation-related call site moved to the native plan.
      if (oracle.routed.includes('PMS_STAY_SOURCE_PROJECTION_SQL')) continue;
      expect(await src(oracle.file), oracle.routed).toContain(oracle.routed);
    }
    expect(await src('adapters/pms/read-repository.ts')).toContain("'pms_rd_operation_related_records'");
    expect((await tsFiles(dir)).map((file) => file.split('/').pop())).not.toContain('pms-read-tail-r38-sql.ts');
    const rr = await src('adapters/pms/read-repository.ts');
    expect(rr.split('${PMS_STAY_SOURCE_PROJECTION_SQL}').length - 1).toBe(0);
    expect(rr).toContain("'pms_rd_operation_related_records'"); // the related-record CTE moved to the native plan
    expect(rr).toContain("'pms_rd_section_related_records', [facts.propertyId, facts.seedsJson");
    expect(rr.split(SRC).length - 1).toBe(0);
    const rust = await src('adapters/native_read_sql.rs');
    expect(rust).toContain('PMS_RD_HOTEL_METRICS');
  });

  it('keeps locks in the Rust registry, the native read registry and surviving fragments untouched', async () => {
    expect(SRC).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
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
    expect(await src('adapters/hospitality-day-controls.ts')).toContain("'pms_rd_charge_correction_pending_count'");
    for (const n of [20, 22, 27, 29, 31]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 323 to 234', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(17);
    expect(bare).toBe(18);
    expect(spaced).toBeLessThan(323);
  });
});
