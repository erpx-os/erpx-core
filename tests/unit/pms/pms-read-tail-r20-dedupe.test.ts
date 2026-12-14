import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import { PMS_PROPERTIES_PROJECTION_SQL, PMS_RECORDS_PROJECTION_SQL } from '../../../modules/pms/server/src/adapters/pms-read-tail-r20-sql';
import contract from '../../../modules/pms/server/src/adapters/read-tail-fragments.json';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const SHARED = 'adapters/pms-read-tail-r20-sql.ts';
const REGISTRY = 'adapters/native_read_sql.rs';
const CALL_SITES = [
  'adapters/platform-owner-projection-sources.ts',
  'adapters/hospitality-owner-projection-sources.ts',
];
// Rendered oracles. Exact bytes live in the Rust-owned contract; the shared
// module only re-exports them under its existing names.
const PROPERTIES = 'SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties';
const RECORDS = 'SELECT "id","property_id","kind","data_json","version","updated_at" FROM pms_records';

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r20 byte-identical owner-projection dedupe', () => {
  it('reads each shared SQL text from the contract exactly once', async () => {
    const shared = await src(SHARED);
    expect(shared).toContain('read-tail-fragments.json');
    expect(shared).not.toContain(PROPERTIES);
    expect(shared).not.toContain(RECORDS);
    expect(contract.pmsPropertiesProjection).toBe(PROPERTIES);
    expect(contract.pmsRecordsProjection).toBe(RECORDS);
    expect(PMS_PROPERTIES_PROJECTION_SQL).toBe(PROPERTIES);
    expect(PMS_RECORDS_PROJECTION_SQL).toBe(RECORDS);
  });

  it('routes every projection source through the shared fragments with no inline literal', async () => {
    for (const name of CALL_SITES) {
      const text = await src(name);
      // one import + one use for each constant in every call-site file
      expect(text.split('PMS_PROPERTIES_PROJECTION_SQL').length - 1).toBe(2);
      expect(text.split('PMS_RECORDS_PROJECTION_SQL').length - 1).toBe(2);
      expect(text).not.toContain(PROPERTIES);
      expect(text).not.toContain(RECORDS);
    }
  });

  it('keeps the fragments read-only and leaves distinct fragments/locks inline', async () => {
    for (const sql of [PROPERTIES, RECORDS]) {
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    const hospitality = await src(CALL_SITES[1]);
    expect(hospitality).toContain('pms_postings: PMS_POSTINGS_PROJECTION_SQL');
    expect(hospitality).toContain('pms_sources: contract.pmsSourcesProjection');
    expect(hospitality).toContain('read-tail-fragments.json');
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id'");
    expect(stripe).not.toContain('FOR UPDATE');
    expect(await src(REGISTRY)).toContain('SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE');
  });

  it('lowers the pms owner SELECT KPI strictly below the r19 after=481 baseline', async () => {
    let count = 0;
    for (const file of await tsFiles(dir)) count += (await readFile(file, 'utf8')).split('SELECT ').length - 1;
    // r21 deduped the 4x parameterized recipient cross-join fragment below r20 after=477.
    expect(count).toBe(4);
    expect(count).toBeLessThan(481);
  });
});
