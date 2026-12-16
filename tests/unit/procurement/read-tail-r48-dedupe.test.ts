import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { createHash } from 'node:crypto';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const sha = (name: string) => createHash('sha256').update(src(name)).digest('hex');

describe('Procurement read-tail r48 retired (lane 147)', () => {
  test('read-tail-r48.ts is retired: every caller plans in Rust and no TS fragment remains', () => {
    expect(existsSync(adapters('read-tail-r48.ts'))).toBe(false);
    const b = src('supplier-bills.ts');
    const p = src('supplier-promises.ts');
    expect(b).toContain('procurement_rd_supplier_bill_detail_lines');
    expect(p).toContain('procurement_rd_promise_detail_lines');
    expect(b).not.toContain('supplierDetailSelect(');
    expect(p).not.toContain('supplierDetailSelect(');
    expect(b).not.toContain('SELECT l.*,ol.description');
    expect(b).not.toContain('SELECT br.*,f.number receipt_number');
    expect(p).not.toContain('SELECT l.*,p.sku');
  });

  test('witnesses, locks and live helpers stay untouched', () => {
    expect(existsSync(adapters('read-tail-r28.ts'))).toBe(false); // lane 147 retired
    expect(existsSync(adapters('read-tail-r44.ts'))).toBe(false); // lane 147 retired
    expect(existsSync(adapters('read-tail-r47.ts'))).toBe(false); // lane 147 retired
    expect(sha('package-obligations.ts')).toBe('7c7bdd74c22cd123c0d7d4c5577a5ec966b9bc8efb48e0262d5704fb5c887a73');
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false); // lane 168 retired
  });

  test('worktree SELECT count is 22 after lane 147 retirements', () => {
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
    expect(total).toBeLessThan(90);
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
