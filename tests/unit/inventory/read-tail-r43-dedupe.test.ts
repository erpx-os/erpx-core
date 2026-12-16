import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { countEvidenceRowHeadSql } from '../../../modules/inventory/server/src/adapters/read-tail-sql';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, name), 'utf8');
const adapter = (name: string) => src(`adapters/${name}`);
const pub = (name: string) => src(`public/${name}`);
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// Verbatim HEAD prefix for the five evidence-row projections. Only the tail
// varies; every emitted statement stays byte-identical to its original.
const HEAD_HEAD = 'SELECT c.id,c.company_id,c.branch_id,c.warehouse_id,';
const HEAD_TAILS = [
  `line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'\${initialPhysicalStockMarker}' source_proof`,
  `line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'\${manufacturingInitialPhysicalStockMarker}' source_proof`,
  `line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'\${posInitialPhysicalStockMarker}' source_proof`,
  `line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'\${serviceInitialPhysicalStockMarker}' source_proof`,
  `c.quality_hold_id,source.kind,source.stock_capability,source.finance_capability,source.witness source_witness,receipt.command_id source_command_id`,
];
const HEAD_FILES = [
  'initial-physical-stock-count-source-sql.ts',
  'manufacturing-initial-physical-stock-count-source-sql.ts',
  'pos-initial-physical-stock-count-source-sql.ts',
  'service-initial-physical-stock-count-source-sql.ts',
  'quality-count-purchases.ts',
];

describe('Inventory read-tail r43 dedupe', () => {
  test('f1: the shared evidence-row head reproduces all five HEAD projections byte-identically', () => {
    for (const tail of HEAD_TAILS) {
      expect(countEvidenceRowHeadSql(tail)).toBe(HEAD_HEAD + tail);
      expect(selectCount(countEvidenceRowHeadSql(tail))).toBe(1);
      expect(countEvidenceRowHeadSql(tail)).not.toMatch(lockRe);
    }
  });

  test('f2: the head helper owns one SELECT and no lock, and every former site delegates to it', () => {
    const shared = adapter('read-tail-sql.ts');
    expect(shared.split('export const countEvidenceRowHeadSql').length - 1).toBe(1);
    // fam8 W154: the head segment lives in the JSON contract.
    const block = (JSON.parse(adapter('read-tail-sql.json')) as { countEvidenceRowHeadSql: string[] }).countEvidenceRowHeadSql.join('');
    expect(selectCount(block)).toBe(1);
    expect(block).not.toMatch(lockRe);
    for (const file of HEAD_FILES) {
      const text = adapter(file);
      expect(text).toContain('countEvidenceRowHeadSql(');
      expect(text).not.toContain('`' + HEAD_HEAD);
    }
  });

  test('f3: statement tails, binds and independent statements are unchanged', () => {
    const source = adapter('service-initial-physical-stock-count-source.ts');
    expect(source).toContain('nativeServiceCountPersistedMarker');
    expect(source).not.toContain('.bind(id,id).first<{marked:boolean}>()');
    expect(source).toContain('inventory_rd_service_count_source_proof');
    expect(source).toContain('[id,scope.companyId,scope.branchId,scope.branchId]');
    expect(adapter('quality-count-purchases.ts')).toContain("'inventory_rd_quality_count_source'");
    expect(adapter('quality-count-purchases.ts')).toContain(
      '[id,scope.companyId,scope.branchId,scope.branchId]',
    );
    expect(adapter('count-record-purchases.ts')).toContain("'inventory_rd_count_initial_destinations'");
    expect(adapter('count-record-purchases.ts')).toContain('initialPhysicalStockCountDestinations');
  });

  test('f4: the service-count quarantine mirror is inlined byte-identically and the generated predicate is retired', () => {
    const sql = pub('service_count_outbox_quarantine.sql');
    const mirror = (path: string) => {
      const text = readFileSync(resolve(__dirname, path), 'utf8');
      const match = text.match(/const serviceCountOutboxQuarantine=("(?:[^"\\]|\\.)*");/);
      expect(match).not.toBeNull();
      expect(text).not.toContain('@erpx/inventory-server/public/service-count-outbox-predicate');
      return JSON.parse(match![1]) as string;
    };
    const jobsMirror = mirror('../../../scripts/local/jobs.ts');
    const fixtureMirror = mirror('../../../scripts/testing/fixtures/service-count-job-claim.ts');
    expect(jobsMirror).toBe(sql);
    expect(fixtureMirror).toBe(sql);
    expect(jobsMirror).toContain('_serviceInitialPhysicalStockCount');
    expect(existsSync(resolve(srcRoot, 'public/service-count-outbox-predicate.generated.ts'))).toBe(false);
    expect(existsSync(resolve(__dirname, '../../../scripts/docs/generate-service-count-outbox-predicate.ts'))).toBe(false);
    expect(readFileSync(resolve(srcRoot, '../package.json'), 'utf8')).not.toContain('service-count-outbox-predicate');
    const rustOutbox = pub('service_count_outbox.rs');
    expect(rustOutbox).toContain('include_str!("service_count_outbox_eligible.sql")');
    expect(rustOutbox).toContain('include_str!("service_count_outbox_ambiguous.sql")');
    expect(pub('service_count_outbox_eligible.sql')).toContain('_serviceInitialPhysicalStockCount');
    expect(pub('service_count_outbox_ambiguous.sql')).toContain('_serviceInitialPhysicalStockCount');
  });

  test('f5: locks, count sources/adapters, native registry and r11-r42 helpers stay untouched', () => {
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
       
    ]) expect(shared).toContain(`export const ${helper}`);
    for (const file of HEAD_FILES) expect(adapter(file)).toContain('JOIN command_receipts receipt');
    expect(src('adapters/native-inventory-read.ts').length).toBeGreaterThan(0);
    expect(shared).not.toMatch(lockRe);
  });

  test('retirement:ts-statements KPI is at or below r44 321 (r43 was 325)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r42 ended at 331. Family A folds the five evidence-row heads into one
    // helper (331 -> 327: five inline SELECT tokens removed, one kept). Family
    // B generates the service-count marker once (327 -> 325: two inline SELECT
    // tokens removed, none added to the generated exports). Fam9 inlines the
    // service-count quarantine mirror in jobs.ts + fixture, deletes the
    // generated predicate (-4 SELECT tokens) and its generator. Locks, count
    // sources/adapters, native transport and r11-r42 helpers stay untouched.
    expect(total).toBeLessThanOrEqual(321);
    expect(total).toBeLessThan(331);
  });
});
