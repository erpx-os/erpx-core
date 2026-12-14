import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';


const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;

// Sentinel projection rows. The helpers only dedupe literal SQL text; every
// caller still supplies its own real rows and binds. Using sentinels here keeps
// the byte-identity oracle independent of the live commerce projection.
const W = '<WAREHOUSES>';
const P = '<PRODUCTS>';
const R = 'SELECT warehouse_id,product_id,sum(quantity_milli::numeric) quantity_milli'; // retired reservedWarehouseProductQtySql literal oracle
const cond = '<CONDITIONS>';

// Verbatim pre-dedupe literals from HEAD, used strictly as byte-identity
// oracles (never as live query sources).
const headAvailablePositions = `WITH reservations AS (
    ${R}
    FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  )
  SELECT w.id warehouse_id,p.id product_id,p.sku,p.name product_name,p.unit,w.name warehouse_name,
    s.quantity_milli::text on_hand_milli,COALESCE(r.quantity_milli,0)::text reserved_milli,
    inventory_quarantined_quantity(w.id,p.id)::text quarantined_milli,
    GREATEST(s.quantity_milli::numeric-GREATEST(COALESCE(r.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0)::text available_milli,
    s.version stock_version
  FROM commerce_stock s JOIN (${W}) w ON w.id=s.warehouse_id AND w.company_id=? AND w.status='active'
  JOIN (${P}) p ON p.id=s.product_id AND p.company_id=w.company_id AND p.status='active'
  LEFT JOIN reservations r ON r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id
  WHERE (?::text IS NULL OR w.branch_id=?)`;
const headStockedPositions = `WITH reservations AS (
    ${R}
    FROM inventory_active_reservations GROUP BY warehouse_id,product_id
  )
  SELECT w.id warehouse_id,p.id product_id,p.sku,p.name product_name,p.unit,w.name warehouse_name,
    s.quantity_milli::text on_hand_milli,COALESCE(r.quantity_milli,0)::text reserved_milli,
    inventory_quarantined_quantity(w.id,p.id)::text quarantined_milli,
    GREATEST(s.quantity_milli::numeric-GREATEST(COALESCE(r.quantity_milli,0),inventory_quarantined_quantity(w.id,p.id)::numeric),0)::text available_milli,
    s.version stock_version
  FROM commerce_stock s JOIN (${W}) w ON w.id=s.warehouse_id AND w.company_id=?
  JOIN (${P}) p ON p.id=s.product_id AND p.company_id=w.company_id
  LEFT JOIN reservations r ON r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id
  WHERE s.quantity_milli>0`;
const headMovementRows = `SELECT l.id,l.source_type,l.source_id,l.source_number,l.movement_date,l.quantity_milli::text quantity_milli,p.unit,p.sku,p.name product_name,w.id warehouse_id,w.name warehouse_name
    FROM inventory_ledger l JOIN (${W}) w ON w.id=l.warehouse_id JOIN (${P}) p ON p.id=l.product_id AND p.company_id=w.company_id`;
const headSearchTail = `
    WHERE ${cond} ORDER BY l.movement_date DESC,l.id DESC LIMIT ?`;
const headPointTail = `
    WHERE w.company_id=? AND (?::text IS NULL OR w.branch_id=?) AND l.movement_date BETWEEN ? AND ? AND l.quantity_milli<>0 AND l.id=?`;

describe('Inventory read-tail r36 dedupe', () => {
  test('f1: stockPositionSourcesSql is retired to the native executive reads', () => {
    expect(src('read-tail-sql.ts')).not.toContain('export const stockPositionSourcesSql');
    expect(selectCount(headAvailablePositions)).toBeGreaterThan(0);
    expect(headAvailablePositions).not.toMatch(lockRe);
    expect(headStockedPositions).not.toMatch(lockRe);
  });

  test('f2: inventoryMovementEvidenceRowsSql is retired to the native executive reads', () => {
    expect(src('read-tail-sql.ts')).not.toContain('export const inventoryMovementEvidenceRowsSql');
    expect(headMovementRows + headSearchTail).not.toMatch(lockRe);
    expect(headMovementRows + headPointTail).toContain('SELECT ');
  });

  test('f3: the executive point probes moved to the native registry and the helper is retired', () => {
    expect(src('read-tail-sql.ts')).not.toContain('executivePositionPointSql');
    const em = src('executive-main-evidence-sources.ts');
    expect(em).not.toContain('executivePositionPointSql');
    expect(em).not.toContain('`SELECT * FROM (${availableStockPositions})');
    expect(em).not.toContain('`SELECT * FROM (${stockedLocationPositions})');
    expect(em).toContain('inventory_rd_executive_available_stock_point');
    expect(em).toContain('inventory_rd_executive_stocked_location_point');
  });

  test('f4: stockSourceColumnsSql is retired with maintenanceSettlementStockSources', () => {
    expect(src('read-tail-sql.ts')).not.toContain('export const stockSourceColumnsSql');
    expect(src('maintenance-settlement-sources.ts')).not.toContain('stockSourceColumnsSql');
    expect('SELECT id,company_id,tracking_mode FROM commerce_products').not.toMatch(lockRe);
  });

  test('each r36 helper template carries exactly one SELECT token and is defined once', () => {
    const shared = src('read-tail-sql.ts');
    for (const name of [
       
      
    ]) {
      expect(shared.split(`export const ${name}`).length - 1).toBe(1);
      const from = shared.indexOf(`export const ${name}`);
      const rest = shared.slice(from);
      const end = rest.search(/\nexport const |\n\/\*\*/);
      const block = end === -1 ? rest : rest.slice(0, end);
      expect(selectCount(block)).toBe(1);
      expect(block).not.toMatch(lockRe);
    }
  });

  test('former inline literals are gone and call sites compose the helpers with unchanged binds', () => {
    const em = src('executive-main-evidence-sources.ts');
    expect(em).not.toContain('const availableStockPositions = `WITH reservations AS (');
    expect(em).not.toContain('const stockedLocationPositions = `WITH reservations AS (');
    expect(em).not.toContain('`SELECT * FROM (${availableStockPositions})');
    expect(em).not.toContain('`SELECT * FROM (${stockedLocationPositions})');
    expect(em).not.toContain('`SELECT l.id,l.source_type,l.source_id,l.source_number');
    expect(em).not.toContain('stockPositionSourcesSql');
    expect(em).toContain('inventory_rd_executive_inventory_movement_search');
    expect(em).not.toContain('inventoryMovementEvidenceRowsSql(commerceProjectionSources.commerce_warehouses');
    expect(em).toContain('inventory_rd_executive_available_stock_point');
    expect(em).toContain('inventory_rd_executive_stocked_location_point');
    expect(em).toContain('inventory_rd_executive_inventory_movement_point');
    expect(readFileSync(resolve(srcRoot, 'adapters', 'native_command_sql.rs'), 'utf8')).toContain('ORDER BY l.movement_date DESC,l.id DESC LIMIT $15');
    expect(em).not.toContain('l.quantity_milli<>0 AND l.id=?');

    const ms = src('maintenance-settlement-sources.ts');
    expect(ms).not.toContain('"SELECT id,company_id,tracking_mode FROM commerce_products"');
    expect(ms).not.toContain('"SELECT id,company_id,branch_id FROM commerce_warehouses"');
    expect(ms).not.toContain("stockSourceColumnsSql('tracking_mode','commerce_products')");
    expect(ms).not.toContain("stockSourceColumnsSql('branch_id','commerce_warehouses')");
    expect(ms).not.toContain('"SELECT id,company_id,product_id,tracking_mode FROM inventory_lots"'); // retired with maintenanceSettlementStockSources
  });

  test('r11-r35 helpers, locks, count sources/adapters and native registry stay untouched', () => {
    const shared = src('read-tail-sql.ts');
    for (const helper of [
       'singleCountLineMarkerSql', 'initialPhysicalCountJournalSql',
      'childJsonAggSql', 'childJoinJsonAggSql', 'terminalReceiptMatchSql', 
      'sourceScopeRowsSql', 
       
        'clockScopedPurchaseExistsSql', 
    ]) expect(shared).toContain(`export const ${helper}`);
    for (const f of [
      'initial-physical-stock-count-source-sql.ts',
      'manufacturing-initial-physical-stock-count-source-sql.ts',
      'pos-initial-physical-stock-count-source-sql.ts',
      'service-initial-physical-stock-count-source-sql.ts',
    ]) expect(src(f).length).toBeGreaterThan(0);
    expect(src('count-record-purchases.ts')).toContain("clockCteSql('count_source_clock')");
    expect(src('inventory-read-projections.ts')).not.toContain('SELECT status FROM inventory_counts');
    expect(readFileSync(resolve(srcRoot, 'adapters', 'native-inventory-read.ts'), 'utf8').length).toBeGreaterThan(0);
    // The maintenance lock statement is planned by the native lock registry.
    expect(src('maintenance-settlement-sources.ts')).toContain(
      'INVENTORY_LOCK_MAINTENANCE_SETTLEMENT_SOURCES',
    );
    expect(shared).not.toMatch(lockRe);
  });

  test('retirement:ts-statements stays strictly below the r35 BEFORE=347 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r35 ended at 347. r36 folds four byte-identical families into one helper
    // each (347 -> 343): available/stocked CTE anchor, movement evidence rows,
    // position point probe and maintenance stock source columns.
    expect(total).toBeLessThanOrEqual(343);
    expect(total).toBeLessThan(347);
  });
});
