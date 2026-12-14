import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const count = (s: string, needle: string) => s.split(needle).length - 1;

describe('Procurement read-tail r47 retired (lane 147)', () => {
  test('read-tail-r47.ts is retired: the alias target stays live and the caller plans in Rust', () => {
    expect(existsSync(adapters('read-tail-r47.ts'))).toBe(false);
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract
    const o = src('package-obligations.ts');
    expect(o).not.toContain('procurementSettlementFactSelect');
    expect(o).toContain('procurement_rd_supply_package_obligations');
    expect(count(o, ' UNION ALL ${procurementSettlementFactSelect(')).toBe(0);
    for (const kind of ["'rfq' kind", "'order',o.id", "'receipt',receipt.id", "'supplier-return',returned.id", "'promise',promise.id", "'supplier-bill',bill.id"]) {
      expect(o).not.toContain(kind);
      expect(o).not.toContain('SELECT ' + kind);
    }
    expect(count(o, 'ORDER BY kind,id')).toBe(0);
  });

  test('witnesses, LOCK TABLE and live helpers stay untouched', () => {
    const o = src('package-obligations.ts');
    expect(count(o, '${attachmentVersionWitness(')).toBe(0); // witnesses now render inside the Rust plan
    expect(count(o, '${commandReceiptEventWitness(')).toBe(0);
    expect(count(o, '${commandReceiptMissing(')).toBe(0);
    expect(existsSync(adapters('read-tail-r28.ts'))).toBe(false); // lane 147 retired
    expect(existsSync(adapters('read-tail-r44.ts'))).toBe(false); // lane 147 retired
    expect(o).toContain('procurement_lock_package_obligation_sources');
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
    expect(total).toBeLessThan(95);
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
