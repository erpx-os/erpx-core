import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const adapter = (name: string) => new URL(`../../../modules/manufacturing/server/src/adapters/${name}`, import.meta.url);
const financeAdapter = (name: string) => new URL(`../../../modules/finance/server/src/adapters/${name}`, import.meta.url);
const registry = new URL('../../../modules/manufacturing/server/src/public/native_command.rs', import.meta.url);

/** Native commerce output-product join, expanded exactly as the retired r15
 * callers passed it. */
const JP = 'JOIN commerce_products p ON p.id=s.output_product_id';

const ORDERS = `SELECT o.*,s.name specification_name,p.name output_name FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id ${JP} WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) ORDER BY o.updated_at DESC`;
const SCOPED = `SELECT o.*,s.output_product_id,s.batch_quantity_milli,p.tracking_mode output_tracking_mode FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id ${JP} WHERE o.id=? AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?)`;
const DETAILED = `SELECT o.*,s.name specification_name,s.mode,p.name output_name,p.tracking_mode output_tracking_mode FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id ${JP} WHERE o.id=? AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?)`;
const OPEN = `SELECT o.*,s.name specification_name FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id WHERE o.company_id=? AND o.status NOT IN ('completed','cancelled') AND (?::text IS NULL OR o.branch_id=?) ORDER BY o.updated_at DESC`;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('manufacturing read-tail r15 order-join family retirement', () => {
  it('pins all four order readers byte-identically in the native owner registry', async () => {
    const native = await readFile(registry, 'utf8');
    for (const sql of [ORDERS, SCOPED, DETAILED, OPEN]) expect(native).toContain(sql);
    for (const kind of ['RD_ORDERS', 'RD_ORDER_DETAIL', 'RD_SCOPED_ORDER', 'RD_OPEN_ORDERS']) {
      expect(native).toContain(kind);
    }
  });

  it('routes every family call site through a closed native kind with no residual SQL', async () => {
    const target = await readFile(adapter('production-command-sources.ts'), 'utf8');
    expect(target).not.toContain("from './manufacturing-read-tail-r15-sql'");
    expect(target).not.toContain('manufacturingOrderJoinSelect(');
    for (const kind of ['orders', 'order-detail', 'scoped-order', 'open-orders']) {
      expect(target).toContain(kind);
    }
    for (const inline of [
      '`SELECT o.*,s.name specification_name,p.name output_name FROM manufacturing_orders o JOIN',
      '`SELECT o.*,s.output_product_id,s.batch_quantity_milli,p.tracking_mode output_tracking_mode FROM manufacturing_orders',
      '`SELECT o.*,s.name specification_name,s.mode,p.name output_name,p.tracking_mode output_tracking_mode FROM manufacturing_orders',
      '"SELECT o.*,s.name specification_name FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id WHERE',
    ]) expect(target).not.toContain(inline);
  });

  it('retires the text-only r15 oracle and leaves locks/native witnesses untouched', async () => {
    for (const sql of [ORDERS, SCOPED, DETAILED, OPEN]) {
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    const target = await readFile(adapter('production-command-sources.ts'), 'utf8');
    expect(target).toContain('manufacturing_lock_order');
    const locks = await readFile(adapter('finance-record-sources.ts'), 'utf8');
    expect(locks).not.toContain('manufacturingFinanceSourceReadLocks'); // W286 cutover: deleted; Finance owns the native lock calls
    for (const financeName of ['document-purchases.ts', 'attachment-purchases.ts']) {
      const finance = await readFile(financeAdapter(financeName), 'utf8');
      expect(finance).toContain('nativeManufacturingLock("manufacturing_lock_planning_sources"');
      expect(finance).toContain('nativeManufacturingLock("manufacturing_lock_sources"');
    }
    const native = await readFile(registry, 'utf8');
    expect(native).toContain('LOCK_PLANNING_SOURCES: &str = "manufacturing_lock_planning_sources"');
    expect(native).toContain('LOCK_SOURCES: &str = "manufacturing_lock_sources"');
  });

  it('keeps the manufacturing owner SELECT KPI at the post-retirement baseline', async () => {
    const files = await tsFiles(new URL('../../../modules/manufacturing/server/src/', import.meta.url));
    let count = 0;
    for (const file of files) count += (await readFile(file, 'utf8')).split('SELECT').length - 1;
    expect(count).toBe(0); // W286 cutover: manufacturingFinanceSourceReadLocks deleted, 12->10 // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // attachment-image native cut 30->28; executive-cost native cut 28->27 // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(count).toBeLessThan(99);
  });
});
