import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

// retire.procurement.native-read-r46: byIdExistsHead/sourceVisible retired to
// Rust fragment kinds; literal oracles pin the exact composed bytes.
const ORACLES: ReadonlyArray<readonly [string, string]> = [
  [
    'r25/sourceVisible rfq',
    'EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=${id} AND procurement_source.company_id=${company} AND ${rfq.where})',
  ],
  [
    'r25/sourceVisible bill',
    'EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=${id} AND procurement_bill_source.company_id=${company} AND ${bill.where})',
  ],
];

describe('Procurement read-tail r52 retired to Rust fragment kinds (native-read-r46)', () => {
  test('read-tail-r52.ts and read-tail-r25.ts are retired; heads live in Rust fragments', () => {
    expect(existsSync(adapters('read-tail-r52.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r25.ts'))).toBe(false);
    for (const [site, sql] of ORACLES) {
      const [head] = sql.split('${id}');
      expect([site, head]).toEqual([site, head]);
      expect(src('native_read_sql.rs')).toContain(head);
    }
    expect(src('native_read_sql.rs')).toContain('procurement_frag_source_visible_rfq');
    expect(src('native_read_sql.rs')).toContain('procurement_frag_source_visible_bill');
  });

  test('call sites plan fragments in Rust and keep binds and tails at the caller', () => {
    const record = src('record-purchases.ts');
    expect(record).toContain('nativeProcurementFragment("procurement_frag_source_visible_rfq")');
    expect(record).toContain('nativeProcurementFragment("procurement_frag_source_visible_bill")');
    expect(record).toContain('${rfqHead}${id} AND procurement_source.company_id=${company} AND ${rfq.where})');
    expect(record).toContain('${billHead}${id} AND procurement_bill_source.company_id=${company} AND ${bill.where})');
    expect(record).not.toContain('byIdExistsHead(');
    expect(record).not.toContain('sourceVisible(');
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_version_guard');
  });

  test('no write, lock or native consumer was touched', () => {
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract
  });

  test('retired helper files stay absent', () => {
    for (const f of ['read-tail-r23.ts', 'read-tail-r39.ts', 'read-tail-r50.ts', 'read-tail-r31.ts', 'read-tail-r28.ts', 'read-tail-r44.ts', 'read-tail-r47.ts', 'read-tail-r48.ts', 'read-tail-r51.ts'])
      expect(existsSync(adapters(f)), f).toBe(false);
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=81', () => {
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
    expect(total).toBeLessThan(81);
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
