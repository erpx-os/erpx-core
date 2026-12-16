import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import { crmHotelReservationSourceSql } from '../../../modules/pms/server/src/adapters/pms-read-tail-r31-sql';
import contract from '../../../modules/pms/server/src/adapters/read-tail-fragments.json';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const SHARED = 'adapters/pms-read-tail-r31-sql.ts';
const REPO = 'adapters/pms/read-repository.ts';
const CRM_PURCHASE = 'adapters/crm-purchase-sources.ts';

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r31 closed-family dedupe', () => {
  it('declares each shared fragment exactly once', async () => {
    const shared = await src(SHARED);
    for (const name of ['pmsFinanceSnapshotWrapperSql', 'pmsSetupExistsSql', 'PMS_RECORD_POINT_PREFIX_SQL']) {
      expect(shared.split(name).length - 1).toBe(0);
    }
    expect(shared.split('crmHotelReservationSourceSql').length - 1).toBe(1);
    expect(shared).toContain('read-tail-fragments.json');
    expect(shared).not.toContain('SELECT reservation.id');
    expect(crmHotelReservationSourceSql(true)).toBe(contract.crmHotelReservationWithState);
    expect(crmHotelReservationSourceSql(false)).toBe(contract.crmHotelReservationWithoutState);
    expect(await src('adapters/native_read_sql.rs')).toContain('SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND ');
  });

  it('generates byte-identical SQL for every closed variant', () => {
    const crmPrefix = "SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id";
    expect(crmHotelReservationSourceSql(true)).toBe(`${crmPrefix},reservation.data_json::jsonb->>'state' state FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id`);
    expect(crmHotelReservationSourceSql(false)).toBe(`${crmPrefix} FROM pms_records reservation JOIN pms_properties property ON property.id=reservation.property_id`);
  });

  it('retires the finance snapshot wrapper call site with its consumer', async () => {
    const names = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(names).not.toContain('finance-owned-snapshot-sources.ts');
  });

  it('routes setup/eligibility probes and point projections through shared SQL', async () => {
    const text = await src(REPO);
    // Setup/stay readiness is now owned by native lane 20; the TS repository
    // keeps only a strict transport call and no fragment SQL.
    expect(text.split('pmsSetupExistsSql').length - 1).toBe(0);
    expect(text).toContain('propertyReadinessFacts');
    expect(text.split('PMS_RECORD_POINT_PREFIX_SQL').length - 1).toBe(0)
    expect(text).toContain("'pms_rd_record_detail'");
    expect(text).not.toContain("EXISTS(SELECT 1 FROM pms_records WHERE property_id=? AND kind='room_type')");
    expect(text).not.toContain("EXISTS(SELECT 1 FROM pms_records WHERE property_id=? AND kind='stay')");
    expect(text).not.toContain('SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND');
  });

  it('routes the CRM reservation source through the shared projection', async () => {
    const names = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(names).not.toContain('crm-analytics-sources.ts');
    const purchase = await src(CRM_PURCHASE);
    expect(purchase.split('crmHotelReservationSourceSql').length - 1).toBe(2); // import + use
    expect(purchase).not.toContain("SELECT reservation.id,property.company_id,property.branch_id,property.id property_id,reservation.data_json::jsonb->>'guestId' guest_id FROM");
  });

  it('keeps the fragment read-only, leaves locks in the Rust registry and does not re-dedupe surviving r18-r22 and r24-r30 helpers', async () => {
    expect(await src(SHARED)).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id'");
    expect(stripe).not.toContain('FOR UPDATE');
    const rollout = await src('adapters/feature-availability.ts');
    expect(rollout).toContain("nativePmsLockStatement('pms_lock_feature_rollout'");
    expect(rollout).not.toContain('FOR SHARE');
    const boundary = await src('adapters/property-purchase-boundary.ts');
    expect(boundary).toContain("nativePmsLockFirst<{ company_id: string; branch_id: string }>('pms_lock_property_key_share'");
    expect(boundary).not.toContain('FOR KEY SHARE');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE');
    expect(registry).toContain('SELECT module_id FROM company_feature_rollouts WHERE company_id=? AND module_id=? FOR SHARE');
    expect(registry).toContain('SELECT company_id,branch_id FROM pms_properties WHERE id=? FOR KEY SHARE');
    expect(registry).toContain('SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id IN (SELECT jsonb_array_elements_text(?::jsonb))'); // retired r26 chosen-records fragment
    const prior = [
      ['adapters/pms-read-tail-r20-sql.ts', 'PMS_PROPERTIES_PROJECTION_SQL'],
      ['adapters/pms-read-tail-r27-sql.ts', 'PMS_PURCHASE_CLOCK_CTE_SQL'],
      ['adapters/pms-read-tail-r29-sql.ts', 'PMS_POSTINGS_PROJECTION_SQL'],
    ];
    for (const [file, constant] of prior) expect((await src(file)).split(constant).length - 1).toBe(1);
    expect((await src('adapters/native-pms-read.ts')).split('PMS_RD_WRITE_CONTEXT').length - 1).toBe(0);
    expect((await src('adapters/pms-read-tail-r22-sql.ts')).split('PMS_STRIPE_REFUND_COLUMNS_SQL').length - 1).toBe(0);
    const finance = await src('adapters/finance-record-sources.ts');
    expect(finance).toContain("nativePmsLockStatement('pms_lock_finance_record_sources',[],database)");
    expect(finance).not.toContain('PMS_LOCK_FINANCE_RECORD_SOURCES');
    expect(finance).not.toContain('LOCK TABLE');
    expect((await src('adapters/finance-record-sources.ts')).split('pmsPaymentIdentityUnionSql').length - 1).toBe(2); // decl + 1 use
  });

  it('lowers the pms owner SELECT KPI strictly below the r30 after=358 baseline', async () => {
    let spaced = 0, bare = 0, word = 0, ins = 0, upd = 0, del = 0, cmd = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
      word += text.match(/\bSELECT\b/g)?.length ?? 0;
      ins += text.match(/\bINSERT\b/g)?.length ?? 0;
      upd += text.match(/\bUPDATE\b/g)?.length ?? 0;
      del += text.match(/\bDELETE\b/g)?.length ?? 0;
      cmd += text.split('executeCommand').length - 1;
    }
    expect(spaced).toBe(0);
    expect(bare).toBe(0);
    expect(word).toBe(0);
    expect(ins).toBe(0);
    expect(upd).toBe(0);
    expect(del).toBe(0);
    expect(cmd).toBe(0);
    expect(spaced).toBeLessThan(358);
    expect(bare).toBeLessThan(360);
  });
});
