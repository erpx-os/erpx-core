import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

describe('Procurement read-tail r34 retired (lane 147)', () => {
  test('read-tail-r34.ts is retired: every caller plans in Rust and no TS fragment remains', () => {
    expect(existsSync(adapters('read-tail-r34.ts'))).toBe(false);
    for (const f of ['calendar-procurement-rfqs-facts.ts', 'calendar-supplier-bills-facts.ts', 'calendar-supplier-promises-facts.ts']) {
      expect(src(f)).not.toContain('calendarScopedListRead(');
      expect(src(f)).toContain('nativeProcurementReadAll');
    }
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_scoped_detail');
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_scoped_list');
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_handoff_request_evidence_guard');
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_request_approval_guard');
    expect(src('rfqs.ts')).not.toContain('approvedRequestExists(');
    expect(src('supplier-bills.ts')).toContain('procurement_rd_supplier_bill_handoff_guard');
    expect(src('supplier-bills.ts')).toContain('procurement_rd_supplier_bill_post_guard');
    expect(src('supplier-bills.ts')).not.toContain('supplierBillPointGuard');
    expect(src('supplier-bills.ts')).not.toContain("EXISTS(SELECT 1 FROM procurement_bill_matches WHERE id=? AND company_id=?");
  });

  test('no write, lock, command_receipts or live helper was touched', () => {
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false); // lane 168 retired
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false); // lane 186 retired tableRead
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r23.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r25.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=120', () => {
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
    expect(total).toBeLessThan(120);
  });
});
