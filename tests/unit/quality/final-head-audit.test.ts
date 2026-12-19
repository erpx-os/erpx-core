import { describe, expect, test, vi } from 'vitest';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));

// retire.quality.next-read-family-3 (R8W496 owner slice): the sync
// purchase-source const chain and sync lock contract are deleted.
// Rust owns the byte-identical purchase-source-rows plan kind and the
// lock-plan JSON; TS callers plan through nativeQualityReadSql /
// nativeQualityLock. This audit walks the whole quality src tree
// dynamically, so a reintroduced TS SELECT literal, evidenceHead
// definer, or sync bridge fails without a hand-maintained list.
const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const repoRoot = resolve(__dirname, '../../..');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const REMOVED = [
  'qualityPurchaseSourceRows',
  'nativeQualityLockContract',
  'evidenceHead',
  'qualityLineageSeedSql',
  'qualityLineageStepSql',
  'qualityLineageTerminalSql',
];

const walk = (dir: string, suffixes: string[]): string[] => {
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = resolve(dir, entry.name);
    if (entry.isDirectory()) out.push(...walk(path, suffixes));
    else if (suffixes.some((s) => entry.name.endsWith(s))) out.push(path);
  }
  return out.sort();
};
const rel = (path: string) => path.slice(srcRoot.length + 1).split('\\').join('/');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const repoRead = (path: string) => readFileSync(resolve(repoRoot, path), 'utf8');
const count = (text: string, pattern: RegExp) => (text.match(pattern) ?? []).length;

const tsFiles = walk(srcRoot, ['.ts']).map((p) => rel(p));
const rsFiles = walk(srcRoot, ['.rs']).map((p) => rel(p));

describe('quality final-head audit: no TS SQL head remains (fam3)', () => {
  test('no evidenceHead definition exists across TS and Rust in quality', () => {
    const definers = [...tsFiles, ...rsFiles].filter((f) => /export const evidenceHead =|fn evidence_head|EVIDENCE_HEAD|EvidenceHead/.test(read(f)));
    expect(definers).toEqual([]);
    const templateOwners = tsFiles.filter((f) => read(f).includes('SELECT ${projection}'));
    expect(templateOwners).toEqual([]);
  });

  test('the TS statement KPI is exactly 0 tree-wide', () => {
    expect(tsFiles.length).toBeGreaterThanOrEqual(47);
    const selectOwners = tsFiles
      .map((f) => [f, count(read(f), /SELECT /g)] as const)
      .filter(([, n]) => n > 0);
    expect(selectOwners).toEqual([]);
    const writers = tsFiles.map((f) => count(read(f), /INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET/g));
    expect(writers).toEqual(tsFiles.map(() => 0));
    const prepares = tsFiles.map((f) => count(read(f), /\.prepare\(/g));
    expect(prepares).toEqual(tsFiles.map(() => 0));
    const literalOwners = tsFiles.filter((f) => /`SELECT[\s]/.test(read(f)));
    expect(literalOwners).toEqual([]);
  });

  test('no production TS file carries a removed fam3 symbol', () => {
    for (const f of tsFiles) {
      for (const symbol of REMOVED) expect(read(f), `${f}:${symbol}`).not.toContain(symbol);
    }
  });

  test('retired head and lineage files stay deleted', () => {
    for (const f of [
      'adapters/inspection-evidence-source-sql.ts',
      'adapters/quality-lineage-recursion-sql.ts',
      'adapters/quality-lineage-terminal-sql.ts',
      'adapters/quality-scope-sql.ts',
      'adapters/quality-source-arm-head.ts',
      'adapters/quality-source-rows-sql.ts',
      'adapters/quality-id-source-sql.ts',
      'adapters/native-source-wrapper-sql.ts',
      'adapters/quality-child-agg-sql.ts',
    ]) {
      expect(existsSync(resolve(srcRoot, f)), f).toBe(false);
    }
  });
});

describe('quality final-head audit: Rust owns the purchase-source rows', () => {
  test('the native registry is a closed allow-list, not a generic head template', () => {
    const registry = read('adapters/native_quality_read_sql.rs');
    expect(registry).toContain("pub fn plan_statement(kind: &str) -> Option<&'static QualityReadStatement>");
    expect(registry).toContain("pub fn data_statement(kind: &str) -> Option<&'static QualityReadStatement>");
    expect(registry).not.toContain('SELECT ${projection}');
    expect(registry).not.toContain('caller_sql');
    const http = read('adapters/quality_http.rs');
    expect(http).toContain('native_quality_read_sql::read_plan_statement(&kind)');
    expect(http).toContain('values.len() != plan.bind_count');
  });

  test('the fixed purchase-source-rows successor kind keeps the former TS digest', () => {
    const registry = read('adapters/native_quality_read_sql.rs');
    const match = registry.match(/pub const RD_PURCHASE_SOURCE_ROWS: &str = "quality_rd_purchase_source_rows";\nconst SQL_PURCHASE_SOURCE_ROWS: &str = r#"([\s\S]*?)"#;/);
    expect(match, 'SQL_PURCHASE_SOURCE_ROWS literal').not.toBeNull();
    expect(match![1].startsWith('WITH RECURSIVE lineage AS (\n SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds')).toBe(true);
    expect(match![1]).toContain('\n SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,');
    expect(match![1]).not.toContain('?');
    expect(sha(match![1])).toBe('f161074e50938ee151471ba5e865d661e8e6dd9cb9017ff563d4eeea283f3c71');
    expect(registry).toContain('RD_PURCHASE_SOURCE_ROWS => Some(&READ_PURCHASE_SOURCE_ROWS),');
    expect(registry).toContain('const READ_PURCHASE_SOURCE_ROWS: QualityReadStatement = QualityReadStatement {\n    kind: RD_PURCHASE_SOURCE_ROWS,\n    sql: SQL_PURCHASE_SOURCE_ROWS,\n    bind_count: 0,\n};');
    const dataFn = registry.slice(registry.indexOf('pub fn data_statement'), registry.indexOf('#[cfg(test)]'));
    expect(dataFn).not.toContain('PURCHASE_SOURCE_ROWS');
  });

  test('the record-source relevant staff and inbox kinds keep the former TS template digests', () => {
    const registry = read('adapters/native_quality_read_sql.rs');
    for (const [k, kind, sqlConst, readConst, hash] of [
      ['RD_RECORD_SOURCE_RELEVANT_STAFF', 'quality_rd_record_source_relevant_staff', 'SQL_RECORD_SOURCE_RELEVANT_STAFF', 'READ_RECORD_SOURCE_RELEVANT_STAFF', 'e9c9e10423c5e97022df815a3a71d9064e87773e740441abaf91ff405b2c1713'],
      ['RD_RECORD_SOURCE_RELEVANT_INBOX', 'quality_rd_record_source_relevant_inbox', 'SQL_RECORD_SOURCE_RELEVANT_INBOX', 'READ_RECORD_SOURCE_RELEVANT_INBOX', '2d22193ab1a1d3e74ee286f449a052ca7ae6614ba938c3316977e00cf888e79e'],
    ] as const) {
      const match = registry.match(new RegExp(`pub const ${k}: &str = "${kind}";\\nconst ${sqlConst}: &str = r#"([\\s\\S]*?)"#;`));
      expect(match, `${sqlConst} literal`).not.toBeNull();
      expect(match![1]).not.toContain('?');
      expect(sha(match![1])).toBe(hash);
      expect(registry).toContain(`${k} => Some(&${readConst}),`);
      expect(registry).toContain(`const ${readConst}: QualityReadStatement = QualityReadStatement {\n    kind: ${k},\n    sql: ${sqlConst},\n    bind_count: 0,\n};`);
      const dataFn = registry.slice(registry.indexOf('pub fn data_statement'), registry.indexOf('#[cfg(test)]'));
      expect(dataFn).not.toContain(k);
    }
    expect(read('adapters/record-purchases.ts')).not.toContain("IN ('quality_hold','inventory_quality_hold','quality_alert','inventory_quality_alert','inventory_quality_spec')");
  });
});

describe('quality next-read-family audit: Rust owns every TS-planned kind (R8W289)', () => {
  test('every quality_rd kind named in TS resolves in the Rust registry', () => {
    const registry = read('adapters/native_quality_read_sql.rs');
    const tsKinds = new Set<string>();
    for (const f of tsFiles) {
      for (const m of read(f).matchAll(/quality_rd_[a-z_]+/g)) tsKinds.add(m[0]);
    }
    expect(tsKinds.size).toBeGreaterThanOrEqual(44);
    for (const kind of [...tsKinds].sort()) {
      expect(registry, kind).toContain(`"${kind}"`);
    }
    for (const f of tsFiles) {
      expect(read(f), f).not.toMatch(/executeCommand|database\.prepare\(|db\.prepare\(/);
    }
  });

  test('product-entry count backdrop uses the live inventory public reader, not the retired countDetail', () => {
    const entry = read('adapters/product-entry.ts');
    expect(entry).not.toContain('countDetail');
    expect(entry).toContain('readScopedCount(database,actor,target.id)');
    expect(entry).toContain('import("@erpx/inventory-server/public/inventory-counts")');
  });
});

describe('quality next-read-family-2 audit: dead committed-read pair retired (R8W346)', () => {
  test('no production TS file carries the committed-read transport', () => {
    for (const f of tsFiles) {
      expect(read(f), f).not.toContain('nativeQualityReadFirst');
      expect(read(f), f).not.toContain('nativeQualityReadAll');
      expect(read(f), f).not.toContain('/quality/native-read');
    }
  });
});

describe('quality next-read-family-3 audit: sync surfaces retired (R8W496)', () => {
  test('lock plans stay one Rust-bound JSON contract; TS keeps only kind consts', () => {
    const lockRegistry = read('adapters/native_quality_lock_sql.rs');
    expect(lockRegistry).toContain('include_str!("quality-lock-plans.json")');
    const lock = read('adapters/native-quality-lock.ts');
    expect(lock).not.toContain('quality-lock-plans.json');
    for (const kind of [
      'QUALITY_LOCK_ATTACHMENT_SPECS',
      'QUALITY_LOCK_ATTACHMENT_READ_SOURCES',
      'QUALITY_LOCK_COMMERCE_HOLDS',
      'QUALITY_LOCK_COMMERCE_SPECS',
      'QUALITY_LOCK_PURCHASE_SOURCES',
      'QUALITY_LOCK_SALES_SETTLEMENT',
    ]) {
      expect(lock, kind).toContain(`export const ${kind}`);
    }
  });

  test('the three quality lock wrappers are async over nativeQualityLock in original order', () => {
    const purchase = read('adapters/purchase-sources.ts');
    expect(purchase).toContain('export async function qualityPurchaseSourceReadLocks(database:SqlDatabase){return [...commerceQualitySourceReadLocks(database),...(await nativeQualityLock(QUALITY_LOCK_PURCHASE_SOURCES,database))];}');
    const sales = read('adapters/sales-package-sources.ts');
    expect(sales).toContain('export async function salesQualitySettlementSourceReadLocks(database:SqlDatabase){return nativeQualityLock(QUALITY_LOCK_SALES_SETTLEMENT,database);}');
    const commerce = read('adapters/commerce-owner-sources.ts');
    expect(commerce).toContain('export async function commerceOwnerQualitySourceReadLocks(database:SqlDatabase)');
    expect(commerce.indexOf('QUALITY_LOCK_COMMERCE_HOLDS')).toBeLessThan(commerce.indexOf('QUALITY_LOCK_COMMERCE_SPECS'));
    expect(commerce).toContain('...await nativeQualityLock(QUALITY_LOCK_COMMERCE_HOLDS,database)');
    expect(commerce).toContain('...await nativeQualityLock(QUALITY_LOCK_COMMERCE_SPECS,database)');
  });

  test('internal quality callers await the async purchase-source locks', () => {
    expect(read('adapters/attachment-purchases.ts')).toContain('...await qualityPurchaseSourceReadLocks(database)');
    expect(read('adapters/supply-package-obligations.ts')).toContain('await database.batch(await qualityPurchaseSourceReadLocks(database))');
  });

  test('the public native-read bridge and package exports are the only cross-owner surface', () => {
    expect(read('public/native-quality-read.ts')).toContain('export {nativeQualityReadSql,nativeQualityLock} from "@erpx/quality-server/adapters/native-quality-read";');
    expect(read('public/purchase-sources.ts')).toBe('export {qualityPurchaseSourceReadLocks} from "@erpx/quality-server/adapters/purchase-sources";\n');
    const pkg = repoRead('modules/quality/server/package.json');
    expect(pkg).toContain('"./adapters/native-quality-read": "./src/adapters/native-quality-read.ts"');
    expect(pkg).toContain('"./public/native-quality-read": "./src/public/native-quality-read.ts"');
  });
});

