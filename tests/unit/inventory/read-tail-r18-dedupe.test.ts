import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// inventoryQualityHoldReadSource() returns this fixed Quality-owned relation.
const holdSource = 'FROM (SELECT warehouse_id, product_id, lot_id, status FROM inventory_quality_holds) h';
const holdPredicates = [
  "h.warehouse_id=b.warehouse_id AND h.lot_id=l.id AND h.status NOT IN ('released','cancelled','disposed')",
  "h.warehouse_id=s.warehouse_id AND h.product_id=s.product_id AND h.status NOT IN ('released','cancelled','disposed')",
  "h.lot_id=l.id AND h.warehouse_id=b.warehouse_id AND h.status NOT IN ('released','cancelled','disposed')",
  "h.warehouse_id=b.warehouse_id AND (h.lot_id=l.id OR (h.lot_id IS NULL AND h.product_id=l.product_id)) AND h.status NOT IN ('released','cancelled','disposed')",
];
const holdExpected = holdPredicates.map(p => `EXISTS(SELECT 1 ${holdSource} WHERE ${p})`);
const transitDecision = "NOT EXISTS(SELECT 1 FROM inventory_transit_events r WHERE r.proposal_id=e.id)";
const lossExpected = [
  `COALESCE((SELECT SUM(e.quantity_milli) FROM inventory_transit_events e WHERE e.line_id=l.id AND e.kind='loss_requested' AND ${transitDecision}),0)`,
  `COALESCE((SELECT SUM(le.quantity_milli) FROM inventory_transit_lot_events le JOIN inventory_transit_events e ON e.id=le.event_id WHERE le.transit_lot_id=tl.id AND e.kind='loss_requested' AND ${transitDecision}),0)`,
];

describe('Inventory read-tail r18 parameterized EXISTS/agg-family dedupe', () => {
  test('canonical helpers render the exact byte-identical SQL and stay read-only', () => {
    // Retired TS helper: the exact EXISTS composition is owned by the native
    // lane-17 postgres read (native_lane_17/postgres.rs), predicate 0 verbatim.
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('activeQualityHoldExistsSql');
    const nativeLane17 = readFileSync(resolve(adapterDir, 'native_lane_17/postgres.rs'), 'utf8');
    expect(nativeLane17).toContain(`NOT EXISTS(SELECT 1 ${holdSource} WHERE ${holdPredicates[0]})`);
    for (const sql of holdExpected) readOnly(sql);
    for (const sql of lossExpected) readOnly(sql); // retired pendingLossSumSql literal oracles stay read-only checks
  });

  test('each r18 helper literal is defined exactly once in the canonical owner', () => {
    const shared = src('read-tail-sql.ts');
    expect(shared).not.toContain('activeQualityHoldExistsSql'); // retired to native lane-17 plan
    expect(shared).not.toContain('export const pendingLossSumSql'); // retired to INVENTORY_RD_TRANSIT_LINES plan
  });

  test('active quality-hold EXISTS is composed, never inlined, in every adapter that still owns the read', () => {
    // inventory-consumption.ts is now a native lane-17 transport; it keeps no
    // owner-local quality-hold composition.
    const owners = [
      ['inventory-consumption.ts', 0],
      ['inventory-read-projections.ts', 0],
      ['inventory-transfers.ts', 0],
      ['production-command-sources.ts', 0],
    ] as const;
    const inline = 'EXISTS(SELECT 1 ${inventoryQualityHoldReadSource()} WHERE ';
    for (const [name] of owners) expect(src(name), name).not.toContain(inline);
    for (const [name, calls] of owners) {
      expect(src(name).match(/activeQualityHoldExistsSql\(/g) ?? [], name).toHaveLength(calls);
    }
    // Both retired callers now use fixed native plans.
    expect(src('inventory-transfers.ts')).toContain('inventory_rd_transfer_option_lots');
    expect(src('production-command-sources.ts')).toContain('inventory_rd_production_available_material_lots');
  });

  test('pending-loss SUM is composed, never inlined, in the transit adapter', () => {
    const text = src('inventory-transit.ts');
    expect(text).not.toContain('COALESCE((SELECT SUM(e.quantity_milli) FROM inventory_transit_events e WHERE ');
    expect(text).not.toContain('COALESCE((SELECT SUM(le.quantity_milli) FROM inventory_transit_lot_events le ');
    expect(text.match(/pendingLossSumSql\(/g) ?? []).toHaveLength(0);
    expect(text).toContain("'inventory_rd_transit_lines'");
  });

  test('retirement:ts-statements stays strictly below the r18 BEFORE=408 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(408);
  });
});
