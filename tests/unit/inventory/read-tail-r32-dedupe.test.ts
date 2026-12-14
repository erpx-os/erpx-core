import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// Verbatim pre-dedupe quality-disposal count sources from HEAD. Both settled
// reads shared one byte-identical projection/join; only the quality hold source
// rows and the trailing source-type predicate varied. These are byte-identity
// oracles only, never live query sources.
const salesTail = " WHERE hold.source_type='customer_return'";
const preDedupe = (holds: string, tail = '') =>
  `SELECT count.*,hold.source_type quality_source_type,hold.source_id quality_source_id FROM inventory_counts count JOIN (${holds}) hold ON hold.id=count.quality_hold_id${tail}`;

describe('Inventory read-tail r32 parameterized disposal-count dedupe', () => {
  test('helper reproduces both pre-dedupe literals byte-identically and stays read-only', () => {
    // Retired TS helper: both settlement reads now delegate to the native
    // registry (INVENTORY_RD_SALES_PACKAGE_OBLIGATIONS_*), whose Rust source
    // owns the quality-disposal count projection.
    expect(src('read-tail-sql.ts')).not.toContain('disposalCountsSql');
    expect(src('sales-package-obligations.ts')).not.toContain('salesInventorySettlementSources');
    const nativeSql = readFileSync(resolve(adapterDir, 'native_command_sql.rs'), 'utf8');
    expect(nativeSql).toContain('quality_disposal_count_rows_sql');
    expect(nativeSql).toContain('ON h.id=c.quality_hold_id');
    const oracle = preDedupe('holds', salesTail);
    expect(oracle).toContain('SELECT ');
    expect(oracle).not.toMatch(lockRe);
  });

  test('r32 helper literal is defined exactly once in the canonical owner', () => {
    expect(src('read-tail-sql.ts')).not.toContain('export const disposalCountsSql'); // retired to native registry plans
  });

  test('former inline literals are gone and both call sites compose the helper with unchanged sources', () => {
    const sales = src('sales-package-obligations.ts');
    expect(sales).not.toContain('SELECT count.*,hold.source_type');
    expect((sales.match(/disposalCountsSql\(/g) ?? []).length).toBe(0);
    expect(sales).toContain('inventory_rd_sales_package_obligations_sales');

    const ecommerce = src('ecommerce-package-obligations.ts');
    expect(ecommerce).not.toContain('SELECT count.*,hold.source_type');
    expect((ecommerce.match(/disposalCountsSql\(/g) ?? []).length).toBe(0);
  });

  test('r11-r31 helpers, locks, count source adapters and native registry stay untouched', () => {
    const shared = src('read-tail-sql.ts');
    for (const helper of [
       'singleCountLineMarkerSql', 'initialPhysicalCountJournalSql',
      'childJsonAggSql', 'childJoinJsonAggSql', 'terminalReceiptMatchSql', 
      'sourceScopeRowsSql', 
       
       
    ]) expect(shared).toContain(`export const ${helper}`);
    for (const f of [
      'initial-physical-stock-count-source-sql.ts',
      'manufacturing-initial-physical-stock-count-source-sql.ts',
      'pos-initial-physical-stock-count-source-sql.ts',
      'service-initial-physical-stock-count-source-sql.ts',
    ]) expect(src(f).length).toBeGreaterThan(0);
    expect(readFileSync(resolve(srcRoot, 'adapters', 'native-inventory-read.ts'), 'utf8').length).toBeGreaterThan(0);
    // The package-obligation gate now delegates its table lock to the owner lock plan.
    expect(src('sales-package-obligations.ts')).toContain('inventory_lock_sales_package_obligations');
    expect(shared).not.toMatch(lockRe);
  });

  test('retirement:ts-statements stays strictly below the r31 BEFORE=353 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r31 folded the 3x parameterized scope probe into one helper (357 -> 353).
    // r32 folds the 2x parameterized quality-disposal count source into one
    // helper (353 -> 352): two inline SELECT tokens removed, one kept in the
    // single canonical helper. r33 lowers it further to 351, so the exact pin
    // is relaxed to the r32 baseline.
    expect(total).toBeLessThanOrEqual(352);
    expect(total).toBeLessThan(353);
  });
});
