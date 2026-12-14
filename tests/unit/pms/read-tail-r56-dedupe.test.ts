import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const exists = async (name: string) => {
  try { await src(name); return true; } catch { return false; }
};

// r56 was the owner-local renderer for the two home count heads. The
// hotelMetrics native cut moved those exact bytes into the allow-listed Rust
// plan, removed the fragments from r38 and deleted the renderer file. This
// suite is now the retirement check that no TypeScript copy survives.
const RETIRED_SOURCE = 'adapters/pms-read-tail-r56-sql.ts';
const RETIRED_FRAGMENTS = ['PMS_HOME_ACTIVE_ROOM_COUNT_SQL', 'PMS_HOME_STAY_STATE_COUNT_SQL'] as const;
const RETIRED_BYTES = [
  "SELECT count(*) FROM pms_records r WHERE r.property_id=p.id AND r.kind='room' AND r.data_json::jsonb->>'active'='true'",
  "SELECT count(*) FROM pms_records s WHERE s.property_id=p.id AND s.kind='stay' AND s.data_json::jsonb->>'state'",
] as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r56 retirement after the hotelMetrics native cut', () => {
  it('deletes the renderer file and both dead count fragments', async () => {
    expect(await exists(RETIRED_SOURCE)).toBe(false);
    expect(await exists('adapters/pms-read-tail-r38-sql.ts')).toBe(false);
    expect(await exists('adapters/pms-read-tail-r41-sql.ts')).toBe(false);
    for (const ts of await tsFiles(new URL('adapters/', dir))) {
      const text = await readFile(ts, 'utf8');
      for (const fragment of RETIRED_FRAGMENTS) expect(text).not.toContain(fragment);
    }
  });

  it('keeps the retired count bytes only in the native hotelMetrics plan', async () => {
    const rust = await src('adapters/native_read_sql.rs');
    expect(rust).toContain('pub const PMS_RD_HOTEL_METRICS: &str = "pms_rd_hotel_metrics";');
    for (const bytes of RETIRED_BYTES) expect(rust).toContain(bytes);
    const bridge = await src('adapters/native-pms-read.ts');
    expect(bridge).not.toContain("export const PMS_RD_HOTEL_METRICS = 'pms_rd_hotel_metrics';");
    const home = await src('adapters/pms/home.ts');
    expect(home).toContain('nativeHomeMetrics({');
  });

  it('leaves locks, the native registry, cross-owner families and prior helpers untouched', async () => {
    const pms = await src('adapters/pms.ts');
    expect(pms).toContain("nativePmsLockFirst<PropertyRow>('pms_lock_property_command', [facts.id, facts.id, facts.companyId], db)");
    expect(pms).not.toContain('FOR UPDATE OF p');
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id', [facts.id], db)");
    expect(stripe).not.toContain('FOR UPDATE');
    const fa = await src('adapters/feature-availability.ts');
    expect(fa).toContain("nativePmsLockStatement('pms_lock_feature_rollout', [companyId, moduleId], db)");
    expect(fa).not.toContain('FOR SHARE');
    const ars = await src('adapters/attachment-read-sources.ts');
    expect(ars).toContain("nativePmsLockStatement('pms_lock_attachment_read_sources',[],database)");
    expect(ars).not.toContain('LOCK TABLE');
    const rust = await src('adapters/native_read_sql.rs');
    expect((rust.match(/^pub const PMS_RD_/gm) ?? []).length).toBe(154);
    // Lock literals stay byte-identical in the Rust registry; only the TS call sites moved.
    expect(rust).toContain('WHERE p.id=? AND p.company_id=? FOR UPDATE OF p');
    expect(rust).toContain('SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE');
    expect(rust).toContain('SELECT module_id FROM company_feature_rollouts WHERE company_id=? AND module_id=? FOR SHARE');
    expect(rust).toContain('LOCK TABLE pms_properties,pms_records IN SHARE ROW EXCLUSIVE MODE');
    expect(rust).toContain('const SQL_STAY_COMMAND: &str = "WITH scope AS (');
    const bridge = await src('adapters/native-pms-read.ts');
    expect((bridge.match(/^export const PMS_RD_/gm) ?? []).length).toBe(3);
    // The pms_properties family has cross-owner consumers and stays inline.
    expect(await src('adapters/pms-read-tail-r20-sql.ts')).toContain('export const PMS_PROPERTIES_PROJECTION_SQL = contract.pmsPropertiesProjection');
    expect(await src('adapters/pms-read-tail-r29-sql.ts')).not.toContain('PMS_PROPERTIES_TEN_COL_JOIN_SQL');
    for (const n of [20, 22, 27, 29, 31, 39, 44, 45, 49, 50, 53]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length, `r${n}`).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 243 to 234', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(17);
    expect(bare).toBe(18);
    expect(spaced).toBeLessThan(243);
    expect(bare).toBeLessThan(245);
  });
});
