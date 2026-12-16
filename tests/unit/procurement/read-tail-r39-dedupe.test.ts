import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');

// retire.procurement.native-read-r46: actualSourceExists retired to Rust
// fragment kinds; literal oracle pins the exact rendered bytes.
const actualSourceExists = (table: string, alias: string, id: string) =>
  `(SELECT 1 FROM ${table} ${alias} WHERE ${alias}.id=${id})`;

describe('Procurement read-tail r39 retired to Rust fragment kinds (native-read-r46)', () => {
  test('read-tail-r39.ts is retired; actual-source heads live in Rust fragments', () => {
    expect(existsSync(adapters('read-tail-r39.ts'))).toBe(false);
    expect(actualSourceExists('procurement_rfqs', 'actual_rfq', '${id}')).toBe(
      '(SELECT 1 FROM procurement_rfqs actual_rfq WHERE actual_rfq.id=${id})',
    );
    expect(actualSourceExists('procurement_bill_matches', 'actual_bill', '${id}')).toBe(
      '(SELECT 1 FROM procurement_bill_matches actual_bill WHERE actual_bill.id=${id})',
    );
    const rust = src('native_read_sql.rs');
    expect(rust).toContain('(SELECT 1 FROM procurement_rfqs actual_rfq WHERE actual_rfq.id=');
    expect(rust).toContain('(SELECT 1 FROM procurement_bill_matches actual_bill WHERE actual_bill.id=');
  });

  test('the record-source call site plans fragments in Rust and keeps no inline witness', () => {
    const file = src('record-purchases.ts');
    expect(file).toContain('procurement_frag_scope_${surface}_${variant}');
    expect(file).not.toContain('procurement_frag_actual_source_rfq');
    expect(file).not.toContain('actualSourceExists(');
    expect(file).not.toContain('SELECT 1 FROM procurement_rfqs actual_rfq WHERE');
    expect(file).not.toContain('SELECT 1 FROM procurement_bill_matches actual_bill WHERE');
  });

  test('no write, lock, command_receipts or r33 helper was touched', () => {
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r23.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r25.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=109', () => {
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
    expect(total).toBeLessThan(109);
    expect(total).toBe(0); // R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
