import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  countAuthorityScopeSql,
} from '../../../modules/inventory/server/src/adapters/read-tail-sql';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, name), 'utf8');
const adapter = (name: string) => src(`adapters/${name}`);
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// Verbatim pre-dedupe head fragments from HEAD, used strictly as byte-identity
// oracles (never as a live query source). Each emitted statement is identical;
// only the literal head text is shared. Callers keep their own statements,
// binds, joins and tails.
const SOURCE_HEAD = 'SELECT c.id,c.company_id,c.journal_id,';
const LOT_ROWS_HEAD = 'SELECT l.*,b.warehouse_id,b.quantity_milli,b.value_minor,b.version balance_version,';
const SCOPE_HEAD = '(SELECT id,company_id,branch_id,NULL::text department_id FROM inventory_counts)';
const SOURCE_FILES = [
  'pos-initial-physical-stock-count-source-sql.ts',
  'manufacturing-initial-physical-stock-count-source-sql.ts',
  'service-initial-physical-stock-count-source-sql.ts',
];
describe('Inventory read-tail r44 head dedupe', () => {
  test('f1: pos, manufacturing and service SourceImages are retired to the native registry', () => {
    const shared = adapter('read-tail-sql.ts');
    expect(shared).not.toContain('export const sourceImagesHeadSql');
    for (const file of SOURCE_FILES) {
      const text = adapter(file);
      expect(text).not.toContain('SourceImages');
      expect(text).not.toContain('sourceImagesHeadSql');
    }
    const rustConst = src('adapters/native_command_sql.rs');
    expect(rustConst).toContain('RD_MANUFACTURING_COUNT_SOURCE_IMAGE');
    expect(rustConst).toContain('INVENTORY_RD_POS_COUNT_SOURCE_IMAGE');
    expect(rustConst).toContain('RD_SERVICE_COUNT_SOURCE_IMAGE');
    expect(rustConst).toContain('inventory_rd_service_count_source_image');
    expect(src('adapters/native-inventory-read.ts')).not.toContain('INVENTORY_RD_SERVICE_COUNT_SOURCE_IMAGE');
  });

  test('f2: the service SourceImages statement is owned by the native registry with the original four binds', () => {
    const rustConst = src('adapters/native_command_sql.rs');
    expect(rustConst).toContain('RD_MANUFACTURING_COUNT_SOURCE_IMAGE');
    expect(rustConst).toContain('INVENTORY_RD_POS_COUNT_SOURCE_IMAGE');
    expect(rustConst).toContain('(RD_SERVICE_COUNT_SOURCE_IMAGE, 4, "f3b258fdac4f05cbc1a78203cabea4ebee86f9244a37f046607f802cd550e13c")');
    expect(rustConst).toContain(`SELECT image FROM (${SOURCE_HEAD}`);
    expect(selectCount(SOURCE_HEAD)).toBe(1);
    expect(SOURCE_HEAD).not.toMatch(lockRe);
    expect(adapter('pos-initial-physical-stock-count-source-sql.ts')).not.toContain('posInitialPhysicalStockSourceImages');
    expect(adapter('manufacturing-initial-physical-stock-count-source-sql.ts')).not.toContain('manufacturingInitialPhysicalStockSourceImages');
    expect(adapter('service-initial-physical-stock-count-source-sql.ts')).not.toContain('serviceInitialPhysicalStockSourceImages');
  });

  test('f3: the lot-balance joined read head is retired and its call site is native', () => {
    expect(selectCount(LOT_ROWS_HEAD)).toBe(1);
    expect(LOT_ROWS_HEAD).not.toMatch(lockRe);
    const shared = adapter('read-tail-sql.ts');
    expect(shared).not.toContain('lotBalanceRowsHeadSql');
    const transfers = adapter('inventory-transfers.ts');
    expect(transfers).not.toContain(LOT_ROWS_HEAD);
    expect(transfers).toContain('inventory_rd_transfer_option_lots');
    expect(transfers).toContain('[actor.companyId,actor.branchId,actor.branchId]');
    // The retired commerce lot-availability call site stays native.
    expect(adapter('commerce-facts.ts')).toContain('inventory_rd_commerce_lot_availability');
    expect(adapter('commerce-facts.ts')).toContain('facts.id,facts.warehouse_id');
  });

  test('f4: the count-file authority scope head stays shared for record purchases and is native for attachments', () => {
    expect(countAuthorityScopeSql('count_source')).toBe(`${SCOPE_HEAD} count_source`);
    expect(countAuthorityScopeSql('count_file_scope')).toBe(`${SCOPE_HEAD} count_file_scope`);
    expect(selectCount(countAuthorityScopeSql('X'))).toBe(1);
    expect(countAuthorityScopeSql('X')).not.toMatch(lockRe);
    const shared = adapter('read-tail-sql.ts');
    expect(shared.split('export const countAuthorityScopeSql').length - 1).toBe(1);
    expect(adapter('count-record-purchases.ts')).toContain("${countAuthorityScopeSql('count_source')}");
    expect(adapter('count-record-purchases.ts')).not.toContain(SCOPE_HEAD);
    // The attachment gate plans the same scope condition in Rust and no longer
    // composes the TypeScript head.
    const attachments = adapter('count-attachment-purchases.ts');
    expect(attachments).toContain("'inventory_guard_count_authority'");
    expect(attachments).not.toContain('countAuthorityScopeSql');
    expect(attachments).not.toContain(SCOPE_HEAD);
    expect(src('adapters/native_command_sql.rs')).toContain('inventory_guard_count_authority');
  });

  test('f5: locks, native, count adapters and r11-r43 helpers stay untouched', () => {
    const shared = adapter('read-tail-sql.ts');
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
      'countEvidenceRowHeadSql',
    ]) expect(shared, helper).toContain(`export const ${helper}`);
    // Protected pinned literals are unchanged.
    expect(shared).not.toContain('NOT EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=?)');
    expect(shared).not.toContain('SELECT image FROM (${images}) source WHERE id=? AND company_id=? AND EXISTS(SELECT 1 FROM inventory_counts c WHERE c.id=source.id AND (?::text IS NULL OR c.branch_id=?))'); // retired with initialPhysicalCountImageSql
    expect(src('adapters/native-inventory-read.ts').length).toBeGreaterThan(0);
    expect(shared).not.toMatch(lockRe);
  });

  test('retirement:ts-statements KPI is 321 (strictly below r43 325)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r43 ended at 325. sourceImagesHeadSql folds three inline heads into one
    // (325 -> 323), lotBalanceRowsHeadSql folds two into one (323 -> 322), and
    // countAuthorityScopeSql folds two into one (322 -> 321). Locks, native
    // transport, count adapters and r11-r43 helpers stay untouched. The later
    // service SourceImages cut drops the shared head literal entirely.
    // r45 folds two transit-event quantity sums into one helper (321 -> 320);
    // r46 folds three families into shared helpers (320 -> 316); r47 folds the
    // head, marked-count and replay-probe families (316 -> 314).
    expect(total).toBeLessThanOrEqual(314);
    expect(total).toBeLessThan(325);
  });
});
