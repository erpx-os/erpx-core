import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const norm = (s: string) => s.replace(/\s+/g, ' ');

// retire.procurement.native-read-r46: billReceiptBinding retired to the Rust
// owner fragment kinds; literal oracle pins the exact rendered bytes.
const billMatchReceiptHead = (alias: string) => `SELECT 1 FROM procurement_bill_match_receipts ${alias}`;
const billReceiptBinding = (negated: boolean, inner: string, outer: string) =>
  `${negated ? 'NOT ' : ''}EXISTS(${billMatchReceiptHead(inner)} WHERE ${inner}.match_id=${outer}.id AND ${inner}.fulfillment_id=${outer}.fulfillment_id)`;

describe('Procurement read-tail r23 retired to Rust fragment kinds (native-read-r46)', () => {
  test('read-tail-r23.ts is retired; the binding bytes live in the Rust owner fragment', () => {
    expect(existsSync(adapters('read-tail-r23.ts'))).toBe(false);
    expect(billReceiptBinding(false, 'br', 'm')).toBe(
      'EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=m.id AND br.fulfillment_id=m.fulfillment_id)',
    );
    expect(billReceiptBinding(true, 'binding', 'bill')).toBe(
      'NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts binding WHERE binding.match_id=bill.id AND binding.fulfillment_id=bill.fulfillment_id)',
    );
    const rust = src('native_read_sql.rs');
    expect(rust).toContain('procurement_frag_supplier_bill_owner_r');
    expect(rust).toContain(
      'EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=r.id AND br.fulfillment_id=r.fulfillment_id)',
    );
    expect(rust).toContain(
      "(latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))",
    );
  });

  test('callers plan the fragment in Rust and keep no inline binding bytes', () => {
    expect(src('executive-main-evidence-sources.ts')).not.toContain('returnedWithoutReplacement("latest")');
    expect(src('executive-metric-projections.ts')).toContain('procurement_rd_exec_metric_invoice_match_exceptions_default');
    expect(src('bill-source-sql.ts')).toContain('procurement_frag_bill_');
    expect(src('bill-source-sql.ts')).not.toContain('billReceiptBinding');
    expect(src('bill-source-sql.ts')).not.toContain('br.match_id=${alias}.id AND br.fulfillment_id=${alias}.fulfillment_id)');
    expect(src('record-purchases.ts')).toContain('supplierBillFragment(alias');
    expect(src('record-purchases.ts')).not.toContain('supplierBillOwnerPredicate');
    expect(src('bill-purchases.ts')).toContain('procurement_rd_supplier_bill_purchase_image');
    expect(src('package-obligations.ts')).not.toContain('billReceiptBinding(true,"binding","bill")');
    expect(src('package-obligations.ts')).toContain('procurement_rd_supply_package_obligations');
    expect(norm(src('executive-main-evidence-sources.ts'))).not.toContain(norm('returned_receipt JOIN procurement_bill_match_receipts replacement_receipt'));
  });

  test('no write, lock, command_receipts or r33 helper was touched', () => {
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r20.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=145', () => {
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
    expect(total).toBeLessThan(145);
    expect(total).toBe(0); // R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
