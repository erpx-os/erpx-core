import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const src = (name: string) => readFile(new URL(`../../../modules/billing/server/src/adapters/${name}`, import.meta.url), 'utf8');

const GROUPS = [
  [
    'billing_rd_target_rollout_eligible',
    'BILLING_RD_TARGET_ROLLOUT_ELIGIBLE',
    `SELECT 1 FROM billing_target_sandbox_holdings WHERE holding_id=$1
     UNION ALL SELECT 1 FROM billing_target_rollout_approvals
     WHERE holding_id=$1 AND effective_month<=$2 LIMIT 1`,
  ],
  [
    'billing_rd_legacy_enrollment_overlap',
    'BILLING_RD_LEGACY_ENROLLMENT_OVERLAP',
    `SELECT 1 FROM billing_enrollments WHERE holding_id=$1 AND plan_id<>'platform_usage'
     AND started_at<$3 AND COALESCE(ended_at,effective_at,9223372036854775807)>$2`,
  ],
  [
    'billing_rd_month_invoice_exists',
    'BILLING_RD_MONTH_INVOICE_EXISTS',
    `SELECT 1 FROM billing_invoices i JOIN billing_periods p ON p.id=i.period_id
     WHERE i.holding_id=$1 AND p.month=$2 AND i.status<>'void'`,
  ],
] as const;

describe('billing read-tail r16 guard retirement', () => {
  it('retires the TypeScript guard SQL text file', async () => {
    await expect(src('billing-read-tail-r16-sql.ts')).rejects.toThrow();
  });

  it('routes the target guard reads through the existing owner-authored kinds', async () => {
    const target = await src('billing-target.ts');
    expect(target).not.toContain("'./billing-read-tail-r16-sql'");
    for (const [kind] of GROUPS) {
      expect(target.split(`'${kind}'`).length - 1).toBe(1);
    }
    const billing = await src('billing.ts');
    for (const [kind] of GROUPS) {
      expect(billing.split(`'${kind}'`).length - 1).toBe(1);
    }
  });

  it('keeps each guard byte-identical in the owner crate', async () => {
    const rust = await src('billing_owner_write.rs');
    const domain = await readFile(new URL('../../../modules/billing/server/src/domain/billing_owner_write.rs', import.meta.url), 'utf8');
    for (const [kind, constant, sql] of GROUPS) {
      expect(rust).toContain(`${constant} => r####"${sql}"####`);
      expect(domain).toContain(`pub const ${constant}: &str = "${kind}"`);
    }
  });
});
