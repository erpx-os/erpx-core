import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { billReceiptBinding } from '../../../modules/procurement/server/src/adapters/read-tail-r23';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url), 'utf8',
);
const norm = (s: string) => s.replace(/\s+/g, ' ');

describe('Procurement read-tail r23 parameterized family dedupe', () => {
  test('returnedWithoutReplacement TS duplicate is retired; Rust exec kinds own the exact predicate', () => {
    expect(src('read-tail-r23.ts')).not.toContain('returnedWithoutReplacement');
    expect(src('native_read_sql.rs')).toContain(
      "(latest.status='returned' AND NOT EXISTS( SELECT 1 FROM procurement_bill_match_receipts returned_receipt JOIN procurement_bill_match_receipts replacement_receipt ON replacement_receipt.fulfillment_id=returned_receipt.fulfillment_id AND replacement_receipt.active=TRUE WHERE returned_receipt.match_id=latest.id AND replacement_receipt.match_id<>latest.id))",
    );
  });

  test('billReceiptBinding renders each original EXISTS/NOT EXISTS literal byte-identically', () => {
    expect(billReceiptBinding(false, 'br', 'm')).toBe(
      'EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=m.id AND br.fulfillment_id=m.fulfillment_id)',
    );
    expect(billReceiptBinding(false, 'br', '${alias}')).toBe(
      'EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=${alias}.id AND br.fulfillment_id=${alias}.fulfillment_id)',
    );
    expect(billReceiptBinding(true, 'binding', 'bill')).toBe(
      'NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts binding WHERE binding.match_id=bill.id AND binding.fulfillment_id=bill.fulfillment_id)',
    );
  });

  test('callers use the helpers and keep no inline family fragments', () => {
    expect(src('executive-main-evidence-sources.ts')).not.toContain('returnedWithoutReplacement("latest")'); // evidence kinds now plan in Rust; only binds stay in TS
    expect(src('executive-metric-projections.ts')).not.toContain('returnedWithoutReplacement("latest")'); // metric now plans in Rust
    expect(src('executive-metric-projections.ts')).toContain('procurement_rd_exec_metric_invoice_match_exceptions_default');
    expect(src('bill-source-sql.ts')).toContain('billReceiptBinding(false,"br",alias)');
    expect(src('bill-purchases.ts')).toContain('procurement_rd_supplier_bill_purchase_image');
    expect(src('package-obligations.ts')).not.toContain('billReceiptBinding(true,"binding","bill")'); // supplier-bill branch now plans in Rust
    expect(src('package-obligations.ts')).toContain('procurement_rd_supply_package_obligations');
    expect(norm(src('executive-main-evidence-sources.ts'))).not.toContain(norm('returned_receipt JOIN procurement_bill_match_receipts replacement_receipt'));
    expect(norm(src('executive-metric-projections.ts'))).not.toContain(norm('returned_receipt JOIN procurement_bill_match_receipts replacement_receipt'));
    expect(src('bill-source-sql.ts')).not.toContain('br.match_id=${alias}.id AND br.fulfillment_id=${alias}.fulfillment_id)');
    expect(src('bill-purchases.ts')).not.toContain('br.match_id=m.id AND br.fulfillment_id=m.fulfillment_id)');
    expect(src('package-obligations.ts')).not.toContain('binding.match_id=bill.id AND binding.fulfillment_id=bill.fulfillment_id');
  });

  test('no write, lock, command_receipts or r17-r22 helper was touched', () => {
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-sql.ts', import.meta.url))).toBe(false); // lane 168 retired
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r20.ts', import.meta.url))).toBe(false); // lane 168 retired
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/command-source.ts', import.meta.url))).toBe(false); // lane 254 retired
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
  });
});
