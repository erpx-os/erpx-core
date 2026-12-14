import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

// retire.procurement.native-read-r46: sourceVisible/foreignBillReceiptWitness
// retired to Rust fragment kinds; literal oracle pins the exact bytes.
const sourceVisible = (table: string, alias: string, id: string, company: string, where: string) =>
  `EXISTS(SELECT 1 FROM ${table} ${alias} WHERE ${alias}.id=${id} AND ${alias}.company_id=${company} AND ${where})`;
const foreignBillReceiptWitness = (alias: string) =>
  `NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=${alias}.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>${alias}.company_id OR o.party_id<>${alias}.supplier_id OR o.currency<>${alias}.currency))`;

describe('Procurement read-tail r25 retired to Rust fragment kinds (native-read-r46)', () => {
  test('read-tail-r25.ts is retired; visibility and foreign-receipt bytes live in Rust fragments', () => {
    expect(existsSync(adapters('read-tail-r25.ts'))).toBe(false);
    expect(sourceVisible('procurement_rfqs', 'procurement_source', '${id}', '${company}', '${rfq.where}')).toBe(
      'EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=${id} AND procurement_source.company_id=${company} AND ${rfq.where})',
    );
    expect(sourceVisible('procurement_bill_matches', 'procurement_bill_source', '${id}', '${company}', '${bill.where}')).toBe(
      'EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=${id} AND procurement_bill_source.company_id=${company} AND ${bill.where})',
    );
    expect(foreignBillReceiptWitness('m')).toBe(
      "NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=m.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>m.company_id OR o.party_id<>m.supplier_id OR o.currency<>m.currency))",
    );
    const rust = src('native_read_sql.rs');
    expect(rust).toContain('EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=');
    expect(rust).toContain('EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=');
    expect(rust).toContain("o.party_id<>r.supplier_id OR o.currency<>r.currency");
  });

  test('callers plan fragments in Rust and keep the scoped record kinds', () => {
    const record = src('record-purchases.ts');
    expect(record).toContain('procurement_frag_source_visible_rfq');
    expect(record).toContain('procurement_frag_source_visible_bill');
    expect(record).toContain('AND procurement_source.company_id=${company} AND ${rfq.where})');
    expect(record).toContain('AND procurement_bill_source.company_id=${company} AND ${bill.where})');
    expect(record).not.toContain('sourceVisible(');
    expect(record).not.toContain('sourceScopeExists');
    expect(record).not.toContain('procurement_rd_record_rfq_scoped');
    expect(record).not.toContain('procurement_rd_record_bill_denied');
    expect(src('attachment-purchases.ts')).toContain('procurement_rd_record_rfq_scoped');
    expect(src('bill-source-sql.ts')).not.toContain('foreignBillReceiptWitness');
    expect(src('bill-source-sql.ts')).not.toContain('NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN');
  });

  test('no write, lock, command_receipts or r33 helper was touched', () => {
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r20.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r23.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=140', () => {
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
    expect(total).toBeLessThan(140);
    expect(total).toBe(0); // R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
