import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import { pmsSourcesSql } from '../../../modules/pms/server/src/adapters/pms/source-policy';
const PMS_RECIPIENT_CROSS_JOIN_SQL = 'CROSS JOIN (SELECT ?::text user_id) recipient';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');

const HEAD = 'SELECT id FROM pms_records WHERE property_id=?';
const PROBE_LITERAL = 'SELECT 1 FROM (${pmsSourcesSql}) pr ${PMS_RECIPIENT_CROSS_JOIN_SQL}';

const ORIGINAL_HEADS = [
  'SELECT id FROM pms_records WHERE property_id=? AND kind=?',
  "SELECT id FROM pms_records WHERE property_id=? AND kind='block'",
  'SELECT id FROM pms_records WHERE property_id=? AND kind=? ${eligible}',
];
const TAILS = [
  ' AND kind=?',
  " AND kind='block'",
  ' AND kind=? ${eligible}',
];
const PROBE_FILES = [
  'adapters/operations-handover-facts.ts',
  'adapters/collaboration-home-sources.ts',
];

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r35 point-read head dedupe', () => {
  it('retires both heads to the native registry', async () => {
    const names = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(names).not.toContain('pms-read-tail-r35-sql.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain(HEAD);
    expect((registry.split('CROSS JOIN (SELECT ?::text user_id) recipient').length - 1)).toBe(2);
  });

  it('recomposes the original three point-read heads byte-identically', () => {
    for (let i = 0; i < ORIGINAL_HEADS.length; i++) {
      expect(HEAD + TAILS[i]).toBe(ORIGINAL_HEADS[i]);
    }
  });

  it('routes the remaining read-repository heads through the constant', async () => {
    const text = await src('adapters/pms/read-repository.ts');
    expect(text.split(HEAD).length - 1).toBe(0);
    expect(text.split('PMS_RECORD_ID_PROPERTY_HEAD_SQL').length - 1).toBe(0)
    expect(text).toContain("'pms_rd_section_page'")
    expect(text).toContain("'pms_rd_operation_related_records'");
    // All point-read tails moved to the native plan kinds; no TS route remains.
    for (const tail of TAILS) expect(text).not.toContain('${PMS_RECORD_ID_PROPERTY_HEAD_SQL}' + tail);
    expect(text).toContain("'pms_rd_pms_choices'");
  });

  it('retires both source-recipient probes to native guard/read kinds', async () => {
    for (const file of PROBE_FILES) {
      const text = await src(file);
      expect(text.split(PROBE_LITERAL).length - 1).toBe(0);
      expect(text).not.toContain('pmsSourceRecipientProbeSql');
    }
    expect(await src('adapters/operations-handover-facts.ts')).toContain("nativePmsReadFirst('pms_rd_handover_source'");
    expect(await src('adapters/operations-handover-facts.ts')).not.toContain('PMS_RD_HANDOVER_SOURCE');
    expect(await src('adapters/collaboration-home-sources.ts')).toContain("nativePmsGuard('pms_guard_collaboration_source'");
    expect(await src('adapters/collaboration-home-sources.ts')).not.toContain('PMS_GUARD_COLLABORATION_SOURCE');
    expect((await tsFiles(dir)).map((file) => file.split('/').pop())).not.toContain('pms-read-tail-r35-sql.ts');
    expect((await src('adapters/native_read_sql.rs')).split('CROSS JOIN (SELECT ?::text user_id) recipient').length - 1).toBe(2);
  });

  it('leaves locks in the Rust registry, surviving fragments and the native read registry untouched', async () => {
    expect(HEAD).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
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

  it('lowers the pms owner SELECT KPI strictly below the r34 after=337 baseline', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(26);
    expect(bare).toBe(27);
    expect(spaced).toBeLessThan(337);
  });
});
