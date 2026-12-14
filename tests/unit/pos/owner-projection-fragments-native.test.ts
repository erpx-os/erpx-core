import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));

import { platformOwnerProjectionSources } from '../../../modules/pos/server/src/adapters/platform-owner-projection-sources';
import { posFinanceRecordSources } from '../../../modules/pos/server/src/adapters/finance-record-sources';
import { financeBankPosCashAvailableSql } from '../../../modules/pos/server/src/adapters/finance-bank-cash-source';

const root = resolve(__dirname, '../../..');
const srcRoot = resolve(root, 'modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

// Frozen byte oracles recorded from the retired TypeScript literals at
// HEAD 03e9739821 (60 tokens). Byte-identity oracles only, never live
// query sources; the Rust-owned contract carries these exact strings.
const ORACLES: Array<[string, string, number, string]> = [
  ['packageSettlementPostings', 'SELECT source_key,company_id,journal_id FROM pos_postings', 57, '67eadb5926cd0c738109a4982b4eadace9147fe0dc9d6ed6ce20e42348e9035e'],
  ['packageSettlementPayments', 'SELECT id,sale_id,company_id,finance_payment_id,state FROM pos_payments', 71, '5adc7b7bc979fdb63a7fc20f9412c276b59177a3c986a0df2c03743c2dbfb3f5'],
  ['packageSettlementSettings', 'SELECT company_id,accounts_json FROM pos_settings', 49, '8504a22d2e02c58c2d1f1b20a9f2c40a946ec67931363a26850bf005e042bfbb'],
  ['packageSettlementReservations', 'SELECT r.fulfillment_id,r.warehouse_id,r.product_id,r.quantity_milli,f.company_id,f.version FROM pos_reservations r JOIN pos_fulfillments f ON f.id=r.fulfillment_id', 164, 'bba37199ae78be3efd4a1fb708a5a907ca91d8e8ff0177fa68468aaaa3fb2875'],
  ['platformPosSettings', 'SELECT "company_id","currency" FROM pos_settings', 48, '5ec8c0b4562d7ee7f54da50308003c38edd421bf4f59fc999ce0548ea4994fab'],
  ['financeRecordInvoice', 'SELECT company_id,invoice_id id FROM pos_sales WHERE invoice_id IS NOT NULL', 75, '71b6b234e0e97fed3ff22164c2a7a6d807b365b4ae176dd4677ca1b4431683d2'],
  ['financeRecordJournal', 'SELECT company_id,journal_id id FROM pos_postings WHERE journal_id IS NOT NULL UNION SELECT company_id,journal_id FROM pos_settlements WHERE journal_id IS NOT NULL', 163, 'b107991e1b3855db2f3a79003d21b89b047c1e37b23f1f72f80632c800d927b7'],
  ['financeRecordPaymentHead', 'SELECT company_id,finance_payment_id id', 39, 'b152c819bf5e8b8e126389e7666a0460da82f17825031dd1b805f34dfee7935b'],
  ['financeRecordPaymentSource', 'SELECT company_id,finance_payment_id id FROM pos_payments WHERE finance_payment_id IS NOT NULL', 94, 'ce30f681fb2a9c5c4acfe8dab54aad2de5360f61f78b6b74dda22c7b6195038e'],
  ['financeBankPosCashAvailable', 'NOT EXISTS(SELECT 1 FROM pos_settlements s WHERE s.company_id=j.company_id AND s.journal_id=j.id)', 97, 'ebeee99ac5eba8a0a4d3e9359602f3da46345b5b844c4e1c956b4ea437a2f223'],
];

describe('POS owner-projection fragments native contract (OCW925)', () => {
  test('the live TS exports render byte-identically from the contract', () => {
    const byKey = Object.fromEntries(ORACLES.map(([k, v]) => [k, v]));
    // Fam8 G1: the package settlement fragment export had no live reader
    // and is deleted from the TS port; its JSON/Rust contract rows below
    // stay pinned until the public Rust re-export is stamped for removal.
    expect(read('package-obligations.ts')).not.toContain('posPackageSettlementSources');
    expect(platformOwnerProjectionSources.pos_settings).toBe(byKey.platformPosSettings);
    expect(posFinanceRecordSources.invoice).toBe(byKey.financeRecordInvoice);
    expect(posFinanceRecordSources.journal).toBe(byKey.financeRecordJournal);
    expect(posFinanceRecordSources.payment).toBe(byKey.financeRecordPaymentSource);
    expect(posFinanceRecordSources.payment).toBe(`${byKey.financeRecordPaymentHead} FROM pos_payments WHERE finance_payment_id IS NOT NULL`);
    expect(financeBankPosCashAvailableSql).toBe(byKey.financeBankPosCashAvailable);
    for (const [, sql, len, hash] of ORACLES) {
      expect(sql).toHaveLength(len);
      expect(sha(sql)).toBe(hash);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory/);
    }
  });

  test('the JSON contract and Rust port carry the exact oracle bytes', () => {
    const contract = JSON.parse(read('owner-projection-fragments.json')) as Record<string, string>;
    expect(Object.keys(contract)).toEqual([
      ...ORACLES.map(([k]) => k),
      'addonRestaurantSalesSource', 'addonRestaurantPaymentsSource', 'addonRestaurantFulfillmentsSource',
      'addonRestaurantReservationsSource', 'addonRestaurantStockMovesSource',
      'addonRestaurantRequiredPostingsSource', 'addonRestaurantPostingsSource',
      'addonHotelSalesSource', 'addonHotelPaymentsSource', 'addonHotelFulfillmentsSource',
      'addonHotelReservationsSource', 'addonHotelStockMovesSource',
      'addonHotelRequiredPostingsSource', 'addonHotelPostingsSource', 'recordSourceIdsDenied',
    ]);
    for (const [key, sql] of ORACLES) expect(contract[key]).toBe(sql);
    const rust = read('owner_projection_fragments.rs');
    expect(rust).toContain('include_str!("owner-projection-fragments.json")');
    for (const fn of [
      'package_settlement_postings', 'package_settlement_payments', 'package_settlement_settings',
      'package_settlement_reservations', 'platform_pos_settings', 'finance_record_invoice',
      'finance_record_journal', 'finance_record_payment_head', 'finance_record_payment_source', 'finance_bank_pos_cash_available',
      'addon_restaurant_sales_source', 'addon_restaurant_payments_source', 'addon_restaurant_fulfillments_source',
      'addon_restaurant_reservations_source', 'addon_restaurant_stock_moves_source',
      'addon_restaurant_required_postings_source', 'addon_restaurant_postings_source',
      'addon_hotel_sales_source', 'addon_hotel_payments_source', 'addon_hotel_fulfillments_source',
      'addon_hotel_reservations_source', 'addon_hotel_stock_moves_source',
      'addon_hotel_required_postings_source', 'addon_hotel_postings_source', 'record_source_ids_denied',
    ]) expect(rust).toContain(`pub fn ${fn}()`);
    expect(readFileSync(resolve(srcRoot, 'public/owner_projection_fragments.rs'), 'utf8'))
      .toContain('pub use crate::adapters::owner_projection_fragments::');
    expect(read('mod.rs')).toContain('pub(crate) mod owner_projection_fragments;');
    expect(readFileSync(resolve(srcRoot, 'public/mod.rs'), 'utf8')).toContain('pub mod owner_projection_fragments;');
  });

  test('no statement token remains in the converted TS adapters', () => {
    for (const file of [
      'package-obligations.ts', 'platform-owner-projection-sources.ts',
      'finance-record-sources.ts',
      'finance-bank-cash-source.ts', 'addon-package-obligations.ts', 'records-source-facts.ts',
    ]) {
      expect(read(file)).not.toMatch(/SELECT /);
    }
    for (const file of [
      'platform-owner-projection-sources.ts', 'finance-record-sources.ts',
      'finance-bank-cash-source.ts', 'addon-package-obligations.ts',
    ]) {
      expect(read(file)).toContain('owner-projection-fragments.json');
    }
    // Fam8 G1/G6: these two adapters no longer read the contract.
    expect(read('package-obligations.ts')).not.toContain('owner-projection-fragments.json');
    expect(read('records-source-facts.ts')).not.toContain('owner-projection-fragments.json');
    expect(read('records-source-facts.ts')).toContain('sql: ""');
  });

  test('the zero-production-caller fragments are deleted', () => {
    for (const rel of [
      'adapters/finance-snapshot-sources.ts',
      'public/finance-snapshot-sources.ts',
      'adapters/commerce-final-owner-projection-sources.ts',
      'public/commerce-final-owner-projection-sources.ts',
      // retire.pos.next-read-family-3: the r45 head renderer had zero
      // production callers after r48 moved the payment source into the
      // contract; its bytes remain only in the JSON/Rust contract.
      'adapters/read-tail-r45-finance-record-payment-head-sql.ts',
    ]) expect(existsSync(resolve(srcRoot, rel))).toBe(false);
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
    // Retained remainder is exactly two doc comments; the WHERE FALSE
    // sentinel and addon projection now live in the JSON contract.
    expect((read('addon-package-obligations.ts').match(/SELECT /g) ?? []).length).toBe(0);
  });
});
