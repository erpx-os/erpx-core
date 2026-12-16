import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

const kinds = [
  ['inventory_transfers', 'inventory_rd_record_exists_transfer'],
  ['inventory_transit', 'inventory_rd_record_exists_transit'],
  ['inventory_landed_costs', 'inventory_rd_record_exists_landed_cost'],
] as const;

describe('Inventory read-tail r29 record-id existence probes', () => {
  test('the r29 TS helper is retired and the native plans own the exact statements', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('recordIdExistsSql');
    const rust = src('native_command_sql.rs');
    for (const [table, kind] of kinds) {
      expect(rust).toContain(`pub const ${kind.toUpperCase().replace('INVENTORY_RD_', 'RD_')}: &str = "${kind}";`);
      expect(rust).toContain(`SELECT 1 FROM ${table} WHERE id=?`);
    }
  });

  test('workspace record reads are retired and carry no native bridge probe', () => {
    const transfer = src('transfer-record-purchases.ts');
    expect(transfer).not.toContain('database.prepare');
    expect(transfer).not.toContain('recordIdExistsSql');
    expect((transfer.match(/inventoryRecordExists\(/g) ?? []).length).toBe(0);
    expect(transfer).not.toContain(`inventoryRecordExists(database,'transfer',id)`);
    expect(transfer).not.toContain(`inventoryRecordExists(database,'transit',id)`);
    expect(transfer).not.toMatch(lockRe);

    const landed = src('landed-cost-record-purchases.ts');
    expect(landed).not.toContain('recordIdExistsSql');
    expect(landed).not.toContain('inventoryRecordExists(database,"landed-cost",id)');
    expect(landed).not.toMatch(lockRe);

    const countRecord = src('count-record-purchases.ts');
    expect(countRecord).not.toContain('database.prepare(recordIdExistsSql("inventory_counts"))');
    expect(countRecord).not.toContain('countRecordExists(database,id)');
    expect(countRecord).not.toMatch(lockRe);
  });

  test('r11-r28 native helpers, count source adapters and lock statements stay untouched', () => {
    const shared = src('read-tail-sql.ts');
    for (const helper of [
      
      
      'sourceScopeRowsSql',
      
      'journalAccountLineExistsSql',
      'nativeRecordExistsSql',
      'branchScopeTupleSql',
      
      
      
    ]) expect(shared).toContain(`export const ${helper}`);
    for (const f of [
      'initial-physical-stock-count-source-sql.ts',
      'manufacturing-initial-physical-stock-count-source-sql.ts',
      'pos-initial-physical-stock-count-source-sql.ts',
      'service-initial-physical-stock-count-source-sql.ts',
    ]) expect(src(f).length).toBeGreaterThan(0);
    expect(readFileSync(resolve(srcRoot, 'adapters', 'native-inventory-read.ts'), 'utf8').length).toBeGreaterThan(0);
    expect(shared).not.toMatch(lockRe);
  });

  test('retirement:ts-statements stays strictly below the r29 BEFORE=361 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(361);
  });
});
