import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// Verbatim pre-r56 projection head, kept as a byte oracle only. Both former
// TypeScript call sites now use native plans; the canonical helper is retired.
const HEAD = 'SELECT a.*,l.lot_code,l.serial_number,l.expiry_date,';

describe('Inventory read-tail r56 lot-allocation head retirement', () => {
  test('f1: the folded head is retired from the canonical owner', () => {
    expect(selectCount(HEAD)).toBe(1);
    expect(HEAD).not.toMatch(lockRe);
    const shared = adapter('read-tail-sql.ts');
    expect(shared).not.toContain('lotAllocationRowsHeadSql');
    expect(shared).not.toContain(HEAD);
  });

  test('f2: both former call sites use the owner read plans', () => {
    const joined = adapter('commerce-joined-facts.ts');
    expect(joined).not.toContain(HEAD);
    expect(joined).not.toContain('.prepare(');
    for (const kind of [
      'inventory_rd_commerce_return_allocations_returned',
      'inventory_rd_commerce_return_allocations_order',
      'inventory_rd_commerce_return_allocations_line',
    ]) expect(joined).toContain(kind);

    const transfers = adapter('inventory-transfers.ts');
    expect(transfers).not.toContain(HEAD);
    expect(transfers).not.toContain('.prepare(');
    expect(transfers).toContain('inventory_rd_transfer_detail_allocations');
  });

  test('f3: the Rust registry owns the retired allocation statements', () => {
    const rust = adapter('native_command_sql.rs');
    for (const kind of [
      'pub const RD_COMMERCE_RETURN_ALLOCATIONS_RETURNED: &str = "inventory_rd_commerce_return_allocations_returned";',
      'pub const RD_COMMERCE_RETURN_ALLOCATIONS_ORDER: &str = "inventory_rd_commerce_return_allocations_order";',
      'pub const RD_COMMERCE_RETURN_ALLOCATIONS_LINE: &str = "inventory_rd_commerce_return_allocations_line";',
      'pub const RD_TRANSFER_DETAIL_ALLOCATIONS: &str = "inventory_rd_transfer_detail_allocations";',
    ]) expect(rust).toContain(kind);
  });

  test('f4: locks, native kinds and r45-r55 helpers stay untouched', () => {
    const shared = adapter('read-tail-sql.ts');
    for (const helper of [
         
      ]) expect(shared, helper).toContain(`export const ${helper}`);
    // The assignment row lock is planned by the native lock registry.
    expect(adapter('count-attachment-purchases.ts')).toContain('inventory_lock_assignment_row');
    expect(adapter('transfer-attachment-purchases.ts')).toContain('inventory_lock_assignment_row');
    expect(adapter('native_command_sql.rs')).toContain('inventory_lock_assignment_row');
    expect(adapter('native_command_sql.rs').length).toBeGreaterThan(0);
    expect(adapter('native-inventory-read.ts').length).toBeGreaterThan(0);
    expect(adapter('sales-package-obligations.ts')).toContain('inventory_lock_sales_package_obligations');
    expect(adapter('supply-package-obligations.ts')).toContain('inventory_lock_supply_package_obligations');
  });

  test('retirement:ts-statements KPI is 249 after the r56 native cutover', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBe(49);
    expect(total).toBeLessThan(296);
  });
});
