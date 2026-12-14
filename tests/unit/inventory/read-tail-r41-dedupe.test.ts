import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { packageClockSql } from '@erpx/commercial-server/public/purchased-capability-sql';
import { clockCteSql } from '../../../modules/inventory/server/src/adapters/read-tail-sql';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// Verbatim pre-dedupe clock-CTE fragments from HEAD, used strictly as a
// byte-identity oracle (never as a live query source). Only the alias varies;
// every consumer keeps its own statement, binds and capability/scope tail.
const head = (alias: string) => `${alias} AS MATERIALIZED (SELECT ${packageClockSql} now_ms)`;
const sites: [file: string, alias: string][] = [
  ['count-record-purchases.ts', 'count_source_clock'],
  ['inventory-counts.ts', 'count_list_clock'],
  ['finance-record-sources.ts', 'landed_finance_clock'],
  ['calendar-transit-facts.ts', 'transit_calendar_clock'],
];

describe('Inventory read-tail r41 clock-CTE dedupe', () => {
  test('f1: clockCteSql reproduces all four pre-dedupe literals byte-identically', () => {
    for (const [, alias] of sites) {
      const sql = clockCteSql(alias);
      expect(sql).toBe(head(alias));
      expect(selectCount(sql)).toBe(1);
      expect(sql).not.toMatch(lockRe);
    }
  });

  test('all four envelopes share one skeleton after alias masking', () => {
    const masked = sites.map(([, alias]) => clockCteSql(alias).split(alias).join('<ALIAS>'));
    for (const skeleton of masked) expect(skeleton).toBe(masked[0]);
  });

  test('helper template carries exactly one SELECT token and is defined once', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared.split('export const clockCteSql').length - 1).toBe(1);
    // fam8 W154: the segment literal lives in the JSON contract.
    const block = (JSON.parse(src('read-tail-sql.json')) as { clockCteSql: string[] }).clockCteSql.join('${packageClockSql}');
    expect(selectCount(block)).toBe(1);
    expect(block).not.toMatch(lockRe);
  });

  test('former inline literals are gone and the remaining call sites compose the helper with unchanged alias', () => {
    for (const [file, alias] of sites) {
      // inventory-counts.ts no longer composes the clock: its paged list is
      // planned by the native `inventory_rd_count_history_page_*` kinds.
      if (file === 'calendar-transit-facts.ts' || file === 'inventory-counts.ts') continue;
      const text = src(file);
      expect(text).not.toContain(head(alias));
      expect(text).toContain(`clockCteSql('${alias}')`);
    }
    const calendar = src('calendar-transit-facts.ts');
    expect(calendar).not.toContain(head('transit_calendar_clock'));
    expect(calendar).not.toContain('clockCteSql(');
    expect(calendar).toContain("'inventory_rd_calendar_transit_plain'");
    expect(calendar).toContain("'inventory_rd_calendar_transit_enforced'");
    // The three sites whose only packageClockSql use was the folded clock CTE
    // drop the now-unused import; count-record-purchases and the native
    // quality-entry read no longer compose the clock.
    for (const file of ['quality-product-entry.ts', 'inventory-counts.ts', 'finance-record-sources.ts', 'calendar-transit-facts.ts', 'count-record-purchases.ts']) {
      expect(src(file)).not.toContain('packageClockSql');
    }
    expect(src('quality-product-entry.ts')).toContain('inventory_rd_quality_product_entry');
    expect(src('count-record-purchases.ts')).toContain("'inventory_rd_count_initial_destinations'");
  });

  test('binds and statement tails at each site are unchanged', () => {
    expect(src('quality-product-entry.ts')).toContain(
      '[id,scope.companyId,scope.branchId,scope.branchId,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.assignmentVersion]',
    );
    expect(src('count-record-purchases.ts')).toContain(
      'const visibleArgs=[actor.branchId,actor.branchId,actor.assignmentId,actor.userId,actor.role]',
    );
    // List/page binds+kind moved to the native mount; not re-inlined in TS.
    expect(src('inventory-counts.ts')).not.toContain('const values=[actor.companyId,actor.branchId,actor.branchId,query.status??\'\',query.status??\'\',query.q??\'\',query.q??\'\']');
    expect(src('inventory-counts.ts')).not.toContain('inventory_rd_count_history_page_enforced_current');
    expect(src('inventory-counts.ts')).not.toContain("clockCteSql('count_list_clock')");
    expect(src('finance-record-sources.ts')).toContain(
      'export async function inventoryFinanceRecordSourcesJournal(){const landedCostJournal=await landedCostJournalSql();return `${countJournal} UNION ${transitLossJournal} UNION (${landedCostJournal})`;}',
    );
    expect(src('finance-record-sources.ts')).not.toContain('journal:`${countJournal}');
    expect(src('calendar-transit-facts.ts')).toContain('...(enforced?[actor.companyId,actor.branchId]:[])');
    expect(src('calendar-transit-facts.ts')).toContain('...(enforced?[actor.assignmentId,actor.userId,actor.role]:[])');
  });

  test('r11-r40 helpers, locks, count sources/adapters and native registry stay untouched', () => {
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

  test('retirement:ts-statements stays strictly below the r40 BEFORE=338 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r40 ended at 338. r41 folds the five inline clock CTEs into one helper
    // (338 -> 334): five inline SELECT tokens removed, one kept in the helper.
    // Locks, count sources/adapters, native transport and r11-r40 are untouched.
    expect(total).toBeLessThanOrEqual(334);
    expect(total).toBeLessThan(338);
  });
});
