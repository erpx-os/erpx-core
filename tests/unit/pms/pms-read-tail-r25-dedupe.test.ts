import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const FRAGMENTS = [
  { constant: 'PMS_GUEST_ACCOUNT_ID_MEMBER_SQL', sql: "AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM account_ids)", retired: true },
  { constant: 'PMS_GUEST_ACCOUNT_CASHIER_MEMBER_SQL', sql: "WHERE r.property_id=q.property_id AND r.kind='guest_account' AND r.id IN (SELECT id FROM account_ids)", retired: true },
  { constant: 'PMS_RESERVATION_ID_MEMBER_SQL', sql: "AND r.data_json::jsonb->>'reservationId' IN (SELECT id FROM booking_ids)", retired: true },
  { constant: 'PMS_GUEST_STAYS_CHOSEN_MEMBER_SQL', sql: "OR (kind='guest' AND id IN (SELECT data->>'guestId' FROM stays UNION SELECT data->>'guestId' FROM chosen))", retired: false },
];

const PMS = 'adapters/pms.ts';
const REPO = 'adapters/pms/read-repository.ts';

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r25 byte-identical scoped member predicate dedupe', () => {
  it('retires the surviving SQL text to the native related-records kind', async () => {
    const names = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(names).not.toContain('pms-read-tail-r25-sql.ts');
    const registry = await src('adapters/native_read_sql.rs');
    for (const { constant, sql } of FRAGMENTS) {
      expect(registry.split(sql).length - 1, constant).toBeGreaterThan(0);
    }
  });

  it('routes every call site through the shared fragments with no inline literal', async () => {
    const pms = await src(PMS);
    const repo = await src(REPO);
    // import + uses
    expect(pms.split('PMS_GUEST_ACCOUNT_ID_MEMBER_SQL').length - 1).toBe(0); // r28 native port removed all uses and the import
    expect(pms.split('PMS_GUEST_ACCOUNT_CASHIER_MEMBER_SQL').length - 1).toBe(0); // r28 native port removed all uses and the import
    expect(pms.split('PMS_RESERVATION_ID_MEMBER_SQL').length - 1).toBe(0); // r28 native port removed all uses and the import
    expect(repo.split('PMS_GUEST_STAYS_CHOSEN_MEMBER_SQL').length - 1).toBe(0)
    expect(repo).toContain("'pms_rd_operation_related_records'");
    for (const { sql } of FRAGMENTS) {
      expect(pms).not.toContain(sql);
      expect(repo).not.toContain(sql);
    }
  });

  it('keeps the fragments read-only, leaves locks in the Rust registry and does not re-dedupe surviving r18-r22 and r24 helpers', async () => {
    for (const { sql } of FRAGMENTS) {
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    const pms = await src(PMS);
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

  it('lowers the pms owner SELECT KPI strictly below the r24 after=420 baseline', async () => {
    let count = 0;
    for (const file of await tsFiles(dir)) count += (await readFile(file, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(17);
    expect(count).toBeLessThan(420);
  });
});
