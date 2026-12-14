import { existsSync } from 'node:fs';
import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const SHARED = 'adapters/pms-read-tail-r23-sql.ts';

const SCOPE_SELECT = 'SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q';
const CALL_SITE = 'adapters/pms.ts';

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r23 byte-identical scope-read fragment retirement', () => {
  it('removes the shared fragment file and its scoped-records symbol/literal', async () => {
    expect(existsSync(new URL(SHARED, dir))).toBe(false);
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      expect(text.split(SCOPE_SELECT).length - 1, file).toBe(0);
      expect(text.split('PMS_SCOPED_RECORDS_SQL').length - 1, file).toBe(0);
    }
  });

  it('keeps the retired fragment out of the TypeScript readers', async () => {
    const text = await src(CALL_SITE);
    expect(text.split('PMS_SCOPED_RECORDS_SQL').length - 1).toBe(0); // r28 native port removed all 34 uses and the import
    expect(text).not.toContain(SCOPE_SELECT);
  });

  it('keeps locks in the Rust registry and does not re-dedupe r17-r22', async () => {
    expect(SCOPE_SELECT).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    const pms = await src(CALL_SITE);
    expect(pms).toContain("nativePmsLockFirst<PropertyRow>('pms_lock_property_command'");
    expect(pms).not.toContain('FOR UPDATE OF p');
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id'");
    expect(stripe).not.toContain('FOR UPDATE');
    const rollout = await src('adapters/feature-availability.ts');
    expect(rollout).toContain("nativePmsLockStatement('pms_lock_feature_rollout'");
    expect(rollout).not.toContain('FOR SHARE');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('FOR UPDATE OF p');
    expect(registry).toContain('SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE');
    expect(registry).toContain('SELECT module_id FROM company_feature_rollouts WHERE company_id=? AND module_id=? FOR SHARE');
    const prior = [
      ['adapters/pms-read-tail-r20-sql.ts', 'PMS_PROPERTIES_PROJECTION_SQL'],
    ];
    for (const [file, constant] of prior) {
      expect((await src(file)).split(constant).length - 1).toBe(1);
    }
    expect((await src('adapters/native-pms-read.ts')).split('PMS_RD_WRITE_CONTEXT').length - 1).toBe(0);
    expect((await src('adapters/pms-read-tail-r22-sql.ts')).split('PMS_STRIPE_REFUND_COLUMNS_SQL').length - 1).toBe(0);
  });

  it('lowers the pms owner SELECT KPI strictly below the r22 after=468 baseline', async () => {
    let count = 0;
    for (const file of await tsFiles(dir)) count += (await readFile(file, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(17);
    expect(count).toBeLessThan(468);
  });
});
