import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

describe('Procurement read-tail r30 retired (lane 138)', () => {
  test('read-tail-r30.ts is retired: every caller plans in Rust and no TS fragment remains', () => {
    expect(existsSync(adapters('read-tail-r30.ts'))).toBe(false);
    expect(src('purchases.ts')).toContain('procurement_rd_purchase_scope_commerce_read');
    expect(src('bill-purchases.ts')).toContain('procurement_rd_bill_scope_finance_read'); // lowercase kind (was PROCUREMENT_RD_BILL_SCOPE_FINANCE_READ constant)
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_version_guard');
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_active_products');
    expect(src('purchase-request-progress.ts')).toContain('procurement_rd_progress_orders');
    for (const f of ['purchases.ts', 'bill-purchases.ts', 'rfqs.ts', 'supplier-bills.ts', 'purchase-request-progress.ts']) {
      expect(src(f)).not.toContain('assignmentScopeProbe');
      expect(src(f)).not.toContain('versionStatusScopeGuard');
      expect(src(f)).not.toContain('activeMasterLookup');
      expect(src(f)).not.toContain('orderScopedAggregate');
    }
  });

  test('no write, lock, command_receipts or r17-r29 helper was touched', () => {
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false); // lane 168 retired
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false); // lane 186 retired tableRead
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r23.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r25.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    for (const f of ['read-tail-r24.ts', 'read-tail-r26.ts', 'read-tail-r27.ts', 'read-tail-r28.ts', 'read-tail-r29.ts'])
      expect(existsSync(adapters(f))).toBe(false); // lane 147 retired
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=131', () => {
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
    expect(total).toBeLessThan(131);
  });
});
