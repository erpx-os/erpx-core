import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

describe('Procurement read-tail r28 retired (lane 147)', () => {
  test('read-tail-r28.ts is retired: the caller plans in Rust and no TS fragment remains', () => {
    expect(existsSync(adapters('read-tail-r28.ts'))).toBe(false);
    const s = src('package-obligations.ts');
    expect(s).toContain('procurement_rd_supply_package_obligations');
    expect(s).not.toContain('attachmentVersionWitness');
    expect(s).not.toContain("AND binding.target_type='procurement_rfq' AND binding.target_id=r.id");
    expect(s).not.toContain("AND binding.target_type='supplier_bill_match' AND binding.target_id=bill.id");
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

  test('worktree SELECT count is strictly lower than the recorded BEFORE=135', () => {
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
    expect(total).toBeLessThan(135);
  });
});
