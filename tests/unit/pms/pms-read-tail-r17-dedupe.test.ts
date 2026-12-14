import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const GUARD = "SELECT set_config('erpx.pms_write','on',true)";
const BRIDGE = 'adapters/native-pms-read.ts';
const REGISTRY = 'adapters/native_read_sql.rs';
const CALL_SITES = [
  'adapters/pms-stripe.ts',
  'adapters/pms-booking.ts',
  'adapters/pms/import.ts',
  'adapters/pms-booking-changes.ts',
  'adapters/pms.ts',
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

describe('pms read-tail r17 byte-identical guard dedupe', () => {
  it('retires the shared write-context kind with the literal preserved in the Rust registry', async () => {
    expect((await src(BRIDGE)).split('PMS_RD_WRITE_CONTEXT').length - 1).toBe(0);
    expect(await src(REGISTRY)).toContain(GUARD);
  });

  it('routes every call site through the shared fragment with byte-identical SQL', async () => {
    let usages = 0;
    for (const name of CALL_SITES) {
      const text = await src(name);
      usages += text.split('PMS_RD_WRITE_CONTEXT').length - 1 + text.split("'pms_rd_write_context'").length - 1;
      expect(text).not.toContain(GUARD);
    }
    // 6 literal call sites; the kind name is retired from the bridge and the literal lives in REGISTRY
    expect(usages).toBe(6);
  });

  it('keeps the fragment read-only and leaves advisory/FOR UPDATE reads in the Rust lock registry', async () => {
    expect(GUARD).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    const pms = await src('adapters/pms.ts');
    expect(pms).toContain("nativePmsLockFirst<PropertyRow>('pms_lock_property_command'");
    expect(pms).not.toContain('command_context');
    expect(pms).not.toContain('FOR UPDATE OF p');
    expect(await src(REGISTRY)).toContain('FOR UPDATE OF p');
  });

  it('lowers the pms owner SELECT KPI strictly below the r16 after=501 baseline', async () => {
    let count = 0;
    for (const file of await tsFiles(dir)) count += (await readFile(file, 'utf8')).split('SELECT').length - 1;
    // r18 deduped the 4x booking-payment point read below the r17 after=492 baseline;
    // r19 deduped the two 4x import-batches/postings projection fragments below r18 after=489;
    // r20 deduped the 3x pms_properties and 3x pms_records projections below r19 after=481.
    // r21 deduped the 4x parameterized recipient cross-join fragment below r20 after=477.
    expect(count).toBe(10);
    expect(count).toBeLessThan(501);
  });
});
