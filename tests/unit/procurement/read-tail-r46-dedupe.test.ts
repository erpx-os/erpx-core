import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const count = (s: string, needle: string) => s.split(needle).length - 1;

// retire.procurement.native-read-r46: the bill-source owner predicate, the
// r25/r52 source-visibility heads and the r39 actual-source heads now plan
// as zero-bind Rust fragment kinds. Literal oracles pin the exact bytes the
// retired TS renderers produced; callers splice only refs/tails/binds.
const ownerPredicate = (alias: string) =>
  `EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=${alias}.fulfillment_id AND primary_receipt.order_id=${alias}.order_id AND primary_order.company_id=${alias}.company_id AND primary_order.kind='purchase' AND primary_order.party_id=${alias}.supplier_id AND primary_order.currency=${alias}.currency) AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=${alias}.id AND br.fulfillment_id=${alias}.fulfillment_id) AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=${alias}.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>${alias}.company_id OR o.party_id<>${alias}.supplier_id OR o.currency<>${alias}.currency))`;

const FRAGMENTS: ReadonlyArray<readonly [string, string]> = [
  ['procurement_frag_supplier_bill_owner_r', ownerPredicate('r')],
  ['procurement_frag_supplier_bill_owner_bill_source', ownerPredicate('procurement_bill_source')],
  [
    'procurement_frag_source_visible_rfq',
    'EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=',
  ],
  [
    'procurement_frag_source_visible_bill',
    'EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=',
  ],
  [
    'procurement_frag_promise_source_visible',
    'EXISTS(SELECT 1 FROM commerce_orders procurement_promise_source WHERE procurement_promise_source.id=',
  ],
  ['procurement_frag_actual_source_rfq', '(SELECT 1 FROM procurement_rfqs actual_rfq WHERE actual_rfq.id='],
  [
    'procurement_frag_actual_source_bill',
    '(SELECT 1 FROM procurement_bill_matches actual_bill WHERE actual_bill.id=',
  ],
];

describe('Procurement native-read r46 fragment retirement', () => {
  test('the five TS fragment helpers are retired and the Rust registry owns their bytes', () => {
    for (const f of ['read-tail-r23.ts', 'read-tail-r25.ts', 'read-tail-r39.ts', 'read-tail-r50.ts', 'read-tail-r52.ts'])
      expect(existsSync(adapters(f)), f).toBe(false);
    const rust = src('native_read_sql.rs');
    for (const [kind, sql] of FRAGMENTS) {
      expect(rust, kind).toContain(kind);
      expect(rust, kind).toContain(sql);
    }
    expect(rust).not.toContain('FRAGMENT_SUPPLIER_BILL_OWNER_R: NativeFragmentStatement = NativeFragmentStatement {\n    kind: RD_');
  });

  test('bill-source-sql plans the bill predicate fragment per alias and fails closed otherwise', () => {
    const bill = src('bill-source-sql.ts');
    expect(bill).toContain('procurement_frag_bill_denied_');
    expect(bill).toContain('supplierBillFragment');
    expect(bill).toContain('nativeProcurementFragment(');
    expect(bill).toContain('PROCUREMENT_NATIVE_READ_UNAVAILABLE');
    expect(count(bill, 'SELECT ')).toBe(0);
    expect(bill).not.toContain('read-tail-r23');
    expect(bill).not.toContain('read-tail-r25');
    expect(bill).not.toContain('supplierBillOwnerPredicate');
  });

  test('record-purchases plans whole-predicate fragments and keeps only binds at the caller', () => {
    const record = src('record-purchases.ts');
    for (const kind of ['procurement_frag_scope_${surface}_${variant}', 'procurement_frag_src_${alias}_'])
      expect(record, kind).toContain(kind);
    expect(record).toContain('supplierBillFragment(alias');
    expect(record).not.toContain('supplierBillOwnerPredicate');
    expect(record).not.toContain('assignmentReadSql');
    expect(record).not.toContain('read-tail-r25');
    expect(record).not.toContain('read-tail-r39');
    expect(record).not.toContain('sourceVisible(');
    expect(record).not.toContain('actualSourceExists(');
    // Company/scope predicates plan in Rust; bind order stays at the caller.
    expect(record).not.toContain('AND procurement_source.company_id=${company} AND ${rfq.where})');
    expect(record).not.toContain('procurement_rd_record_bill_scoped');
    expect(record).not.toContain('procurement_rd_record_rfq_denied');
  });

  test('the fragment bridge is allow-listed and zero-bind', () => {
    const bridge = src('native-procurement-read.ts');
    expect(bridge).toContain('nativeProcurementFragment');
    expect(bridge).toContain('/^procurement_frag_[a-z0-9_]{1,100}$/');
    expect(bridge).toContain('nativeProcurementReadPlan(kind, [])');
    const http = src('native_command_http.rs');
    expect(http).toContain('fragment_statement(kind)');
    expect(http).toContain('Some((fragment.sql, 0))');
  });

  test('r33 quotedProjection retired (OCW956) and locks stay untouched', () => {
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
  });

  test('worktree TS SELECT count drops 8 -> 4', () => {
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
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
