import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url), 'utf8',
);

describe('Procurement read-tail r19 byte-identical / parameterized dedupe', () => {
  test('tableRead and the settlement-source object are retired (lane 186)', () => {
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r19.ts', import.meta.url))).toBe(false);
    const s = src('package-obligations.ts');
    expect(s).not.toContain('tableRead(');
    expect(s).not.toContain('supplyProcurementSettlementSources');
  });

  test('requestOrderLink is retired (lane 168): every caller plans in Rust', () => {
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r19.ts', import.meta.url))).toBe(false); // lane 186 retired tableRead
    const families: [string, string][] = [
      ['link', 'covered_order'], ['link', 'matched_order'], ['link', 'paid_order'],
    ];
    const s = src('purchase-request-progress.ts');
    for (const [link, order] of families) {
      const literal = `EXISTS(SELECT 1 FROM procurement_request_orders ${link} WHERE ${link}.request_id=? AND ${link}.order_id=${order}.id)`;
      expect(s).not.toContain(literal);
    }
    expect(s).not.toContain('requestOrderLink(');
    expect(s).toContain('procurement_rd_progress_bills');
    expect(s).toContain('procurement_rd_progress_payments');
    expect(s).not.toContain('.bind(actor.companyId,request.purchase_order_id,request.id,actor.companyId,request.purchase_order_id,request.id)');
  });

  test('pointVersionGuard is retired (lane 147): every caller plans in Rust', () => {
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r19.ts', import.meta.url))).toBe(false); // lane 186 retired tableRead
    const op = src('attachments-operational-facts.ts');
    expect(op).not.toContain('EXISTS(SELECT 1 FROM ${table} WHERE id=? AND company_id=? AND version=?)');
    expect(op).toContain('procurement_rd_operational_attachment_bill_version_guard');
    expect(op).not.toContain('pointVersionGuard(');
    const svc = src('attachments-service-facts.ts');
    expect(svc).toContain('procurement_rd_attachment_service_rfq_version_guard');
    expect(svc).not.toContain('pointVersionGuard(');
    const rfq = src('rfqs.ts');
    expect(rfq).not.toContain('pointVersionGuard');
    for (const kind of ['procurement_rd_rfq_warehouse_guard', 'procurement_rd_rfq_product_guard', 'procurement_rd_rfq_supplier_guard'])
      expect(rfq).toContain(kind);
  });

  test('receiptImage is retired (lane 168): every caller plans in Rust', () => {
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r19.ts', import.meta.url))).toBe(false); // lane 186 retired tableRead
    const agg = (ref: string) =>
      `(SELECT jsonb_agg(jsonb_build_object('binding',to_jsonb(br),'receipt',to_jsonb(f),'order',to_jsonb(o)) ORDER BY br.id) FROM procurement_bill_match_receipts br JOIN commerce_fulfillments f ON f.id=br.fulfillment_id JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=${ref})`;
    for (const [name, ref, kind] of [['attachment-purchases.ts', 'r.id', 'procurement_rd_attachment_purchase_bill_witness'], ['bill-purchases.ts', 'm.id', 'procurement_rd_supplier_bill_purchase_image']] as const) {
      const s = src(name);
      expect(s).not.toContain(agg(ref));
      expect(s).toContain(kind);
      expect(s).not.toContain('receiptImage');
    }
  });

  test('no write, lock or r17/r18 helper was touched', () => {
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-sql.ts', import.meta.url))).toBe(false); // lane 168 retired pointRead/orderedRead/workforce/inList
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=181', () => {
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
    expect(total).toBeLessThan(181);
  });
});
