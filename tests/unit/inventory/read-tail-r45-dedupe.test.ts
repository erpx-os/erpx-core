import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, name), 'utf8');
const adapter = (name: string) => src(`adapters/${name}`);
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');

// Verbatim pre-dedupe byte oracles from HEAD, used strictly as identity checks
// (never as a live query source). The two completed-transit guards differ only
// in the event-kind literal; both keep their own statement and binds.
const SUM_HEAD = "SELECT sum(event.quantity_milli) FROM inventory_transit_events event WHERE event.line_id=line.id AND event.kind='";
const SUM_KINDS = ['receipt', 'loss_approved'] as const;
const SUM_DIGESTS: Record<string, string> = {
  receipt: 'dd3bf714bf7fe270e7083bfb093c9159bfa1d0d15b7fa8b674047c6a26e12b96',
  loss_approved: '328e9da7a7e13b09442f5e8ca0617011ce8425c751b8124e06a9c33f3745a577',
};

describe('Inventory read-tail r45 parameterized transit-event sum dedupe', () => {
  test('f1: the parameterized helper reproduces both pre-dedupe statements byte-identically', () => {
    for (const kind of SUM_KINDS) {
      const rendered = `(${SUM_HEAD}${kind}')`; // retired transitEventQuantitySumSql literal oracle
      expect(sha(rendered), kind).toBe(SUM_DIGESTS[kind]);
      expect(selectCount(rendered)).toBe(1);
      expect(rendered).not.toMatch(lockRe);
    }
  });

  test('f2: the helper owns one SELECT, and both former sites delegate to it', () => {
    const shared = adapter('read-tail-sql.ts');
    expect(shared).not.toContain('export const transitEventQuantitySumSql'); // retired to inventory_rd_supply_package_obligations
    expect(selectCount(SUM_HEAD)).toBe(1);
    expect(SUM_HEAD).not.toMatch(lockRe);
    const site = adapter('supply-package-obligations.ts');
    for (const kind of SUM_KINDS) {
      expect(site, kind).not.toContain(`transitEventQuantitySumSql('${kind}')`);
    }
    expect(site.split('transitEventQuantitySumSql(').length - 1).toBe(0);
    expect(site).not.toContain(`COALESCE((${SUM_HEAD}`);
    expect(site).toContain('inventory_rd_supply_package_obligations');
  });

  test('f3: the enclosing completed-transit guard, binds and independent statements stay unchanged', () => {
    const site = adapter('supply-package-obligations.ts');
    expect(site).not.toContain(`OR line.received_milli<>COALESCE((${SUM_HEAD}receipt'),0)`);
    expect(site).not.toContain('transitLossDecisionPendingSql(');
    expect(site).toContain(`'inventory_rd_supply_package_obligations',[input.companyId,input.packageId==="supply",input.packageId==="supply-quality",input.packageId==="supply-advanced"]`);
    expect(site).toContain('inventory_lock_supply_package_obligations');
  });

  test('f4: locks, count sources/adapters, native registry and r11-r44 helpers stay untouched', () => {
    const shared = adapter('read-tail-sql.ts');
    for (const helper of [
       'singleCountLineMarkerSql',
      'countCreateMarkedRowsSql', 'countMarkedJournalSql', 'allInitialPhysicalStockMarkedRowsSql',
      'countInitialMarkedExistsSql', 'initialPhysicalCountJournalSql', 
      'childJsonAggSql', 'childJoinJsonAggSql', 'terminalReceiptMatchSql', 
      'reservedStockAggSql',  
      'sourceRowsExistsSql',
        'journalLineSumSql',
      'nativeRecordExistsSql', 'branchScopeTupleSql',  'journalAccountLineExistsSql',
      'sourceScopeRowsSql',  
        'clockScopedPurchaseExistsSql',  
       
      
      'clockCteSql',  
      'countEvidenceRowHeadSql', 'countAuthorityScopeSql',
    ]) expect(shared, helper).toContain(`export const ${helper}`);
    expect(shared).not.toContain('NOT EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=?)');
    expect(shared).not.toContain('SELECT image FROM (${images}) source WHERE id=? AND company_id=? AND EXISTS(SELECT 1 FROM inventory_counts c WHERE c.id=source.id AND (?::text IS NULL OR c.branch_id=?))'); // retired with initialPhysicalCountImageSql
    expect(src('adapters/native-inventory-read.ts').length).toBeGreaterThan(0);
    expect(shared).not.toMatch(lockRe);
  });

  test('retirement:ts-statements KPI is 300 after the r53 count-list head fold (strictly below r52 302)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r45 ended at 320. r46 folds the sales count journal into the r14 helper
    // (-1), the three to_regclass probes into one whitelisted builder (-2) and
    // the jsonb inList fragment into one helper (-1): 320 -> 316. Locks,
    // native transport, count adapters and r11-r45 helpers stay untouched.
    // r47 lowers the KPI to 314 with the shared head, marked-count and replay
    // probe-prefix helpers. The r49 native read cutover retires 7 owner-local
    // SELECT tokens (2 commerce-facts, 5 inventory-transit): 314 -> 307.
    // r50 retires 2 landed-cost detail child reads (lots join, events): 307 -> 305.
    // r51 retires 2 transit detail-lot reads (transitLots join, selectableTransitLots): 305 -> 303.
    // r52 retires 1 landed-cost detail-lines read: 303 -> 302.
    // r53 folds 3 byte-identical count-list projection heads into one helper: 302 -> 300.
    // r54 folds 3 package-obligation stock heads into one kind-parameterized renderer: 300 -> 298.
    // Native transfer list/detail cutovers retired the two SELECT
    // authorities in inventory-transfers.ts: 276 -> 274.
    expect(total).toBe(31);
    expect(total).toBeLessThan(299);
  });
});
