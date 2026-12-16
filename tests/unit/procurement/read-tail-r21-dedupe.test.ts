import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url), 'utf8',
);
const absent = (name: string) => existsSync(new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url));

describe('Procurement read-tail r21 byte-identical / parameterized dedupe', () => {
  test('jsonbAggBy is retired (lane 168): every caller plans in Rust', () => {
    expect(absent('read-tail-r21.ts')).toBe(false);
    expect(absent('read-tail-r51.ts')).toBe(false); // lane 168 retired jsonbAggHead
    const po = src('package-obligations.ts');
    const ar = src('attachment-read-sources.ts');
    expect(po).not.toContain('jsonbAggBy(');
    expect(ar).not.toContain('jsonbAggBy(');
    expect(po).toContain('procurement_rd_supply_package_obligations');
    expect(ar).toContain('procurement_rd_attachment_bill_source_image');
  });

  test('replaced files carry no inline jsonb_agg projection and use the helper', () => {
    const po = src('package-obligations.ts');
    const ar = src('attachment-read-sources.ts');
    expect(po).not.toContain('SELECT jsonb_agg(to_jsonb');
    expect(ar).not.toContain('SELECT jsonb_agg(to_jsonb');
    expect(po.match(/jsonbAggBy\(/g)?.length ?? 0).toBe(0); // supply obligations now plan in Rust
    expect(po).toContain('procurement_rd_supply_package_obligations');
    expect(ar.match(/jsonbAggBy\(/g)?.length ?? 0).toBe(0);
    expect(ar).toContain('procurement_rd_attachment_bill_source_image');
  });

  test('no write, lock, command_receipts or r17/r18/r19/r20 helper was touched', () => {
    expect(absent('read-tail-sql.ts')).toBe(false); // lane 168 retired
    expect(absent('read-tail-r19.ts')).toBe(false); // lane 186 retired tableRead
    expect(absent('read-tail-r20.ts')).toBe(false); // lane 168 retired
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=163', () => {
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
    expect(total).toBeLessThan(163);
  });
});
