import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import { PMS_RECIPIENT_FROM_SQL } from '../../../modules/pms/server/src/adapters/pms-read-tail-r22-sql';
import { pmsSourcesSql } from '../../../modules/pms/server/src/adapters/pms/source-query';
import contract from '../../../modules/pms/server/src/adapters/read-tail-fragments.json';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const SHARED = 'adapters/pms-read-tail-r22-sql.ts';

const STRIPE_REFUND = 'SELECT id,property_id,guest_account_id,amount_minor,refund_amount_minor,refund_state,last_error,refund_reason,payer_email FROM pms_stripe_payments';
const ROLLOUT_ENABLED = 'SELECT module_id FROM company_feature_rollouts f WHERE company_id=?';
const ROLLOUT_ACTIVE = 'SELECT 1 FROM company_feature_rollouts f WHERE company_id=? AND module_id=? AND';
const RECIPIENT_FROM = 'FROM (SELECT ?::text user_id) recipient CROSS JOIN (${pmsSourcesSql}) pr';
const RECIPIENT_HEAD = 'FROM (SELECT ?::text user_id) recipient CROSS JOIN (';

const STRIPE_CALL_SITES = ['adapters/pms-stripe.ts', 'adapters/pms.ts', 'adapters/pms/record-details.ts'];
const ENABLED_CALL_SITES = ['adapters/feature-availability.ts', 'adapters/hospitality-rollout.ts'];

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r22 byte-identical fragment dedupe', () => {
  it('reads the shared SQL head from the contract exactly once', async () => {
    const shared = await src(SHARED);
    expect(shared).toContain('read-tail-fragments.json');
    expect(shared).toContain('pmsRecipientFromHead');
    expect(shared).not.toContain(RECIPIENT_FROM);
    expect(contract.pmsRecipientFromHead).toBe(RECIPIENT_HEAD);
    expect(PMS_RECIPIENT_FROM_SQL).toBe(`FROM (SELECT ?::text user_id) recipient CROSS JOIN (${pmsSourcesSql}) pr`);
    expect(shared).not.toContain(STRIPE_REFUND);
    expect(shared).not.toContain('PMS_STRIPE_REFUND_COLUMNS_SQL');
    expect(shared).not.toContain(ROLLOUT_ENABLED);
    expect(shared).not.toContain(ROLLOUT_ACTIVE);
  });

  it('retires every stripe-refund column reader to the native read kinds', async () => {
    for (const name of STRIPE_CALL_SITES) {
      const text = await src(name);
      expect(text.split('PMS_STRIPE_REFUND_COLUMNS_SQL').length - 1).toBe(0);
      expect(text).not.toContain(STRIPE_REFUND);
    }
    expect(await src(STRIPE_CALL_SITES[0])).toContain("'pms_rd_stripe_refunds'");
    const details = await src(STRIPE_CALL_SITES[2]);
    expect(details).toContain("'pms_rd_refund_detail_booking'");
    expect(details).toContain("'pms_rd_refund_detail_counter'");
    expect((await src('adapters/native_read_sql.rs')).split(STRIPE_REFUND).length - 1).toBe(3);
  });

  it('routes every rollout reader through native kinds with no inline literal', async () => {
    for (const name of ENABLED_CALL_SITES) {
      const text = await src(name);
      expect(text).not.toContain(ROLLOUT_ENABLED);
      expect(text).not.toContain(ROLLOUT_ACTIVE);
    }
    expect(await src(ENABLED_CALL_SITES[0])).toContain("'pms_rd_rollout_enabled'");
    expect(await src(ENABLED_CALL_SITES[0])).toContain("'pms_rd_rollout_active'");
    expect(await src(ENABLED_CALL_SITES[1])).toContain('PMS_RD_ROLLOUT_ENABLED');
    expect(await src(ENABLED_CALL_SITES[1])).toContain('PMS_RD_ROLLOUT_ACTIVE');
    // The feature guard's rollout condition moved to the Rust dynamic
    // planner (built/eng kinds); neither rollout reader renders it in TS.
    expect(await src(ENABLED_CALL_SITES[0])).not.toContain('PMS_ROLLOUT_ACTIVE_SQL');
    expect(await src(ENABLED_CALL_SITES[0])).toContain("'pms_guard_feature_rollout_built'");
    expect(await src(ENABLED_CALL_SITES[0])).toContain("'pms_guard_feature_rollout_eng'");
    expect(await src(ENABLED_CALL_SITES[0])).toContain("'pms_guard_feature_isolated_eng'");
    expect(await src(ENABLED_CALL_SITES[1])).not.toContain('PMS_ROLLOUT_ACTIVE_SQL');
  });

  it('routes both source-scoped readers through the shared recipient FROM fragment', async () => {
    const text = await src('adapters/pms/source.ts');
    expect(text.split('PMS_RECIPIENT_FROM_SQL').length - 1).toBe(2); // import + 2 uses
    expect(text).not.toContain(RECIPIENT_FROM);
  });

  it('keeps the fragments read-only, leaves locks in the Rust registry and does not re-dedupe r17-r21', async () => {
    for (const sql of [STRIPE_REFUND, ROLLOUT_ENABLED, ROLLOUT_ACTIVE, RECIPIENT_FROM]) {
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id'");
    expect(stripe).not.toContain('FOR UPDATE');
    const rollout = await src('adapters/feature-availability.ts');
    expect(rollout).toContain("nativePmsLockStatement('pms_lock_feature_rollout'");
    expect(rollout).not.toContain('FOR SHARE');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry.split('CROSS JOIN (SELECT ?::text user_id) recipient').length - 1).toBe(2);
    expect((await tsFiles(dir)).map((file) => file.split('/').pop())).not.toContain('pms-read-tail-r21-sql.ts');
    expect(await src('adapters/collaboration-home-sources.ts')).toContain("nativePmsGuard('pms_guard_collaboration_source'");
    expect(await src('adapters/collaboration-home-sources.ts')).not.toContain('PMS_GUARD_COLLABORATION_SOURCE');
    expect(registry).not.toContain('PMS_RECIPIENT_CROSS_JOIN_SQL');
  });

  it('lowers the pms owner SELECT KPI strictly below the r21 after=474 baseline', async () => {
    let count = 0;
    for (const file of await tsFiles(dir)) count += (await readFile(file, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(17);
    expect(count).toBeLessThan(474);
  });
});
