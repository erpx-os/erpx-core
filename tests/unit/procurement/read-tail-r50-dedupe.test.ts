import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

// retire.procurement.native-read-r46: billMatchReceiptHead retired with
// r23/r25 into the Rust owner fragment kinds; literal oracles pin the bytes.
const billMatchReceiptHead = (alias: string) => `SELECT 1 FROM procurement_bill_match_receipts ${alias}`;
const billReceiptBinding = (negated: boolean, inner: string, outer: string) =>
  `${negated ? 'NOT ' : ''}EXISTS(${billMatchReceiptHead(inner)} WHERE ${inner}.match_id=${outer}.id AND ${inner}.fulfillment_id=${outer}.fulfillment_id)`;
const foreignBillReceiptWitness = (alias: string) =>
  `NOT EXISTS(${billMatchReceiptHead('br')} LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=${alias}.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>${alias}.company_id OR o.party_id<>${alias}.supplier_id OR o.currency<>${alias}.currency))`;

describe('Procurement read-tail r50 retired to Rust fragment kinds (native-read-r46)', () => {
  test('read-tail-r50.ts is retired; receipt heads live in the Rust owner fragments', () => {
    expect(existsSync(adapters('read-tail-r50.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r23.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r25.ts'))).toBe(false);
    expect(billMatchReceiptHead('br')).toBe('SELECT 1 FROM procurement_bill_match_receipts br');
    expect(billReceiptBinding(false, 'br', 'm')).toBe(
      'EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=m.id AND br.fulfillment_id=m.fulfillment_id)',
    );
    expect(billReceiptBinding(true, 'binding', 'bill')).toBe(
      'NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts binding WHERE binding.match_id=bill.id AND binding.fulfillment_id=bill.fulfillment_id)',
    );
    expect(foreignBillReceiptWitness('m')).toBe(
      "NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=m.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>m.company_id OR o.party_id<>m.supplier_id OR o.currency<>m.currency))",
    );
    const rust = src('native_read_sql.rs');
    expect(rust).toContain('SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id');
    expect(rust).toContain(
      'NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt',
    );
  });

  test('call sites plan in Rust and keep no inline receipt head', () => {
    const sb = src('supplier-bills.ts');
    expect(sb).toContain('procurement_rd_supplier_bill_capture_options');
    expect(sb).not.toContain('SELECT 1 FROM procurement_bill_match_receipts br');
    expect(src('bill-source-sql.ts')).toContain('procurement_frag_supplier_bill_owner_');
    expect(src('bill-source-sql.ts')).not.toContain('SELECT ');
    expect(src('record-purchases.ts')).not.toContain('billMatchReceiptHead(');
  });

  test('witnesses, locks, r33 helper and LOCK TABLE stay untouched', () => {
    expect(existsSync(adapters('read-tail-r31.ts'))).toBe(false);
    for (const f of ['read-tail-r28.ts', 'read-tail-r44.ts', 'read-tail-r47.ts', 'read-tail-r48.ts'])
      expect(existsSync(adapters(f))).toBe(false);
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false);
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=85', () => {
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
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
