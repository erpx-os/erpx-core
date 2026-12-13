import { describe, expect, test, vi } from 'vitest';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));
import { evidenceHead } from '../../../modules/quality/server/src/adapters/inspection-evidence-source-sql';
import { qualityLineageSeedSql, qualityLineageStepSql } from '../../../modules/quality/server/src/adapters/quality-lineage-recursion-sql';
import { qualityLineageTerminalSql } from '../../../modules/quality/server/src/adapters/quality-lineage-terminal-sql';
import { qualityPurchaseSourceRows } from '../../../modules/quality/server/src/adapters/purchase-sources';

// retire.quality.final-head-audit (OCW928): exhaustive audit that Quality
// closes at exactly 1 irreducible canonical evidenceHead. Unlike the r41
// snapshot checks, every assertion here walks the whole
// modules/quality/server/src tree dynamically, so a future TS file owning a
// SELECT literal, a second head definition, or a new evidenceHead consumer
// fails without anyone updating a hand-maintained list.
const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const repoRoot = resolve(__dirname, '../../..');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');
const HEAD = 'adapters/inspection-evidence-source-sql.ts';
const CONSUMERS = [
  'adapters/purchase-sources.ts',
  'adapters/quality-lineage-recursion-sql.ts',
  'adapters/quality-lineage-terminal-sql.ts',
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

describe('quality final-head audit: one canonical definition', () => {
  test('exactly one evidenceHead definition exists across TS and Rust, in the owner file', () => {
    const definers = [...tsFiles, ...rsFiles].filter((f) => /export const evidenceHead =|fn evidence_head|EVIDENCE_HEAD|EvidenceHead/.test(read(f)));
    expect(definers).toEqual([HEAD]);
    const head = read(HEAD);
    expect(head).toContain('export const evidenceHead = (projection: string, from: string, tail: string) => `SELECT ${projection}${from}${tail}`;');
    expect(count(head, /SELECT /g)).toBe(1);
    // The parameterized template literal itself is unique tree-wide.
    const templateOwners = [...tsFiles, ...rsFiles].filter((f) => read(f).includes('SELECT ${projection}'));
    expect(templateOwners).toEqual([HEAD]);
  });

  test('the TS statement KPI is exactly 1 tree-wide, owned solely by the head', () => {
    expect(tsFiles.length).toBeGreaterThanOrEqual(50);
    const selectOwners = tsFiles
      .map((f) => [f, count(read(f), /SELECT /g)] as const)
      .filter(([, n]) => n > 0);
    expect(selectOwners).toEqual([[HEAD, 1]]);
    const writers = tsFiles.map((f) => count(read(f), /INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET/g));
    expect(writers).toEqual(tsFiles.map(() => 0));
    const prepares = tsFiles.map((f) => count(read(f), /\.prepare\(/g));
    expect(prepares).toEqual(tsFiles.map(() => 0));
    // No backtick-SELECT template literal anywhere except the head.
    const literalOwners = tsFiles.filter((f) => /`SELECT[\s]/.test(read(f)));
    expect(literalOwners).toEqual([HEAD]);
  });

  test('the exhaustive evidenceHead consumer set is the three known synchronous builders', () => {
    const importers = tsFiles.filter((f) => read(f).includes('inspection-evidence-source-sql') && read(f).includes('evidenceHead'));
    expect(importers).toEqual([...CONSUMERS].sort());
    let calls = 0;
    for (const f of CONSUMERS) {
      const text = read(f);
      calls += count(text, /evidenceHead\(/g);
      expect(count(text, /SELECT /g), f).toBe(0);
      expect(text, f).toContain('from "./inspection-evidence-source-sql"');
    }
    // purchase-sources final head + recursion lineageHead wrapper (seed and
    // step) + terminal head: three call expressions, four renderings.
    expect(calls).toBe(3);
    const lineageHeadOwners = tsFiles.filter((f) => read(f).includes('const lineageHead'));
    expect(lineageHeadOwners).toEqual(['adapters/quality-lineage-recursion-sql.ts']);
  });

  test('retired sibling head files stay deleted', () => {
    for (const f of [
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

describe('quality final-head audit: byte parity of every rendering', () => {
  const arms: Array<{ name: string; sql: string; before: string; digest: string }> = [
    {
      name: 'lineage seed (purchase-sources fragment)',
      sql: qualityLineageSeedSql('id hold_id,id root_id', 'inventory_quality_holds'),
      before: 'SELECT id hold_id,id root_id,0 depth FROM inventory_quality_holds',
      digest: 'ff7dbe771cf290c6e351789ce29ed6c986070867f851cfb6a6473c9deacb1c11',
    },
    {
      name: 'lineage step (purchase-sources fragment)',
      sql: qualityLineageStepSql('walk.hold_id,parent.id', 'walk'),
      before: 'SELECT walk.hold_id,parent.id,walk.depth+1 FROM lineage walk',
      digest: 'efd1abdd2b0975be75856675c392314b2fa7169a9362e781e5d4064e6656133a',
    },
    {
      name: 'lineage terminal (purchase-sources fragment)',
      sql: qualityLineageTerminalSql('DISTINCT ON(hold_id) hold_id,root_id', 'ORDER BY hold_id,depth DESC'),
      before: 'SELECT DISTINCT ON(hold_id) hold_id,root_id FROM lineage ORDER BY hold_id,depth DESC',
      digest: '813da2a9643c5aa8f439b34ee5b8eff1e47132e8280c03a1bf7354189ea1e735',
    },
    {
      name: 'generic point-read head',
      sql: evidenceHead('*', ' FROM inventory_quality_holds', ''),
      before: 'SELECT * FROM inventory_quality_holds',
      digest: '59a99c9d8dde215add6f60795d76960e3bcc88825213e5968b39524a7a1db73c',
    },
  ];

  test.each(arms)('$name reproduces the pre-dedupe inline rendering byte-for-byte', ({ sql, before, digest }) => {
    expect(sql).toBe(before);
    expect(sha(sql)).toBe(digest);
    expect(sql).not.toContain('?');
    expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('qualityPurchaseSourceRows composes all four renderings with no bind', () => {
    expect(qualityPurchaseSourceRows.startsWith('WITH RECURSIVE lineage AS (\n ')).toBe(true);
    for (const { before } of arms.slice(0, 3)) expect(qualityPurchaseSourceRows).toContain(before);
    expect(qualityPurchaseSourceRows).toContain('\n SELECT h.id,h.company_id,h.branch_id,h.warehouse_id,h.product_id,h.lot_id,root.id root_id,');
    expect(qualityPurchaseSourceRows.endsWith("AND ((origin.kind='receipt' AND root.source_type='goods_receipt') OR (origin.kind='customer-return' AND root.source_type='customer_return' AND origin.source_id=root.source_id AND origin.created_by=root.created_by))")).toBe(true);
    expect(qualityPurchaseSourceRows).not.toContain('?');
    // Digest captured at 03e973982144289e49104575516e9f3d37cce609 and
    // reverified unchanged at 22b4a75841196780f9bae1ea250b05e6ac34ccc0 (no
    // quality-path diff between them); r26 pins the same string to its
    // pre-dedupe oracle.
    expect(sha(qualityPurchaseSourceRows)).toBe('f161074e50938ee151471ba5e865d661e8e6dd9cb9017ff563d4eeea283f3c71');
  });
});

describe('quality final-head audit: why the head is irreducible', () => {
  test('the native registry is a closed allow-list, not a generic head template', () => {
    const registry = read('adapters/native_quality_read_sql.rs');
    expect(registry).toContain("pub fn plan_statement(kind: &str) -> Option<&'static QualityReadStatement>");
    expect(registry).toContain("pub fn data_statement(kind: &str) -> Option<&'static QualityReadStatement>");
    expect(registry).not.toContain('evidenceHead');
    expect(registry).not.toContain('SELECT ${projection}');
    expect(registry).not.toContain('caller_sql');
    const http = read('adapters/quality_http.rs');
    expect(http).toContain('native_quality_read_sql::plan_statement(kind)');
    expect(http).toContain('values.len() != plan.bind_count');
  });

  test('the fixed purchase-source-rows successor kind is byte-identical to the TS const', () => {
    // Owner-side staged piece (R7T8W18): the registry gains one fixed,
    // bind-free plan kind whose statement is exactly the rendered
    // qualityPurchaseSourceRows. It is not a generic head: no caller fragment
    // crosses the wire (kind + zero values only, quality_http bind check).
    // No TS caller uses it yet; the synchronous const stays live until the
    // inventory quality-count consumer migrates off it (outside this task).
    const registry = read('adapters/native_quality_read_sql.rs');
    const match = registry.match(/pub const RD_PURCHASE_SOURCE_ROWS: &str = "quality_rd_purchase_source_rows";\nconst SQL_PURCHASE_SOURCE_ROWS: &str = r#"([\s\S]*?)"#;/);
    expect(match, 'SQL_PURCHASE_SOURCE_ROWS literal').not.toBeNull();
    expect(match![1]).toBe(qualityPurchaseSourceRows);
    expect(sha(match![1])).toBe('f161074e50938ee151471ba5e865d661e8e6dd9cb9017ff563d4eeea283f3c71');
    expect(registry).toContain('RD_PURCHASE_SOURCE_ROWS => Some(&READ_PURCHASE_SOURCE_ROWS),');
    expect(registry).toContain('const READ_PURCHASE_SOURCE_ROWS: QualityReadStatement = QualityReadStatement {\n    kind: RD_PURCHASE_SOURCE_ROWS,\n    sql: SQL_PURCHASE_SOURCE_ROWS,\n    bind_count: 0,\n};');
    const dataFn = registry.slice(registry.indexOf('pub fn data_statement'), registry.indexOf('#[cfg(test)]'));
    expect(dataFn).not.toContain('PURCHASE_SOURCE_ROWS');
  });

  test('the synchronous exported string and its retained consumers stay pinned', () => {
    // evidenceHead is expanded synchronously inside an exported const string;
    // the async native HTTP transport cannot replace it without migrating
    // every consumer below (none of which is in OCW928 allowed paths).
    expect(read('adapters/purchase-sources.ts')).toContain('export const qualityPurchaseSourceRows=');
    expect(read('public/purchase-sources.ts')).toContain('export {qualityPurchaseSourceRows,qualityPurchaseSourceReadLocks} from "@erpx/quality-server/adapters/purchase-sources"');
    const inventory = repoRead('modules/inventory/server/src/adapters/quality-count-purchases.ts');
    expect(inventory).toContain('import {qualityPurchaseSourceRows} from "@erpx/quality-server/public/purchase-sources"');
    expect(inventory).toContain('JOIN (${qualityPurchaseSourceRows}) source');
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
    // No TS file executes SQL directly; planning goes through the bridge.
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

  test('the retained-live sync surfaces stay explicitly classified', () => {
    // Purchase-source rows: Rust plan kind is byte-identical (asserted above);
    // the TS const stays only for the cross-owner inventory JOIN consumer.
    const inventory = repoRead('modules/inventory/server/src/adapters/quality-count-purchases.ts');
    expect(inventory).toContain('JOIN (${qualityPurchaseSourceRows}) source');
    // Lock plans: one JSON contract shared by the Rust include_str! registry
    // and the synchronous TS contract bridge; never a second copy.
    const lockRegistry = read('adapters/native_quality_lock_sql.rs');
    expect(lockRegistry).toContain('include_str!("quality-lock-plans.json")');
    expect(read('adapters/native-quality-lock.ts')).toContain('from "./quality-lock-plans.json"');
  });
});
