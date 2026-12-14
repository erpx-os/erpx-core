import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { commerceFinalOwnerProjectionSources } from '../../../modules/procurement/server/src/adapters/commerce-final-owner-projection-sources';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

// OCW956 (retire.procurement.read-tail-r45): quotedProjection retired to the
// Rust-owned JSON contract (owner_projection_head.rs, include_str!); the TS
// facade carries no statement token. Literal oracles pin the exact bytes
// the retired builder rendered.
const RECEIPTS = 'SELECT "id","match_id","fulfillment_id","captured_version","active" FROM procurement_bill_match_receipts';
const BILL_MATCHES = 'SELECT "id","company_id","branch_id","department_id","order_id","fulfillment_id","supplier_id","currency","chart_id","clearing_account_id","payable_account_id","tax_account_id","reference","invoice_date","due_date","evidence","expected_subtotal_minor","subtotal_minor","tax_minor","quantity_matches","variance_account_id","reviewed_by","review_reason","invoice_id","status","version","created_by","created_at","updated_at" FROM procurement_bill_matches';
const REQUEST_ORDERS = 'SELECT "request_id","order_id","rfq_id","request_version","request_evidence_version","linked_by","created_at" FROM procurement_request_orders';

describe('Procurement read-tail r33 retired to Rust-owned JSON contract (OCW956)', () => {
  test('the three projections render byte-identically from the contract', () => {
    expect(commerceFinalOwnerProjectionSources.procurement_bill_match_receipts).toBe(RECEIPTS);
    expect(commerceFinalOwnerProjectionSources.procurement_bill_matches).toBe(BILL_MATCHES);
    expect(commerceFinalOwnerProjectionSources.procurement_request_orders).toBe(REQUEST_ORDERS);
    expect([RECEIPTS.length, BILL_MATCHES.length, REQUEST_ORDERS.length]).toEqual([104, 452, 141]);
  });

  test('read-tail-r33.ts is retired; the caller reads the JSON contract and keeps no statement token', () => {
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false);
    const caller = src('commerce-final-owner-projection-sources.ts');
    expect(caller).toContain('owner-projection-head-sources.json');
    expect(caller).not.toContain('quotedProjection');
    expect(caller).not.toContain('SELECT ');
    expect(caller).not.toContain('SELECT \\"id\\"');
    expect(caller).not.toContain('SELECT \\"request_id\\"');
    const contract = JSON.parse(src('owner-projection-head-sources.json')) as Record<string, string>;
    expect(contract.procurementBillMatchReceipts).toBe(RECEIPTS);
    expect(contract.procurementBillMatches).toBe(BILL_MATCHES);
    expect(contract.procurementRequestOrders).toBe(REQUEST_ORDERS);
    expect(src('owner_projection_head.rs')).toContain('OWNER_PROJECTION_HEAD_SOURCES_JSON');
    expect(src('owner_projection_head.rs')).toContain('include_str!("owner-projection-head-sources.json")');
  });

  test('no write, lock, command_receipts or r17-r32 helper was touched', () => {
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false); // lane 168 retired
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false); // lane 186 retired tableRead
    expect(existsSync(adapters('read-tail-r23.ts'))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(existsSync(adapters('read-tail-r25.ts'))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    for (const f of ['read-tail-r24.ts', 'read-tail-r26.ts', 'read-tail-r27.ts', 'read-tail-r28.ts', 'read-tail-r29.ts', 'read-tail-r32.ts'])
      expect(existsSync(adapters(f))).toBe(false); // lane 147 retired
    expect(existsSync(adapters('read-tail-r30.ts'))).toBe(false); // lane 138 retired
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
  });

  test('worktree SELECT count is 0', () => {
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
    expect(total).toBeLessThan(122);
    expect(total).toBe(0); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); prior chain: native-read-r46 (8 -> 4), lane 168 (22 -> 11), lane 186 (11 -> 10), lane 254 (10 -> 9), read-tail-r45 dead duplicate (9 -> 8); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
