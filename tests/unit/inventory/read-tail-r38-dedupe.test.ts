import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

const headLotIds = (lots: string, lines: string, lineFk: string, parentFk: string) =>
  `ARRAY(SELECT lot_id FROM ${lots} cl JOIN ${lines} l ON l.id=cl.${lineFk} WHERE l.${parentFk}=d.id) lot_ids`;
const sites: [lots: string, lines: string, lineFk: string, parentFk: string][] = [
  ['inventory_landed_cost_lots', 'inventory_landed_cost_lines', 'landed_cost_line_id', 'landed_cost_id'],
  ['inventory_transit_lots', 'inventory_transit_lines', 'transit_line_id', 'transit_id'],
  ['inventory_transfer_lot_allocations', 'inventory_transfer_lines', 'transfer_line_id', 'transfer_id'],
];

describe('Inventory read-tail r38 child-lot projection', () => {
  test('the three projections moved to the native attachment image plans byte-identically', () => {
    const rust = src('native_command_sql.rs');
    for (const [lots, lines, lineFk, parentFk] of sites) {
      const sql = headLotIds(lots, lines, lineFk, parentFk);
      expect(selectCount(sql)).toBe(1);
      expect(sql).not.toMatch(lockRe);
      expect(rust).toContain(sql);
    }
  });

  test('the TS helper and inline attachment projections are retired', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('attachmentLotIdsSql');
    const text = src('attachment-read-sources.ts');
    for (const [lots, lines, lineFk, parentFk] of sites) expect(text).not.toContain(headLotIds(lots, lines, lineFk, parentFk));
    expect(text).toContain('inventory_lock_attachment_read_sources');
    expect(text).not.toContain('attachmentLotIdsSql(');
    expect(text).not.toContain('SELECT jsonb_build_object');
  });

  test('r11-r37 helpers, locks, count sources/adapters, clock CTE and native registry stay untouched', () => {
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
    expect(src('attachment-read-sources.ts')).toContain('inventory_lock_count_source_receipts');
    expect(src('maintenance-settlement-sources.ts')).toContain(
      'INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES',
    );
    expect(shared).not.toMatch(lockRe);
  });

  test('retirement:ts-statements stays strictly below the r37 BEFORE=342 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThanOrEqual(340);
    expect(total).toBeLessThan(342);
  });
});
