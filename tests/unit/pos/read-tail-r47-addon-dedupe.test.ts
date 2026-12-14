import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));

import { posAddonPackageSettlementSources } from '../../../modules/pos/server/src/adapters/addon-package-obligations';

const root = resolve(__dirname, '../../..');
const srcRoot = resolve(root, 'modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');

// Fam9 (retire.pos.next-read-family-9): the pos-restaurant settlement
// oracle retired with its contract keys. Fam10
// (retire.pos.next-read-family-10): the pos-hotel-charge oracle retired
// the same way. Both facts reads still run through the native obligation
// kinds; no production caller served either settlement projection.
describe('POS read-tail r47 addon settlement sources native contract', () => {
  test('both addon settlement branches fail closed in the adapter', () => {
    const contract = JSON.parse(read('owner-projection-fragments.json')) as Record<string, string>;
    for (const pkg of ['pos-restaurant', 'pos-hotel-charge']) {
      expect(() => posAddonPackageSettlementSources(pkg))
        .toThrowError(new Error('POS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED'));
    }
    expect(contract).not.toHaveProperty('addonRestaurantSalesSource');
    expect(contract).not.toHaveProperty('addonHotelSalesSource');
    expect(contract).not.toHaveProperty('addonHotelPostingsSource');
  });

  test('unregistered packages fail closed with the retired scope error', () => {
    for (const bad of ['', 'pos', 'pms', 'pos-restaurant', 'pos-hotel-charge', 'pos-restaurant ', "pos-restaurant'; DROP TABLE pos_sales; --"]) {
      expect(() => posAddonPackageSettlementSources(bad))
        .toThrowError(new Error('POS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED'));
    }
  });

  test('the TS adapter carries no statement token and no longer reads the contract', () => {
    const adapter = read('addon-package-obligations.ts');
    expect(adapter).not.toMatch(/SELECT /);
    expect(adapter).not.toContain('owner-projection-fragments.json');
    expect(adapter).not.toContain('pmsPackageSettlementSources');
    expect(adapter).toContain('POS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
    // The native facts bridges and source assertions stay in place.
    expect(adapter).toContain('nativePosAddonObligationsStatement');
    expect(adapter).toContain('assertPosAddonPackageObligationSources');
    expect(adapter).toContain('assertPmsPackageObligationSources');
    const rust = read('owner_projection_fragments.rs');
    expect(rust).toContain('addon_settlement_sources_fail_closed_for_both_packages');
    expect(rust).toContain('obligation_reads::settlement_sources');
    expect(read('obligation_reads.rs')).toContain('pub fn settlement_sources');
  });

  test('protected r30-r46 registries stay mounted', () => {
    const owner = read('owner_writes.rs');
    expect(owner).toContain('assert_eq!(KINDS.len(), 278)');
    expect(owner).toContain('assert_eq!(crate::adapters::sale_child_reads::KINDS.len(), 13)');
    expect(read('native-pos-day-report.ts')).toContain("'pos_day_report_");
    expect(read('native-pos-stripe-reads.ts')).toContain("'pos_stripe_");
    const core = read('pos-core.ts');
    expect(core).toContain('nativePosSaleByIdLockStatement');
    expect((core.match(/FOR UPDATE/g) ?? []).length).toBe(0);
  });

  test('retirement:ts-statements decreased 39 -> 3 (strictly lower than every r30-r46 baseline)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(2);
    expect(total).toBeLessThan(39);
    expect((read('addon-package-obligations.ts').match(/SELECT /g) ?? []).length).toBe(0);
  });
});
