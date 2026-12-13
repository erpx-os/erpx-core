import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

describe('Procurement read-tail r24 retired (lane 147)', () => {
  test('read-tail-r24.ts is retired: every caller plans in Rust and no TS fragment remains', () => {
    expect(existsSync(adapters('read-tail-r24.ts'))).toBe(false);
    expect(src('supplier-promises.ts')).toContain('procurement_rd_promise_work_rows');
    expect(src('supplier-promises.ts')).not.toContain('eligiblePurchaseCount(');
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_work_rows');
    expect(src('rfqs.ts')).not.toContain('eligiblePurchaseCount(');
    expect(src('rfqs.ts')).not.toContain('memberScopeExclusion(');
    expect(src('supplier-bills.ts')).toContain('procurement_rd_supplier_bill_work_eligible');
    expect(src('supplier-bills.ts')).not.toContain('eligiblePurchaseCount(');
    expect(src('supplier-bills.ts')).not.toContain('memberScopeExclusion(');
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

  test('worktree SELECT count is strictly lower than the recorded BEFORE=142', () => {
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
    expect(total).toBeLessThan(142);
  });
});
