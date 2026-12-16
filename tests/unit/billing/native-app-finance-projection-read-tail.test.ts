import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));

// The retired TS finance-projection wrapper is gone (pass-2 census: no prod
// importer). The projection SQL is owner-authored in the billing crate; pin
// the Rust kind/arm here and assert the TS files stay absent.
const ownerBind = vi.hoisted(() => vi.fn(async (_db: unknown, _kind: string, _values: unknown[]) => ({
  first: vi.fn(async () => ({ status: 'active' })),
})));
vi.mock('../../../modules/billing/server/src/adapters/native-billing-owner-write', () => ({
  nativeBillingOwnerQuery: vi.fn(async () => ({ rows: [] } as never)),
  nativeBillingOwnerBind: ownerBind,
}));
const { betaManagementFacts } = await import('@erpx/billing-server/adapters/beta-management-facts');

const FINANCE_SQL =
  'SELECT invoice_satang,receivable_satang,received_satang,reversed_satang,credited_satang,stripe_status,synced_at FROM billing_test_finance_projection WHERE billing_invoice_id=$1 AND customer_holding_id=$2';

describe('Billing owner-local finance projection read tail', () => {
  it('owns the app_finance_projection kind and SQL in the billing crate', async () => {
    const domain = await readFile(
      new URL('../../../modules/billing/server/src/domain/billing_owner_write.rs', import.meta.url),
      'utf8',
    );
    const adapter = await readFile(
      new URL('../../../modules/billing/server/src/adapters/billing_owner_write.rs', import.meta.url),
      'utf8',
    );
    expect(domain).toContain('pub const APP_FINANCE_PROJECTION: &str = "app_finance_projection";');
    expect(adapter).toContain(`APP_FINANCE_PROJECTION => r####"${FINANCE_SQL}"####,`);
    expect(FINANCE_SQL.match(/\$\d/g)).toEqual(['$1', '$2']);
  });

  it('keeps the retired TS wrapper files absent from adapters and public', async () => {
    const adapters = await readdir(new URL('../../../modules/billing/server/src/adapters/', import.meta.url));
    const publics = await readdir(new URL('../../../modules/billing/server/src/public/', import.meta.url));
    expect(adapters).not.toContain('app-finance-projection-source.ts');
    expect(publics).not.toContain('app-finance-projection-source.ts');
  });
});

describe('Billing beta management facts read tail', () => {
  it('reads beta billing status by typed kind with only the holding bind and no local SQL', async () => {
    ownerBind.mockReset();
    const prepare = vi.fn();
    const db = { prepare } as never;

    await expect(betaManagementFacts(db).billing('h001')).resolves.toEqual({ status: 'active' });

    expect(ownerBind).toHaveBeenCalledWith(db, 'beta_management_billing_status', ['h001']);
    expect(prepare).not.toHaveBeenCalled();
  });
});
