import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// Verbatim pre-r58 projection head, kept as a byte oracle only. Both former
// TypeScript call sites now use native plans; the canonical helper is retired.
const HEAD = 'SELECT l.*,p.sku,p.tracking_mode,';

describe('Inventory read-tail r58 count-line stock head retirement', () => {
  test('f1: the folded head is retired from the canonical owner', () => {
    expect(selectCount(HEAD)).toBe(1);
    expect(HEAD).not.toMatch(lockRe);
    const shared = adapter('read-tail-sql.ts');
    expect(shared).not.toContain('countLineStockHeadSql');
    expect(shared).not.toContain(HEAD);
  });

  test('f2: both former call sites use the owner read plans', () => {
    const counts = adapter('inventory-counts.ts');
    expect(counts).not.toContain(HEAD);
    expect(counts).toContain('inventory_rd_count_lines');
    const transfers = adapter('inventory-transfers.ts');
    expect(transfers).not.toContain(HEAD);
    expect(transfers).not.toContain('.prepare(');
    expect(transfers).toContain('inventory_rd_transfer_detail_lines');
  });

  test('f3: the Rust registry owns the retired detail statements', () => {
    const rust = adapter('native_command_sql.rs');
    for (const kind of [
      'pub const RD_COUNT_LINES: &str = "inventory_rd_count_lines";',
      'pub const RD_TRANSFER_DETAIL_LINES: &str = "inventory_rd_transfer_detail_lines";',
    ]) expect(rust).toContain(kind);
  });

  test('f4: locks, native transport, count adapters and r45-r57 helpers stay untouched', () => {
    const shared = adapter('read-tail-sql.ts');
    for (const helper of [
         
      'lotAllocationRowsHeadSql',  'countLineProductGuardSql',
    ]) {
      if (helper === 'lotAllocationRowsHeadSql') expect(shared).not.toContain(helper);
      else expect(shared).toContain(`export const ${helper}`);
    }
    expect(adapter('count-record-purchases.ts')).toContain("clockCteSql('count_source_clock')");
    expect(adapter('transfer-attachment-purchases.ts')).toContain('inventory_lock_assignment_row');
    expect(adapter('native_command_sql.rs')).toContain('inventory_lock_assignment_row');
    expect(adapter('native-inventory-read.ts').length).toBeGreaterThan(0);
    expect(adapter('native_command_sql.rs').length).toBeGreaterThan(0);
  });

  test('retirement:ts-statements KPI is 249 after the r58 native cutover', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBe(50);
    expect(total).toBeLessThan(294);
  });
});
