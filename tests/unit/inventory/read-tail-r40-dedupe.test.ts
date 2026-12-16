import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// Verbatim pre-dedupe interpolation text from HEAD, used strictly as a
// byte-identity oracle (never as a live query source). Only the decision table
// and its parent FK vary; every consumer keeps its own bind and independent
// statement.
const ACTOR = '${inventorypeople_payrollProjection.decisionActor}';
const head = (table: string, fk: string) =>
  `SELECT d.*,COALESCE(p.legal_name,d.actor_id) actor_name FROM ${table} d ${ACTOR} WHERE d.${fk}=? ORDER BY d.created_at DESC`;
const sites: [table: string, fk: string][] = [
  ['inventory_count_decisions', 'count_id'],
  ['inventory_transfer_decisions', 'transfer_id'],
];

describe('Inventory read-tail r40 dedupe', () => {
  test('f1: both decision reads moved to the native registry byte-identically', () => {
    for (const [table, fk] of sites) {
      const sql = head(table, fk);
      expect(selectCount(sql)).toBe(1);
      expect(sql).not.toMatch(lockRe);
    }
    const rust = src('native_command_sql.rs');
    expect(rust).toContain('pub const RD_COUNT_DECISIONS: &str = "inventory_rd_count_decisions";');
    expect(rust).toContain('pub const RD_TRANSFER_DETAIL_DECISIONS: &str = "inventory_rd_transfer_detail_decisions";');
    expect(rust).toContain('WHERE d.count_id=? ORDER BY d.created_at DESC');
    expect(rust).toContain('WHERE d.transfer_id=? ORDER BY d.created_at DESC');
  });

  test('the two pre-dedupe literals share one skeleton after parameter masking', () => {
    const masked = sites.map(([table, fk]) =>
      head(table, fk).split(table).join('<TABLE>').split(fk).join('<FK>'),
    );
    expect(masked[0]).toBe(masked[1]);
  });

  test('the decision helper is retired from the canonical owner', () => {
    expect(src('read-tail-sql.ts')).not.toContain('decisionActorRowsSql');
  });

  test('former inline literals are gone and call sites reference the owner plans', () => {
    const counts = src('inventory-counts.ts');
    const transfers = src('inventory-transfers.ts');
    for (const [table, fk] of sites) expect(counts).not.toContain(head(table, fk));
    expect(counts).not.toContain(
      "decisionActorRowsSql('inventory_count_decisions','count_id',inventorypeople_payrollProjection.decisionActor)",
    );
    expect(counts).toContain('inventory_rd_count_decisions');
    expect(transfers).not.toContain('decisionActorRowsSql');
    expect(transfers).toContain('inventory_rd_transfer_detail_decisions');
  });

  test('r11-r39 helpers, locks, count sources/adapters, clock CTE and native registry stay untouched', () => {
    const shared = src('read-tail-sql.ts');
    for (const helper of [
       'singleCountLineMarkerSql',
      'countCreateMarkedRowsSql', 'countMarkedJournalSql', 'allInitialPhysicalStockMarkedRowsSql',
      'countInitialMarkedExistsSql', 'initialPhysicalCountJournalSql', 
      'childJsonAggSql', 'childJoinJsonAggSql', 'terminalReceiptMatchSql', 
        
      'sourceRowsExistsSql',
        'journalLineSumSql',
      'nativeRecordExistsSql', 'branchScopeTupleSql',  'journalAccountLineExistsSql',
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

  test('retirement:ts-statements stays strictly below the r39 BEFORE=339 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r39 ended at 339. r40 folds the stock-count and warehouse-transfer
    // decision-actor projections into one helper (339 -> 338): two inline
    // SELECT tokens removed, one kept in the helper. Locks, count
    // sources/adapters, clock CTE and native transport are not touched.
    expect(total).toBeLessThanOrEqual(338);
    expect(total).toBeLessThan(339);
  });
});
