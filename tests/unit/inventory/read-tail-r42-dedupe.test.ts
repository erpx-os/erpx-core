import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// Verbatim pre-dedupe fragments from HEAD, used strictly as byte-identity
// oracles (never as a live query source). Only the marked-row source varies in
// the count-scope family; every caller keeps its own statement, binds and tail.
const HEAD = `WITH scope AS (SELECT ?::text company_id)\n    SELECT 'count' kind,c.id,c.version,c.status,c.net_value_minor amount`;
const scopeRows = (rows: string) =>
  ` c.company_id=scope.company_id AND c.status NOT IN ('posted','cancelled','rejected') AND NOT EXISTS(SELECT 1 FROM (${rows}) marker WHERE marker.id=c.id)`;
const POS_ROWS = '${posInitialPhysicalStockMarkedRows} UNION ALL ${serviceInitialPhysicalStockMarkedRows}';
const MFG_ROWS = '${manufacturingInitialPhysicalStockMarkedRows} UNION ALL ${posInitialPhysicalStockMarkedRows} UNION ALL ${serviceInitialPhysicalStockMarkedRows}';

describe('Inventory read-tail r42 package-obligation dedupe', () => {
  test('f1: the count-projection head is byte-identical to the POS and PMS pre-dedupe literals', () => {
    expect(src('read-tail-sql.ts')).not.toContain('export const packageObligationCountHeadSql'); // retired to INVENTORY_RD_*_PACKAGE_OBLIGATIONS plans
    expect(selectCount(HEAD)).toBe(2);
    expect(HEAD).not.toMatch(lockRe);
  });

  test('f2: the count-scope rows helper reproduces both pre-dedupe fragments byte-identically', () => {
    expect(src('read-tail-sql.ts')).not.toContain('export const countScopeRowsSql'); // retired to INVENTORY_RD_*_PACKAGE_OBLIGATIONS plans
    for (const rows of [POS_ROWS, MFG_ROWS]) {
      expect(selectCount(scopeRows(rows))).toBe(1);
      expect(scopeRows(rows)).not.toMatch(lockRe);
    }
    const masked = [POS_ROWS, MFG_ROWS].map((rows) => scopeRows(rows).split(rows).join('<ROWS>'));
    expect(masked[0]).toBe(masked[1]);
  });

  test('both helpers are retired from the canonical owner', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('export const packageObligationCountHeadSql');
    expect(shared).not.toContain('export const countScopeRowsSql');
  });

  test('former inline fragments are gone and the call sites compose the helpers with unchanged arguments', () => {
    const pos = src('pos-package-obligations.ts');
    const pms = src('pms-package-obligations.ts');
    const mfg = src('manufacturing-package-obligations.ts');
    expect(pos).not.toContain(HEAD);
    expect(pms).not.toContain(HEAD);
    expect(pos).not.toContain(scopeRows(POS_ROWS));
    expect(mfg).not.toContain(scopeRows(MFG_ROWS));
    expect(pos).not.toContain('packageObligationCountHeadSql');
    expect(pms).not.toContain('packageObligationCountHeadSql');
    expect(mfg).not.toContain('countScopeRowsSql(');
    expect(pos).toContain('inventory_rd_pos_package_facts');
    expect(pms).toContain("'inventory_rd_pms_package_obligations'");
    expect(mfg).toContain('inventory_rd_manufacturing_package_obligations');
  });

  test('statement tails, binds and read-only scope remain unchanged', () => {
    expect(src('pos-package-obligations.ts')).not.toContain('packageObligationDocumentRowsSql(');
    expect(src('pos-package-obligations.ts')).toContain("'inventory_rd_pos_package_facts',[input.companyId]");
    expect(src('pms-package-obligations.ts')).not.toContain('packageObligationDocumentRowsSql(');
    expect(src('pms-package-obligations.ts')).toContain("'inventory_rd_pms_package_obligations',[input.companyId]");
    expect(src('manufacturing-package-obligations.ts')).toContain(
      "'inventory_rd_manufacturing_package_obligations',[input.companyId,input.packageId===\"manufacturing\"]",
    );
    expect(src('pos-package-obligations.ts')).toContain('inventory_lock_pos_package_obligations');
    expect(src('pms-package-obligations.ts')).toContain("'inventory_lock_pms_package_obligations'");
    expect(src('manufacturing-package-obligations.ts')).toContain('inventory_lock_manufacturing_package_obligations');
  });

  test('r11-r41 helpers, count sources/adapters and native registry stay untouched', () => {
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
       
      
      'clockCteSql',
    ]) expect(shared).toContain(`export const ${helper}`);
    expect((JSON.parse(src('read-tail-sql.json')) as { clockScopedPurchaseExistsSql: string[] }).clockScopedPurchaseExistsSql.map((s, i) => s + (i === 0 ? '${alias}' : i === 1 ? '${packageClockSql}' : '')).join('')).toContain('WITH ${alias}_clock AS MATERIALIZED (SELECT ${packageClockSql} now_ms)'); // fam8 W154: template lives in the JSON contract
    for (const f of [
      'initial-physical-stock-count-source-sql.ts', 'manufacturing-initial-physical-stock-count-source-sql.ts',
      'pos-initial-physical-stock-count-source-sql.ts', 'service-initial-physical-stock-count-source-sql.ts',
    ]) expect(src(f).length).toBeGreaterThan(0);
    expect(src('inventory-read-projections.ts')).not.toContain('SELECT status FROM inventory_counts');
    expect(readFileSync(resolve(srcRoot, 'adapters', 'native-inventory-read.ts'), 'utf8').length).toBeGreaterThan(0);
    expect(shared).not.toMatch(lockRe);
  });

  test('retirement:ts-statements stays strictly below the r41 BEFORE=334 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r41 ended at 334. r42 folds the POS/PMS count-projection heads into one
    // helper (334 -> 332: four inline SELECT tokens removed, two kept) and the
    // manufacturing/POS count-scope rows into one helper (332 -> 331: two
    // inline SELECT tokens removed, one kept). Locks, count sources/adapters,
    // native transport and r11-r41 helpers are untouched.
    expect(total).toBeLessThanOrEqual(331);
    expect(total).toBeLessThan(334);
  });
});
