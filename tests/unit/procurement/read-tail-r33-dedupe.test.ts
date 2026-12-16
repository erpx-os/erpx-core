import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

// OCW956 (retire.procurement.read-tail-r45): quotedProjection retired to the
// Rust-owned JSON contract (owner_projection_head.rs, include_str!); the TS
// facade carried no statement token. retire.procurement.next-read-family-4:
// the JSON dual source and TS facade are deleted; the three heads live as
// Rust consts in owner_projection_head.rs planned as zero-bind fragment
// kinds in native_read_sql.rs. Literal oracles pin the exact bytes the
// retired builder rendered.
const RECEIPTS = 'SELECT "id","match_id","fulfillment_id","captured_version","active" FROM procurement_bill_match_receipts';
const BILL_MATCHES = 'SELECT "id","company_id","branch_id","department_id","order_id","fulfillment_id","supplier_id","currency","chart_id","clearing_account_id","payable_account_id","tax_account_id","reference","invoice_date","due_date","evidence","expected_subtotal_minor","subtotal_minor","tax_minor","quantity_matches","variance_account_id","reviewed_by","review_reason","invoice_id","status","version","created_by","created_at","updated_at" FROM procurement_bill_matches';
const REQUEST_ORDERS = 'SELECT "request_id","order_id","rfq_id","request_version","request_evidence_version","linked_by","created_at" FROM procurement_request_orders';

describe('Procurement read-tail r33 retired to Rust consts and fragment kinds (fam4)', () => {
  test('the three heads live as Rust consts behind zero-bind fragment kinds', () => {
    expect([RECEIPTS.length, BILL_MATCHES.length, REQUEST_ORDERS.length]).toEqual([104, 452, 141]);
    const rust = src('owner_projection_head.rs');
    // Rust const literals escape their inner quotes; pin the escaped bytes.
    expect(rust).toContain(RECEIPTS.replaceAll('"', '\\"'));
    expect(rust).toContain(BILL_MATCHES.replaceAll('"', '\\"'));
    expect(rust).toContain(REQUEST_ORDERS.replaceAll('"', '\\"'));
    expect(rust).toContain('HEAD_BILL_MATCH_RECEIPTS');
    expect(rust).toContain('HEAD_BILL_MATCHES');
    expect(rust).toContain('HEAD_REQUEST_ORDERS');
    expect(rust).not.toContain('include_str!');
    expect(rust).not.toContain('OWNER_PROJECTION_HEAD_SOURCES_JSON');
    const reads = src('native_read_sql.rs');
    for (const kind of ['procurement_frag_head_bill_match_receipts', 'procurement_frag_head_bill_matches', 'procurement_frag_head_request_orders'])
      expect(reads).toContain(kind);
    expect(reads).toContain('HEAD_BILL_MATCH_RECEIPTS');
    expect(reads).toContain('HEAD_BILL_MATCHES');
    expect(reads).toContain('HEAD_REQUEST_ORDERS');
  });

  test('read-tail-r33.ts, the TS facade and both JSON contracts are retired', () => {
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false);
    expect(existsSync(adapters('commerce-final-owner-projection-sources.ts'))).toBe(false);
    expect(existsSync(new URL('../../../modules/procurement/server/src/public/commerce-final-owner-projection-sources.ts', import.meta.url))).toBe(false);
    expect(existsSync(adapters('owner-projection-head-sources.json'))).toBe(false);
    expect(existsSync(adapters('lock-plan-sources.json'))).toBe(false);
    const locks = src('native_lock_plan.rs');
    expect(locks).not.toContain('include_str!');
    expect(locks).not.toContain('lock-plan-sources.json');
    expect(locks).not.toContain('PROCUREMENT_LOCK_PLAN_SOURCES_JSON');
    expect(locks).toContain('LOCK TABLE procurement_rfqs,commerce_orders');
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
    expect(total).toBe(0); // fam4 retired the commerce lock comment token and both JSON contracts; prior chain: OCW956 (4 -> 3), native-read-r46 (8 -> 4), lane 168 (22 -> 11), lane 186 (11 -> 10), lane 254 (10 -> 9), read-tail-r45 dead duplicate (9 -> 8); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
