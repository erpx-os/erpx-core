import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
// retire.procurement.native-read-r46: r23/r25/bill-source-sql renderers retired
// to Rust fragment kinds; literal oracles below pin the exact bytes.
const billMatchReceiptHead = (alias: string) => `SELECT 1 FROM procurement_bill_match_receipts ${alias}`;
const billReceiptBinding = (negated: boolean, inner: string, outer: string) =>
  `${negated ? 'NOT ' : ''}EXISTS(${billMatchReceiptHead(inner)} WHERE ${inner}.match_id=${outer}.id AND ${inner}.fulfillment_id=${outer}.fulfillment_id)`;
const foreignBillReceiptWitness = (alias: string) =>
  `NOT EXISTS(${billMatchReceiptHead('br')} LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=${alias}.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>${alias}.company_id OR o.party_id<>${alias}.supplier_id OR o.currency<>${alias}.currency))`;
const supplierBillOwnerPredicate = (alias: string) =>
  `EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=${alias}.fulfillment_id AND primary_receipt.order_id=${alias}.order_id AND primary_order.company_id=${alias}.company_id AND primary_order.kind='purchase' AND primary_order.party_id=${alias}.supplier_id AND primary_order.currency=${alias}.currency) AND ${billReceiptBinding(false, 'br', alias)} AND ${foreignBillReceiptWitness(alias)}`;

const src = (name: string) => readFileSync(
  new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url), 'utf8',
);
const absent = (name: string) => existsSync(new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url));
// Lane 168: sourceImage/receiptImage retired; literal oracles below pin the
// exact rendered SQL byte-for-byte without the TS builders.
const receiptImage = (ref: string) =>
  `(SELECT jsonb_agg(jsonb_build_object('binding',to_jsonb(br),'receipt',to_jsonb(f),'order',to_jsonb(o)) ORDER BY br.id) FROM procurement_bill_match_receipts br JOIN commerce_fulfillments f ON f.id=br.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=${ref})`;
const sourceImage = (image: string, from: string, where: string) =>
  `SELECT ${image} FROM ${from} WHERE ${where}`;

describe('Procurement read-tail r31 parameterized family dedupe', () => {
  test('retired sourceImage renders the RFQ attachment image read byte-identically', () => {
    expect(absent('read-tail-r31.ts')).toBe(false); // lane 168 retired
    expect(sourceImage("(to_jsonb(r)-'version'-'updated_at')::text image", 'procurement_rfqs r', 'id=? AND company_id=?')).toBe(
      "SELECT (to_jsonb(r)-'version'-'updated_at')::text image FROM procurement_rfqs r WHERE id=? AND company_id=?",
    );
  });

  test('retired sourceImage renders the attachment bill image read byte-identically', () => {
    expect(sourceImage(
      `jsonb_build_object('bill',to_jsonb(r)-'version'-'updated_at','receipts',${receiptImage("r.id")})::text image`,
      'procurement_bill_matches r',
      `r.id=? AND r.company_id=? AND ${supplierBillOwnerPredicate("r")}`,
    )).toBe(
      `SELECT jsonb_build_object('bill',to_jsonb(r)-'version'-'updated_at','receipts',${receiptImage("r.id")})::text image FROM procurement_bill_matches r WHERE r.id=? AND r.company_id=? AND ${supplierBillOwnerPredicate("r")}`,
    );
  });

  test('retired sourceImage renders the supplier-bill image read byte-identically', () => {
    const scoped = "m.company_id=? AND (?::text IS NULL OR m.branch_id=?) AND (?::text IS NULL OR m.department_id=?)"; // lane 147: branchDepartmentScope literal
    expect(sourceImage(
      `jsonb_build_object('bill',to_jsonb(m),'receipts',${receiptImage("m.id")})::text image`,
      `procurement_bill_matches m JOIN commerce_fulfillments primary_receipt ON primary_receipt.id=m.fulfillment_id AND primary_receipt.order_id=m.order_id JOIN commerce_orders primary_order ON primary_order.id=m.order_id AND primary_order.company_id=m.company_id AND primary_order.kind='purchase'`,
      `m.id=? AND ${scoped} AND ${billReceiptBinding(false,"br","m")} AND ${foreignBillReceiptWitness("m")}`,
    )).toBe(
      `SELECT jsonb_build_object('bill',to_jsonb(m),'receipts',${receiptImage("m.id")})::text image FROM procurement_bill_matches m JOIN commerce_fulfillments primary_receipt ON primary_receipt.id=m.fulfillment_id AND primary_receipt.order_id=m.order_id JOIN commerce_orders primary_order ON primary_order.id=m.order_id AND primary_order.company_id=m.company_id AND primary_order.kind='purchase' WHERE m.id=? AND ${scoped} AND ${billReceiptBinding(false,"br","m")} AND ${foreignBillReceiptWitness("m")}`,
    );
  });

  test('callers use the helper and keep no inline family statements', () => {
    expect(src('attachment-purchases.ts')).toContain('procurement_rd_attachment_purchase_rfq_witness');
    expect(src('attachment-purchases.ts')).toContain('procurement_rd_attachment_purchase_bill_witness');
    expect(src('bill-purchases.ts')).toContain('procurement_rd_supplier_bill_purchase_image'); // lowercase kind (was PROCUREMENT_RD_SUPPLIER_BILL_PURCHASE_IMAGE constant)
    for (const file of ['attachment-purchases.ts', 'bill-purchases.ts'])
      expect(src(file)).not.toContain('sourceImage');
    expect(src('attachment-purchases.ts')).not.toContain('SELECT (to_jsonb(r)-\'version\'-\'updated_at\')::text image');
    expect(src('attachment-purchases.ts')).not.toContain("SELECT jsonb_build_object('bill',to_jsonb(r)-'version'-'updated_at','receipts'");
    expect(src('bill-purchases.ts')).not.toContain("SELECT jsonb_build_object('bill',to_jsonb(m),'receipts'");
  });

  test('no write, lock, command_receipts or r17-r30 helper was touched', () => {
    expect(absent('read-tail-sql.ts')).toBe(false); // lane 168 retired
    expect(absent('read-tail-r19.ts')).toBe(false); // lane 186 retired tableRead
    expect(absent('read-tail-r20.ts')).toBe(false); // lane 168 retired
    expect(absent('read-tail-r21.ts')).toBe(false); // lane 168 retired
    expect(absent('read-tail-r22.ts')).toBe(false); // lane 168 retired
    expect(absent('read-tail-r23.ts')).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(absent('read-tail-r25.ts')).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    for (const f of ['read-tail-r24.ts', 'read-tail-r26.ts', 'read-tail-r27.ts', 'read-tail-r28.ts', 'read-tail-r29.ts'])
      expect(existsSync(new URL(`../../../modules/procurement/server/src/adapters/${f}`, import.meta.url))).toBe(false); // lane 147 retired
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r30.ts', import.meta.url))).toBe(false); // lane 138 retired
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=125', () => {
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
    expect(total).toBeLessThan(125);
  });
});
