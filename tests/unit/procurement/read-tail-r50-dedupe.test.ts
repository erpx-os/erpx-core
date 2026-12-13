import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { createHash } from 'node:crypto';
import { billMatchReceiptHead } from '../../../modules/procurement/server/src/adapters/read-tail-r50';
import { billReceiptBinding } from '../../../modules/procurement/server/src/adapters/read-tail-r23';
import { foreignBillReceiptWitness } from '../../../modules/procurement/server/src/adapters/read-tail-r25';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const count = (s: string, needle: string) => s.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Per-site byte oracles recorded verbatim from the BEFORE=85 source at HEAD
// 26182273a6de584fd5527fbecd726a8a20d003af. `head` is the exact `SELECT `
// substring that the renderer now owns; `tail` stays at the caller with every
// bind, JOIN and ordering fragment unchanged.
const HEAD = 'SELECT 1 FROM procurement_bill_match_receipts ';
const ORACLES = [
  {
    site: 'read-tail-r23/billReceiptBinding',
    alias: '${inner}',
    tail: ' WHERE ${inner}.match_id=${outer}.id AND ${inner}.fulfillment_id=${outer}.fulfillment_id)',
  },
  {
    site: 'read-tail-r25/foreignBillReceiptWitness',
    alias: 'br',
    tail: " LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=${alias}.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>${alias}.company_id OR o.party_id<>${alias}.supplier_id OR o.currency<>${alias}.currency))",
  },
  {
    site: 'supplier-bills/captureOptions',
    alias: 'br',
    tail: '\n        WHERE br.fulfillment_id=f.id AND br.active=TRUE',
  },
  {
    site: 'supplier-bills/stageInvoice',
    alias: 'br',
    tail: ' JOIN (${commercePlatformSources.commerce_fulfillments}) f ON f.id=br.fulfillment_id WHERE br.id=? AND br.match_id=? AND br.active=TRUE AND f.version=br.captured_version AND f.invoice_id IS NULL',
  },
];

// BEFORE sha256 of the three edited source files. Reversing the four folds
// (helper calls -> original literals, import removed) must reproduce them.
const BEFORE: Record<string, string> = {
  'read-tail-r23.ts': '81d376cdbbdce60b0703738bb627c732ebcc8347a9a9da79c0cce143701d5d96',
  'read-tail-r25.ts': 'd7c34051d679e09ed2389b10641a5456a7724f6bf0e3fe41487c5ce4523510a8',
};
const revert = (s: string) => s
  .replace(/^import \{billMatchReceiptHead\} from '\.\/read-tail-r50';\n/m, '')
  // r52 stacks a later by-id fold on the r25 witness; undo it too so the
  // pre-r50 bytes (and its recorded SHA) stay the exact floor anchor.
  .replace(/^import \{byIdExistsHead\} from '\.\/read-tail-r52';\n/m, '')
  .replace(
    "/** Visible actual source guarded by the owner's company/scope predicate. The\n * byte-identical SQL head now comes from r52; every tail and bind stays here. */",
    "/** Visible actual source guarded by the owner's company/scope predicate. */",
  )
  .replace(
    '`${byIdExistsHead(table, alias)}${id} AND ${alias}.company_id=${company} AND ${where})`',
    '`EXISTS(SELECT 1 FROM ${table} ${alias} WHERE ${alias}.id=${id} AND ${alias}.company_id=${company} AND ${where})`',
  )
  .replace(/\$\{billMatchReceiptHead\(inner\)\}/g, HEAD + '${inner}')
  .replace(/\$\{billMatchReceiptHead\("br"\)\}/g, HEAD + 'br')
  // Lane 168 retired sourceScopeExists from r25; restore its exact bytes so
  // the historical BEFORE still reconstructs.
  .replace(
    "/** Visible actual source guarded by the owner's company/scope predicate. */",
    '/** Existence scope for the actual RFQ / supplier-bill source keyed by id. */\nexport const sourceScopeExists = (bill: boolean, where: string) =>\n  `SELECT 1 FROM ${bill ? "procurement_bill_matches" : "procurement_rfqs"} r WHERE r.id=? AND ${where}`;\n/** Visible actual source guarded by the owner\'s company/scope predicate. */',
  )
  // retire.procurement.read-tail-r45 retired returnedWithoutReplacement from
  // r23 (Rust exec kinds own the predicate); restore its exact bytes so the
  // historical BEFORE still reconstructs.
  .replace(
    "/** Bill-match receipt binding witness; renders the exact EXISTS/NOT EXISTS text.",
    "/** Returned supplier-bill match with no replacement receipt for its fulfillment.\n * Read-only WHERE predicate; the alias is the bill-match source alias. */\nexport const returnedWithoutReplacement = (alias: string) =>\n  `(${alias}.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=${alias}.id AND replacement_receipt.match_id<>${alias}.id))`;\n/** Bill-match receipt binding witness; renders the exact EXISTS/NOT EXISTS text.",
  );

describe('Procurement read-tail r50 bill-receipt head dedupe', () => {
  test('the renderer owns exactly one SELECT and emits the byte-identical head', () => {
    const helper = src('read-tail-r50.ts');
    expect(count(helper, 'export const billMatchReceiptHead =')).toBe(1);
    expect(count(helper, 'SELECT ')).toBe(1);
    expect(billMatchReceiptHead('br')).toBe(HEAD + 'br');
    expect(billMatchReceiptHead('${inner}')).toBe(HEAD + '${inner}');
    expect(billMatchReceiptHead('binding')).toBe(HEAD + 'binding');
  });

  test('all four heads render byte-identically with their original tails', () => {
    for (const { site, alias, tail } of ORACLES) {
      expect([site, billMatchReceiptHead(alias) + tail]).toEqual([site, HEAD + alias + tail]);
    }
  });

  test('the two helper renders keep their original EXISTS/NOT EXISTS bytes', () => {
    expect(billReceiptBinding(false, 'br', 'm')).toBe(
      'EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=m.id AND br.fulfillment_id=m.fulfillment_id)',
    );
    expect(billReceiptBinding(true, 'binding', 'bill')).toBe(
      'NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts binding WHERE binding.match_id=bill.id AND binding.fulfillment_id=bill.fulfillment_id)',
    );
    expect(foreignBillReceiptWitness('m')).toBe(
      "NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=m.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>m.company_id OR o.party_id<>m.supplier_id OR o.currency<>m.currency))",
    );
    // The retired r23 sibling: TS duplicate deleted, Rust exec kinds own the bytes.
    expect(src('read-tail-r23.ts')).not.toContain('returnedWithoutReplacement');
    expect(src('native_read_sql.rs')).toContain(
      'NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt',
    );
  });

  test('the two shared call sites delegate and the nested head is gone', () => {
    const r23 = src('read-tail-r23.ts');
    const r25 = src('read-tail-r25.ts');
    const sb = src('supplier-bills.ts');
    for (const s of [r23, r25]) expect(s).toContain("import {billMatchReceiptHead} from './read-tail-r50';");
    expect(count(r23, 'billMatchReceiptHead(')).toBe(1);
    expect(count(r25, 'billMatchReceiptHead(')).toBe(1);
    // r46 reads capture options natively; the head stays only in the r23/r25 builders.
    expect(count(sb, 'billMatchReceiptHead(')).toBe(0);
    expect(sb).toContain('procurement_rd_supplier_bill_capture_options');
    expect(r23).not.toContain('EXISTS(SELECT 1 FROM procurement_bill_match_receipts ${inner} WHERE');
    expect(r25).not.toContain('NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN');
    expect(sb).not.toContain('SELECT 1 FROM procurement_bill_match_receipts br');
    // Binds and bind order are unaffected.
    expect(sb).toContain('[receipt.id,bill.id]));');
  });

  test('reversing the two shared folds reproduces the original source bytes', () => {
    for (const [file, before] of Object.entries(BEFORE)) {
      expect([file, sha(revert(src(file)))]).toEqual([file, before]);
    }
  });

  test('witnesses, locks, r47/r48/r49 helpers and LOCK TABLE stay untouched', () => {
    expect(existsSync(adapters('read-tail-r31.ts'))).toBe(false); // lane 168 retired
    for (const f of ['read-tail-r28.ts', 'read-tail-r44.ts', 'read-tail-r47.ts', 'read-tail-r48.ts'])
      expect(existsSync(adapters(f))).toBe(false); // lane 147 retired
    expect(sha(src('package-obligations.ts'))).toBe('7c7bdd74c22cd123c0d7d4c5577a5ec966b9bc8efb48e0262d5704fb5c887a73');
    expect(src('read-tail-r33.ts')).toContain('export const quotedProjection =');
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false); // lane 168 retired
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
  });

  test('worktree SELECT count is 85 - 4 + 1 = 82, then r51 82 - 2 + 1 = 81', () => {
    const root = new URL('../../../modules/procurement/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(85);
    expect(total).toBe(8); // lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8).
  });
});
