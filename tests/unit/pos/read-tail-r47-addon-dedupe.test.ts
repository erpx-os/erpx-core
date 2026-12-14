import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));

import { posAddonPackageSettlementSources } from '../../../modules/pos/server/src/adapters/addon-package-obligations';
import { pmsPackageSettlementSources } from '../../../modules/pms/server/src/public/package-obligations';

const root = resolve(__dirname, '../../..');
const srcRoot = resolve(root, 'modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');
const occurrences = (text: string, needle: string) => text.split(needle).length - 1;

// Byte-identity oracles captured from the rendered output of the former
// TypeScript composition in `addon-package-obligations.ts` at HEAD
// ae7631833b (BEFORE=39 TS SELECT tokens, 36 of them in the addon adapter).
// The composition/authoring moved to the Rust-owned
// `owner-projection-fragments.json` contract; the Rust registry
// (`obligation_reads::settlement_sources`) is pinned against the same bytes
// in `owner_projection_fragments.rs`. Oracles are hash/length only here,
// never live query sources.
const ORACLES: Record<string, Record<string, [number, string]>> = {
  'pos-restaurant': {
    sales: [469, 'e95aa2f7d072995ba8eaf1cd97b90683df03451732309e2b24e3e24215976b61'],
    payments: [571, 'ba6dddc6ba5c7e9c3c346b83937aca61c79e0af1de78cc06ab69f1d3fd4fc974'],
    fulfillments: [615, '77be8a0b23f2aa67e5c11e2109a830071da936fae6bd41de8cc0b52074d5a0e3'],
    reservations: [778, 'fe47ca65748896dd862d7853daf3f72f4be572bc2182741dc4e5a437f3ae8bf5'],
    stockMoves: [726, '3ce3e1dd5b80dca73d9ebc481f44b6c44b349383c1c239d7d68c3641f4d4137e'],
    requiredPostings: [5165, 'bce9940a6a87aebaedd05ee31dc8f38100a33aa6545cb2ed7062bfb461c83586'],
    postings: [8382, 'f0e1dbc15fb1490a85dc7a02703722ce79e0e34087aaedd095e8f04329542487'],
  },
  'pos-hotel-charge': {
    sales: [736, '48bdb47d20391079e6e4784cf0c9aaf615c918b2eeed445c14d06473c2dfd51a'],
    payments: [838, '9861069b9a51a2ef36b4367334375203ecd91672644a0b16f6f2a5c254652440'],
    fulfillments: [882, '0779f717f44b457803c27ae5170bc35098e2d0c73ce7b2abde0cfe5d7db1af09'],
    reservations: [1045, '7c29e95dcf015cc9d1472b8b497508edc89015deda428bd98821213539564bb8'],
    stockMoves: [993, '5981bf61fe3a087f2a388a09e458e60e9529a2c504ffaa61bf5a5176394a2749'],
    requiredPostings: [7301, 'c2c7379f94c1e9abae369d16dac3fa902cd7a2692d935bd04f1bd2d5e0cd0889'],
    postings: [12120, '78d6cf6579c8387f95db94a7eb52526ef8c49b6487d6ca9b9b21a4cb7e40281d'],
  },
};
const CONTRACT_KEYS: Record<string, Record<string, string>> = {
  'pos-restaurant': {
    sales: 'addonRestaurantSalesSource', payments: 'addonRestaurantPaymentsSource',
    fulfillments: 'addonRestaurantFulfillmentsSource', reservations: 'addonRestaurantReservationsSource',
    stockMoves: 'addonRestaurantStockMovesSource', requiredPostings: 'addonRestaurantRequiredPostingsSource',
    postings: 'addonRestaurantPostingsSource',
  },
  'pos-hotel-charge': {
    sales: 'addonHotelSalesSource', payments: 'addonHotelPaymentsSource',
    fulfillments: 'addonHotelFulfillmentsSource', reservations: 'addonHotelReservationsSource',
    stockMoves: 'addonHotelStockMovesSource', requiredPostings: 'addonHotelRequiredPostingsSource',
    postings: 'addonHotelPostingsSource',
  },
};

describe('POS read-tail r47 addon settlement sources native contract', () => {
  test('hotel TS export renders byte-identically; restaurant bytes stay pinned in the held contract', () => {
    const contract = JSON.parse(read('owner-projection-fragments.json')) as Record<string, string>;
    const hotel = ORACLES['pos-hotel-charge']!;
    const sources = posAddonPackageSettlementSources('pos-hotel-charge');
    expect(Object.keys(sources)).toEqual(Object.keys(hotel));
    for (const [field, [len, hash]] of Object.entries(hotel)) {
      const sql = sources[field as keyof typeof sources];
      expect(sql).toHaveLength(len);
      expect(sha(sql)).toBe(hash);
      expect(sql).toBe(contract[CONTRACT_KEYS['pos-hotel-charge']![field]!]);
      expect(sql.startsWith('SELECT ')).toBe(true);
      expect(sql.match(/\?/g)?.length ?? 0).toBe(0);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory/);
    }
    // Fam9 TS subset: the restaurant branch is deleted from the adapter, so
    // the package fails closed. Its contract bytes remain pinned here until
    // the held contract deletion (JSON keys + Rust fields) lands.
    expect(() => posAddonPackageSettlementSources('pos-restaurant'))
      .toThrowError(new Error('POS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED'));
    for (const [field, [len, hash]] of Object.entries(ORACLES['pos-restaurant']!)) {
      const sql = contract[CONTRACT_KEYS['pos-restaurant']![field]!];
      expect(sql).toHaveLength(len);
      expect(sha(sql)).toBe(hash);
      expect(sql.startsWith('SELECT ')).toBe(true);
      expect(sql).not.toContain(pmsPackageSettlementSources.roomCharges);
      expect(sql).not.toContain('pms_properties');
      expect(sql).not.toContain('pms_sources');
    }
  });

  test('hotel sources inline the live PMS fragments', () => {
    const hotel = posAddonPackageSettlementSources('pos-hotel-charge');
    for (const sql of Object.values(hotel)) {
      expect(occurrences(sql, `(${pmsPackageSettlementSources.roomCharges})`)).toBeGreaterThanOrEqual(1);
      expect(occurrences(sql, `(${pmsPackageSettlementSources.properties})`)).toBeGreaterThanOrEqual(1);
    }
  });

  test('unregistered packages fail closed with the retired scope error', () => {
    for (const bad of ['', 'pos', 'pms', 'pos-restaurant', 'pos-restaurant ', "pos-restaurant'; DROP TABLE pos_sales; --"]) {
      expect(() => posAddonPackageSettlementSources(bad))
        .toThrowError(new Error('POS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED'));
    }
  });

  test('the TS adapter carries no statement token and reads the Rust-owned contract', () => {
    const adapter = read('addon-package-obligations.ts');
    expect(adapter).not.toMatch(/SELECT /);
    expect(adapter).toContain('owner-projection-fragments.json');
    expect(adapter).not.toContain('pmsPackageSettlementSources');
    expect(adapter).toContain('POS_ADDON_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
    // The native facts bridges and source assertions stay in place.
    expect(adapter).toContain('nativePosAddonObligationsStatement');
    expect(adapter).toContain('assertPosAddonPackageObligationSources');
    expect(adapter).toContain('assertPmsPackageObligationSources');
    const rust = read('owner_projection_fragments.rs');
    expect(rust).toContain('addon_settlement_contract_matches_the_rust_registry_byte_identically');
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
