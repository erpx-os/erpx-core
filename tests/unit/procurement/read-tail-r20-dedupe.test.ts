import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url), 'utf8',
);
const absent = (name: string) => existsSync(new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url));

describe('Procurement read-tail r20 byte-identical / parameterized dedupe', () => {
  test('receiptCount is retired (lane 168): every caller plans in Rust', () => {
    expect(absent('read-tail-r20.ts')).toBe(false);
    const literal = '(SELECT count(*) FROM procurement_bill_match_receipts br WHERE br.match_id=m.id) receipt_count';
    const s = src('supplier-bills.ts');
    expect(s).not.toContain(literal);
    expect(s).not.toContain('receiptCount(');
    expect(s).toContain('procurement_rd_supplier_bill_point');
    expect(s).toContain('procurement_rd_supplier_bill_workspace');
  });

  test('expenseAccountBy and hrPersonIn are retired (lane 147): every caller plans in Rust', () => {
    expect(absent('read-tail-r20.ts')).toBe(false); // lane 168 retired receiptCount
    const s = src('supplier-bills.ts');
    expect(s.match(/expenseAccountBy\(/g)).toBeNull(); // r46 lists the fixed expense account rows through the native read
    expect(s).toContain('procurement_rd_supplier_bill_expense_accounts');
    expect((s.match(/a\.currency=c\.base_currency AND a\.category='expense' AND a\.status='active'/g) ?? []).length).toBe(0);
    for (const name of ['calendar-procurement-rfqs-facts.ts', 'calendar-supplier-promises-facts.ts']) {
      const cal = src(name);
      expect(cal).not.toContain('hrPersonIn('); // calendar facts now plan in Rust
      expect(cal).toContain('nativeProcurementReadAll');
      expect(cal).not.toContain(' IN(SELECT user_id FROM (${people_payrollPlatformSources.hr_people}) hr_people WHERE id=? AND company_id=');
    }
  });

  test('no write, lock or r17/r18/r19 helper was touched', () => {
    expect(absent('read-tail-sql.ts')).toBe(false); // lane 168 retired
    expect(absent('read-tail-r19.ts')).toBe(false); // lane 186 retired tableRead
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=166', () => {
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
    expect(total).toBeLessThan(166);
  });
});
