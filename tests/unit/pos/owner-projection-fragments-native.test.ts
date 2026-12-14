import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));

import { platformOwnerProjectionSources } from '../../../modules/pos/server/src/adapters/platform-owner-projection-sources';
import { posFinanceRecordSourceReadLocks } from '../../../modules/pos/server/src/adapters/finance-record-sources';

const root = resolve(__dirname, '../../..');
const srcRoot = resolve(root, 'modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

// Fam8 (retire.pos.next-read-family-8): the package-settlement (G1),
// finance-record (G2/G3), finance-bank-cash (G4) and denied-sentinel (G6)
// contract entries are retired with their consumers; the finance-record
// bytes now live in the Finance zero-bind kinds, the bank-cash bytes in
// the Finance Rust renders, and the denied shape carries empty sql. The
// platform settings entry remains a sync contract read until its async
// owner-kind cutover (G5) is stamped.
const PLATFORM_KEY = 'platformPosSettings';
const PLATFORM_SQL = 'SELECT "company_id","currency" FROM pos_settings';
const PLATFORM_LEN = 48;
const PLATFORM_SHA = '5ec8c0b4562d7ee7f54da50308003c38edd421bf4f59fc999ce0548ea4994fab';
const ADDON_KEYS = [
  'addonRestaurantSalesSource', 'addonRestaurantPaymentsSource', 'addonRestaurantFulfillmentsSource',
  'addonRestaurantReservationsSource', 'addonRestaurantStockMovesSource',
  'addonRestaurantRequiredPostingsSource', 'addonRestaurantPostingsSource',
  'addonHotelSalesSource', 'addonHotelPaymentsSource', 'addonHotelFulfillmentsSource',
  'addonHotelReservationsSource', 'addonHotelStockMovesSource',
  'addonHotelRequiredPostingsSource', 'addonHotelPostingsSource',
];
const ADDON_FNS = [
  'addon_restaurant_sales_source', 'addon_restaurant_payments_source',
  'addon_restaurant_fulfillments_source', 'addon_restaurant_reservations_source',
  'addon_restaurant_stock_moves_source', 'addon_restaurant_required_postings_source',
  'addon_restaurant_postings_source', 'addon_hotel_sales_source', 'addon_hotel_payments_source',
  'addon_hotel_fulfillments_source', 'addon_hotel_reservations_source',
  'addon_hotel_stock_moves_source', 'addon_hotel_required_postings_source',
  'addon_hotel_postings_source',
];
const RETIRED_FNS = [
  'package_settlement_postings', 'package_settlement_payments', 'package_settlement_settings',
  'package_settlement_reservations', 'finance_record_invoice', 'finance_record_journal',
  'finance_record_payment_head', 'finance_record_payment_source',
  'finance_bank_pos_cash_available', 'record_source_ids_denied',
];

describe('POS owner-projection fragments native contract (OCW925)', () => {
  test('the live TS exports render byte-identically from the contract', () => {
    expect(platformOwnerProjectionSources.pos_settings).toBe(PLATFORM_SQL);
    expect(PLATFORM_SQL).toHaveLength(PLATFORM_LEN);
    expect(sha(PLATFORM_SQL)).toBe(PLATFORM_SHA);
    expect(PLATFORM_SQL).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory/);
    // G1/G2: the retired fragment exports are gone from the TS ports; the
    // finance-record lease helper stays.
    expect(read('package-obligations.ts')).not.toContain('posPackageSettlementSources');
    expect(read('finance-record-sources.ts')).not.toContain('posFinanceRecordSources');
    expect(typeof posFinanceRecordSourceReadLocks).toBe('function');
  });

  test('the JSON contract and Rust port carry the exact remaining bytes', () => {
    const contract = JSON.parse(read('owner-projection-fragments.json')) as Record<string, string>;
    expect(Object.keys(contract)).toEqual([PLATFORM_KEY, ...ADDON_KEYS]);
    expect(contract[PLATFORM_KEY]).toBe(PLATFORM_SQL);
    const rust = read('owner_projection_fragments.rs');
    expect(rust).toContain('include_str!("owner-projection-fragments.json")');
    for (const fn of ['platform_pos_settings', ...ADDON_FNS])
      expect(rust).toContain(`pub fn ${fn}()`);
    for (const fn of RETIRED_FNS) expect(rust).not.toContain(`pub fn ${fn}()`);
    const port = readFileSync(resolve(srcRoot, 'public/owner_projection_fragments.rs'), 'utf8');
    expect(port).toContain('pub use crate::adapters::owner_projection_fragments::');
    expect(port).toContain('platform_pos_settings');
    for (const fn of RETIRED_FNS) expect(port).not.toContain(fn);
    expect(read('mod.rs')).toContain('pub(crate) mod owner_projection_fragments;');
    expect(readFileSync(resolve(srcRoot, 'public/mod.rs'), 'utf8')).toContain('pub mod owner_projection_fragments;');
  });

  test('no statement token remains in the converted TS adapters', () => {
    for (const file of [
      'package-obligations.ts', 'platform-owner-projection-sources.ts',
      'finance-record-sources.ts',
      'addon-package-obligations.ts', 'records-source-facts.ts',
    ]) {
      expect(read(file)).not.toMatch(/SELECT /);
    }
    for (const file of [
      'platform-owner-projection-sources.ts', 'addon-package-obligations.ts',
    ]) {
      expect(read(file)).toContain('owner-projection-fragments.json');
    }
    // G1/G2/G6: these three adapters no longer read the contract.
    expect(read('package-obligations.ts')).not.toContain('owner-projection-fragments.json');
    expect(read('records-source-facts.ts')).not.toContain('owner-projection-fragments.json');
    expect(read('finance-record-sources.ts')).not.toContain('owner-projection-fragments.json');
    expect(read('records-source-facts.ts')).toContain('sql: ""');
    expect(read('finance-record-sources.ts')).toContain('nativePosLock("pos_lock_finance_record_sources",database)');
  });

  test('the zero-production-caller fragments are deleted', () => {
    for (const rel of [
      'adapters/finance-snapshot-sources.ts',
      'public/finance-snapshot-sources.ts',
      'adapters/commerce-final-owner-projection-sources.ts',
      'public/commerce-final-owner-projection-sources.ts',
      // retire.pos.next-read-family-3: the r45 head renderer had zero
      // production callers after r48 moved the payment source into the
      // contract; its bytes now live in the Finance zero-bind kind (G2/G3).
      'adapters/read-tail-r45-finance-record-payment-head-sql.ts',
      // Fam8 G4: the bank-cash fragment had no production reader; its
      // bytes already live in the Finance Rust bank-cash renders.
      'adapters/finance-bank-cash-source.ts',
      'public/finance-bank-cash-source.ts',
    ]) expect(existsSync(resolve(srcRoot, rel))).toBe(false);
    const pkg = JSON.parse(readFileSync(resolve(root, 'modules/pos/server/package.json'), 'utf8')) as {
      exports: Record<string, string>;
    };
    expect(Object.values(pkg.exports)).not.toContain('./src/adapters/finance-bank-cash-source.ts');
    expect(Object.values(pkg.exports)).not.toContain('./src/public/finance-bank-cash-source.ts');
  });

  test('retirement:ts-statements drops 60 -> 2 (doc comments retained)', () => {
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
    expect(total).toBeLessThan(60);
    // Retained remainder is exactly two doc comments; the denied shape
    // carries empty sql beside denied:true and the addon projection now
    // lives in the JSON contract.
    expect((read('addon-package-obligations.ts').match(/SELECT /g) ?? []).length).toBe(0);
  });
});
