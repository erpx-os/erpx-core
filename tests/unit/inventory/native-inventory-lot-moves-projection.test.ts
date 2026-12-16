import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const adapterDir = resolve(__dirname, '../../../modules/inventory/server/src/adapters');
const read = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');

describe('inventory lot-moves owner projection dedupe', () => {
  it('retired TS lot-moves literal and sales settlement sources; native registry owns the read', () => {
    expect(read('inventory-read-projections.ts')).not.toContain('inventoryLotMovesSql');
    expect(read('sales-package-obligations.ts')).not.toContain('salesInventorySettlementSources');
    expect(read('sales-package-obligations.ts')).toContain('inventory_rd_sales_package_obligations_sales');
    expect(read('native_command_sql.rs')).toContain('inventory_lot_moves');
  });
});
