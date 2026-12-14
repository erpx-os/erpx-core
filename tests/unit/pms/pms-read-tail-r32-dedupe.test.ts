import { access, readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const adapter = 'adapters/pms-booking-changes.ts';
const registry = 'adapters/native_read_sql.rs';
const REMOVED = 'adapters/pms-read-tail-r32-sql.ts';

const CORE = "SELECT a.*,COALESCE((SELECT SUM((part->>'amount')::bigint) FROM pms_booking_refund_requests r CROSS JOIN LATERAL jsonb_array_elements(r.allocations_json::jsonb) part WHERE r.payment_id=a.payment_id AND part->>'entryId'=a.entry_id),0) refunded FROM pms_booking_allocations a WHERE a.stay_id=?";
const ORDERED = `${CORE} ORDER BY a.created_at,a.id`;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms allocation-refund r32 family retirement', () => {
  it('plans both closed variants byte-identically in the Rust read registry', async () => {
    const rust = await src(registry);
    expect(rust).toContain(CORE);
    expect(rust).toContain(ORDERED);
    expect(rust).toContain('pub const PMS_RD_BOOKING_ALLOCATION_REFUND: &str = "pms_rd_booking_allocation_refund";');
    expect(rust).toContain('pub const PMS_RD_BOOKING_ALLOCATION_REFUND_ORDERED: &str =');
  });

  it('routes both call sites through native kinds and removes the inline literals', async () => {
    const text = await src(adapter);
    expect(text).toContain('nativePmsReadAll');
    expect(text).toContain("'pms_rd_booking_allocation_refund',");
    expect(text).toContain("'pms_rd_booking_allocation_refund_ordered',");
    expect(text).not.toContain('pmsBookingAllocationRefundSql');
    expect(text).not.toContain(CORE);
    expect(text).not.toContain('ORDER BY a.created_at,a.id');
    await expect(access(new URL(REMOVED, dir))).rejects.toThrow();
  });

  it('leaves locks, prior fragments and the registry untouched', async () => {
    const booking = await src(adapter);
    expect(booking).toContain(">('pms_lock_booking_change', [facts.proposal_id], db)");
    expect(booking).not.toContain('FOR UPDATE');
    expect(booking).toContain("'pms_rd_write_context'");
    expect(booking).not.toContain('PMS_RD_WRITE_CONTEXT');
    expect(booking).toContain('from "./native-pms-read"');
    expect(booking).not.toContain('pms-read-tail-r31-sql');
    const rust = await src(registry);
    expect(rust).toContain('const SQL_LOCK_BOOKING_CHANGE: &str = "SELECT * FROM pms_booking_changes WHERE id=? FOR UPDATE";');
    for (const prior of [20, 22, 27, 29, 31]) {
      expect((await src(`adapters/pms-read-tail-r${prior}-sql.ts`)).length, `r${prior}`).toBeGreaterThan(0);
    }
    expect(rust).toContain('const SQL_STAY_COMMAND: &str = "WITH scope AS (');
  });

  it('lowers the pms owner SELECT KPI below the r32 after=345 baseline', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(26);
    expect(bare).toBe(27);
    expect(spaced).toBeLessThan(345);
  });
});
