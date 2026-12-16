import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

describe('Procurement read-tail r41 retired (lane 147)', () => {
  test('read-tail-r41.ts is retired: the caller plans in Rust and no TS fragment remains', () => {
    expect(existsSync(adapters('read-tail-r41.ts'))).toBe(false);
    const file = src('supplier-promises.ts');
    expect(file).toContain('procurement_rd_promise_work_rows');
    expect(file).not.toContain('openPromiseByOrder(');
    expect(file).not.toContain('SELECT min(p.promised_date) FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h');
    expect(file).not.toContain('SELECT COALESCE(SUM(p.remaining_milli),0) FROM procurement_open_promise_lines p JOIN procurement_delivery_promises h');
  });

  test('no write, lock, command_receipts or live helper was touched', () => {
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false); // lane 168 retired
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false); // lane 186 retired tableRead
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r23.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r25.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract
    expect(existsSync(adapters('read-tail-r35.ts'))).toBe(false); // lane 254 retired quotedFromSource
    expect(existsSync(new URL('../../../modules/procurement/server/src/adapters/read-tail-r39.ts', import.meta.url))).toBe(false); // retire.procurement.native-read-r46: Rust fragment kinds own the bytes
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
    expect(src('supplier-promises.ts')).not.toContain('replayCommand('); // W216 deleted TS promise-write path; native supplier_promise_command_http is sole handler
    expect(src('supplier-promises.ts')).toContain('supplier_promise_command_http');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=107', () => {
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
    expect(total).toBeLessThan(107);
  });
});
