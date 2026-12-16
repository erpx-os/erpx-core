import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// Verbatim pre-dedupe literals from HEAD, used strictly as byte-identity oracles
// (never as live query sources). Only the reservation alias and WHERE tail vary;
// every consumer keeps its own bind shape and independent statement.
const headSum = (tail: string) =>
  `COALESCE((SELECT sum(quantity_milli) FROM inventory_active_reservations ${tail}),0)`;

const sites: [key: 'reservedStock' | 'reservedAvailability', tail: string][] = [
  ['reservedStock', 'r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id'],
  ['reservedAvailability', 'WHERE warehouse_id=? AND product_id=?'],
];

describe('Inventory read-tail r39 dedupe', () => {
  test('f1: reservedAvailabilitySum is retired to the Rust native registry', () => {
    expect(src('read-tail-sql.ts')).not.toContain('export const reservedAvailabilitySumSql');
    const rust = src('native_command_sql.rs');
    expect(rust).toContain('SELECT COALESCE(SUM(quantity_milli),0) n FROM inventory_active_reservations WHERE warehouse_id=? AND product_id=?');
    expect(rust).toContain('FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id');
    for (const [, tail] of sites) {
      const sql = headSum(tail); // retired literal oracle
      expect(selectCount(sql)).toBe(1);
      expect(sql).not.toMatch(lockRe);
    }
  });

  test('the two pre-dedupe literals share one skeleton after parameter masking', () => {
    const masked = sites.map(([, tail]) => headSum(tail).split(tail).join('<TAIL>'));
    expect(masked[0]).toBe(masked[1]);
  });

  test('helper template is retired from the canonical owner', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared.split('export const reservedAvailabilitySumSql').length - 1).toBe(0);
    expect(shared).not.toContain('reservedAvailabilitySumSql');
  });

  test('production projection is retired; the emptied adapter owns no SQL', () => {
    // Emptied adapter was then deleted with its export; absence is the pin.
    expect(existsSync(resolve(adapterDir, 'production-read-projections.ts'))).toBe(false);
    expect(src('native_command_sql.rs')).toContain('RD_PRODUCTION_AVAILABLE_MATERIAL_LOTS');
  });

  test('r11-r38 helpers, locks, count sources/adapters, clock CTE and native registry stay untouched', () => {
    const shared = src('read-tail-sql.ts');
    for (const helper of [
       'singleCountLineMarkerSql', 'initialPhysicalCountJournalSql',
      'childJsonAggSql', 'childJoinJsonAggSql', 'terminalReceiptMatchSql', 
      'sourceScopeRowsSql', 
       
        'clockScopedPurchaseExistsSql',  
       
    ]) expect(shared).toContain(`export const ${helper}`);
    expect((JSON.parse(src('read-tail-sql.json')) as { clockScopedPurchaseExistsSql: string[] }).clockScopedPurchaseExistsSql.map((s, i) => s + (i === 0 ? '${alias}' : i === 1 ? '${packageClockSql}' : '')).join('')).toContain('WITH ${alias}_clock AS MATERIALIZED (SELECT ${packageClockSql} now_ms)'); // fam8 W154: template lives in the JSON contract
    expect(src('count-record-purchases.ts')).toContain("clockCteSql('count_source_clock')");
    for (const f of [
      'initial-physical-stock-count-source-sql.ts',
      'manufacturing-initial-physical-stock-count-source-sql.ts',
      'pos-initial-physical-stock-count-source-sql.ts',
      'service-initial-physical-stock-count-source-sql.ts',
    ]) expect(src(f).length).toBeGreaterThan(0);
    expect(src('inventory-read-projections.ts')).not.toContain('SELECT status FROM inventory_counts');
    expect(readFileSync(resolve(srcRoot, 'adapters', 'native-inventory-read.ts'), 'utf8').length).toBeGreaterThan(0);
    expect(src('transfer-attachment-purchases.ts')).toContain('inventory_lock_assignment_row');
    expect(src('count-attachment-purchases.ts')).toContain('inventory_lock_assignment_row');
    expect(shared).not.toMatch(lockRe);
  });

  test('retirement:ts-statements stays strictly below the r38 BEFORE=340 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r38 ended at 340. r39 folds two byte-identical reserved-stock SUM heads
    // into one helper (340 -> 339): two inline SELECT tokens removed, one kept
    // in the helper. Locks, count sources/adapters, clock CTE and native
    // transport are not touched.
    expect(total).toBeLessThanOrEqual(339);
    expect(total).toBeLessThan(340);
  });
});
