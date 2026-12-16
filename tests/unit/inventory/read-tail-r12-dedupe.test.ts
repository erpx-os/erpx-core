import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
const src = (name: string) => readFileSync(new URL(`../../../modules/inventory/server/src/adapters/${name}`, import.meta.url), 'utf8');

const ledgerGuard = 'NOT EXISTS(SELECT 1 FROM inventory_ledger WHERE warehouse_id=? AND product_id=? AND movement_date>?)';
const lotBalanceGuard = 'NOT EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=? AND warehouse_id=?)';
const jsonbPrefix = 'SELECT jsonb_build_object(';

describe('Inventory read-tail r12 byte-identical dedupe', () => {
  test('guard literals are composed, never inlined, in the named adapters', () => {
    const cases = [
      ['commerce-facts.ts', { noLaterLedgerMovementSql: 0, noLotBalanceSql: 0 }],
      ['inventory-transit.ts', { noLaterLedgerMovementSql: 0, noLotBalanceSql: 0 }],
      ['production-command-sources.ts', { noLaterLedgerMovementSql: 0, noLotBalanceSql: 0 }],
    ] as const;
    for (const [name, counts] of cases) {
      const text = src(name);
      expect(text, name).not.toContain(ledgerGuard);
      expect(text, name).not.toContain(lotBalanceGuard);
      expect(text.match(/noLaterLedgerMovementSql/g) ?? [], name).toHaveLength(counts.noLaterLedgerMovementSql);
      expect(text.match(/noLotBalanceSql/g) ?? [], name).toHaveLength(counts.noLotBalanceSql);
    }
    expect(src('commerce-facts.ts')).toContain('inventory_guard_no_later_ledger_movement');
    expect(src('commerce-facts.ts')).toContain('inventory_guard_no_lot_balance');
    expect(src('production-command-sources.ts')).toContain('inventory_guard_no_later_ledger_movement');
  });

  test('jsonb image composition moved into the native registry', () => {
    const text = src('attachment-read-sources.ts');
    expect(text).not.toContain(jsonbPrefix);
    expect(text.match(/jsonbImageSql/g) ?? []).toHaveLength(0);
    expect(src('read-tail-sql.ts')).not.toContain('jsonbImageSql');
    expect(src('native_command_sql.rs')).toContain(jsonbPrefix);
  });

  test('schema-readiness probes moved to the native read registry', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('schemaReadySql');
    expect(shared).not.toContain('posInitialPhysicalSchemaReadySql');
    expect(shared).not.toContain('mfgInitialPhysicalSchemaReadySql');
    const pos = src('pos-initial-physical-stock-count.ts');
    expect(pos).not.toContain('posInitialPhysicalSchemaReadySql');
    expect(pos.match(/schemaReady\(database,'pos'\)/g) ?? []).toHaveLength(2);
    const mfg = src('manufacturing-initial-physical-stock-count.ts');
    expect(mfg).not.toContain('mfgInitialPhysicalSchemaReadySql');
    expect(mfg.match(/schemaReady\(database,'manufacturing'\)/g) ?? []).toHaveLength(1); // second probe retired to native schema_ready registry
    const initial = src('initial-physical-stock-count.ts');
    expect(initial).toContain("schemaReady(database,'initial')");
    const rust = src('native_command_sql.rs');
    for (const kind of ['inventory_rd_schema_ready_initial', 'inventory_rd_schema_ready_manufacturing', 'inventory_rd_schema_ready_pos']) expect(rust).toContain(kind);
  });
});
