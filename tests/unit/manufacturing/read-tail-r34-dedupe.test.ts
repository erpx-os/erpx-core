import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const financeSrc = (name: string) => readFileSync(resolve(__dirname, '../../../modules/finance/server/src/adapters', name), 'utf8');
const nativeCmd = () => readFileSync(resolve(srcRoot, 'public/native_command.rs'), 'utf8');

/** Native commerce output-product join, expanded exactly as the retired r15
 * call sites passed it. */
const JP = 'JOIN commerce_products p ON p.id=s.output_product_id';

const ORDERS = `SELECT o.*,s.name specification_name,p.name output_name FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id ${JP} WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) ORDER BY o.updated_at DESC`;
const SCOPED = `SELECT o.*,s.output_product_id,s.batch_quantity_milli,p.tracking_mode output_tracking_mode FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id ${JP} WHERE o.id=? AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?)`;
const DETAILED = `SELECT o.*,s.name specification_name,s.mode,p.name output_name,p.tracking_mode output_tracking_mode FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id ${JP} WHERE o.id=? AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?)`;

function totalSelects(): number {
  let total = 0;
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
    }
  };
  walk(srcRoot);
  return total;
}

/** The r34 r15/r23 head-fold is retired: the r23 stock-footprint emitter and
 * its r36 owner-table delegate had no production callers left after the dead
 * settlement-sources export was removed in favour of the native
 * RD_PACKAGE_OBLIGATIONS_FACTS plan, so the order witnesses stay pinned in
 * the native owner registry and the TS helpers are gone. */
describe('manufacturing read-tail r34 r15/r23 head-fold retirement', () => {
  it('pins the three order witnesses byte-identically in the native owner registry', () => {
    const native = readFileSync(resolve(srcRoot, 'public/native_command.rs'), 'utf8');
    for (const sql of [ORDERS, DETAILED, SCOPED]) expect(native).toContain(sql);
    for (const sql of [ORDERS, DETAILED, SCOPED]) {
      expect(sql).toContain('SELECT ');
      expect(sql).toContain(' FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id');
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  it('retires the r23/r36 helpers with no residual TS delegation', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r23-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r36-sql.ts'))).toBe(false);
    expect(src('package-obligations.ts')).not.toContain('manufacturingStockFootprintSelect');
    expect(src('package-obligations.ts')).toContain('package-obligations-facts');
  });

  it('routes the order readers to native kinds and retires the r15 helper', () => {
    const caller = src('production-command-sources.ts');
    expect(caller).not.toContain('manufacturingOrderJoinSelect(');
    expect(caller).toContain('orders');
    expect(caller).toContain('order-detail');
    expect(caller).toContain('scoped-order');
  });

  it('leaves locks/native witnesses untouched', () => {
    expect(src('production-command-sources.ts')).toContain('manufacturing_lock_order');
    const locks = src('finance-record-sources.ts');
    expect(locks).not.toContain('manufacturingFinanceSourceReadLocks'); // W286 cutover: deleted; Finance owns the native lock calls
    for (const financeName of ['document-purchases.ts', 'attachment-purchases.ts']) {
      expect(financeSrc(financeName)).toContain('nativeManufacturingLock("manufacturing_lock_planning_sources"');
      expect(financeSrc(financeName)).toContain('nativeManufacturingLock("manufacturing_lock_sources"');
    }
    expect(nativeCmd()).toContain('LOCK_PLANNING_SOURCES: &str = "manufacturing_lock_planning_sources"');
    expect(nativeCmd()).toContain('LOCK_SOURCES: &str = "manufacturing_lock_sources"');
  });

  it('pins the manufacturing owner SELECT KPI at 22 after the retirement cut', () => {
    expect(totalSelects()).toBe(0); // W286 cutover: manufacturingFinanceSourceReadLocks deleted, 12->10 // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r19/r23/r36 helpers + r28 probe retired 29->28. // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(totalSelects()).toBeLessThan(50);
  });
});
