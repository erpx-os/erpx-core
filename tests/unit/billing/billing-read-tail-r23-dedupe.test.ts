import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const src = (name: string) => readFile(new URL(`../../../modules/billing/server/src/adapters/${name}`, import.meta.url), 'utf8');

/** Byte-identical originals of the two pending stripe_inbox drain reads, now
 * authored only by the Billing owner crate. */
const MATCHED = `SELECT * FROM stripe_inbox WHERE state='pending' AND next_at<=$1 AND payload_json::jsonb #>> '{data,object,customer}'=(SELECT customer_id FROM billing_accounts WHERE holding_id=$2) ORDER BY created_at,id LIMIT 50`;
const LEGACY = `SELECT * FROM stripe_inbox WHERE state='pending' AND next_at<=$1 AND NOT EXISTS(SELECT 1 FROM billing_accounts a WHERE a.customer_id=stripe_inbox.payload_json::jsonb #>> '{data,object,customer}') LIMIT 20`;

describe('billing read-tail r23 pending-inbox retirement', () => {
  it('retires the TypeScript pending-inbox SQL text file', async () => {
    await expect(src('billing-read-tail-r23-sql.ts')).rejects.toThrow();
  });

  it('routes both pending-inbox reads through owner-authored native kinds', async () => {
    const jobs = await src('billing-jobs.ts');
    expect(jobs.split("'billing_rd_pending_events'").length - 1).toBe(1);
    expect(jobs.split("'billing_rd_legacy_events'").length - 1).toBe(1);
    expect(jobs).not.toContain('billingPendingInboxSql');
    expect(jobs).not.toContain("SELECT * FROM stripe_inbox WHERE state='pending'");
    expect(jobs).not.toContain("from './billing-read-tail-r23-sql'");
  });

  it('keeps each pending-inbox statement byte-identical in the owner crate', async () => {
    const rust = await src('billing_owner_write.rs');
    const domain = await readFile(new URL('../../../modules/billing/server/src/domain/billing_owner_write.rs', import.meta.url), 'utf8');
    for (const [kind, constant, sql] of [
      ['billing_rd_pending_events', 'BILLING_RD_PENDING_EVENTS', MATCHED],
      ['billing_rd_legacy_events', 'BILLING_RD_LEGACY_EVENTS', LEGACY],
    ]) {
      expect(rust).toContain(`${constant} => r####"${sql}"####`);
      expect(domain).toContain(`pub const ${constant}: &str = "${kind}"`);
    }
  });
});
