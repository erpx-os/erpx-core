import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { foreignBillReceiptWitness, sourceVisible } from '../../../modules/procurement/server/src/adapters/read-tail-r25';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url), 'utf8',
);

describe('Procurement read-tail r25 parameterized family dedupe', () => {
  test('sourceScopeExists is retired (lane 168): every caller plans in Rust', () => {
    expect(src('read-tail-r25.ts')).not.toContain('sourceScopeExists');
    expect(src('record-purchases.ts')).toContain('procurement_rd_record_rfq_scoped');
    expect(src('attachment-purchases.ts')).toContain('procurement_rd_record_rfq_scoped');
  });

  test('sourceVisible renders both original company/scope visibility witnesses', () => {
    expect(sourceVisible('procurement_rfqs', 'procurement_source', '${id}', '${company}', '${rfq.where}')).toBe(
      'EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id=${id} AND procurement_source.company_id=${company} AND ${rfq.where})',
    );
    expect(sourceVisible('procurement_bill_matches', 'procurement_bill_source', '${id}', '${company}', '${bill.where}')).toBe(
      'EXISTS(SELECT 1 FROM procurement_bill_matches procurement_bill_source WHERE procurement_bill_source.id=${id} AND procurement_bill_source.company_id=${company} AND ${bill.where})',
    );
  });

  test('foreignBillReceiptWitness renders the original non-foreign-receipt predicate', () => {
    const rendered = foreignBillReceiptWitness('m');
    expect(rendered).toBe(
      "NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=m.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>m.company_id OR o.party_id<>m.supplier_id OR o.currency<>m.currency))",
    );
    expect(rendered).toContain("o.kind<>'purchase'");
    expect(rendered).toContain('br.match_id=m.id');
  });

  test('callers use the helpers and keep no inline family fragments', () => {
    expect(src('record-purchases.ts')).toContain('sourceVisible("procurement_rfqs","procurement_source",id,company,rfq.where)');
    expect(src('record-purchases.ts')).toContain('sourceVisible("procurement_bill_matches","procurement_bill_source",id,company,bill.where)');
    expect(src('record-purchases.ts')).not.toContain('sourceScopeExists(bill,scope.where)');
    expect(src('record-purchases.ts')).toContain('procurement_rd_record_rfq_scoped');
    expect(src('record-purchases.ts')).toContain('procurement_rd_record_bill_denied');
    expect(src('attachment-purchases.ts')).not.toContain('sourceScopeExists(bill,authority.where)'); // authorization read reuses the record-scope kinds
    expect(src('attachment-purchases.ts')).toContain('procurement_rd_record_rfq_scoped');
    expect(src('bill-source-sql.ts')).toContain('foreignBillReceiptWitness(alias)');
    expect(src('bill-purchases.ts')).toContain('PROCUREMENT_RD_SUPPLIER_BILL_PURCHASE_IMAGE');
    expect(src('record-purchases.ts')).not.toContain('`SELECT 1 FROM ${bill?"procurement_bill_matches":"procurement_rfqs"} r WHERE r.id=? AND ${scope.where}`');
    expect(src('attachment-purchases.ts')).not.toContain('`SELECT 1 FROM ${bill?"procurement_bill_matches":"procurement_rfqs"} r WHERE r.id=? AND ${authority.where}`');
    expect(src('bill-source-sql.ts')).not.toContain('NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN');
    expect(src('bill-purchases.ts')).not.toContain('NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN');
  });

  test('no write, lock, command_receipts or r17-r24 helper was touched', () => {
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-sql.ts', import.meta.url))).toBe(false); // lane 168 retired
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r19.ts', import.meta.url))).toBe(false); // lane 186 retired tableRead
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r20.ts', import.meta.url))).toBe(false); // lane 168 retired
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r21.ts', import.meta.url))).toBe(false); // lane 168 retired
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r22.ts', import.meta.url))).toBe(false); // lane 168 retired
    expect(src('read-tail-r23.ts')).not.toContain('export const returnedWithoutReplacement ='); // retire.procurement.read-tail-r45: Rust exec kinds own the predicate
    expect(src('read-tail-r23.ts')).toContain('export const billReceiptBinding ='); // lane 147 retired r24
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
  });
});
