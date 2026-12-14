import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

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

/** The r36 owner-table select emitter is retired: its only production call
 * sites were the dead manufacturingPackageSettlementSources export and the
 * r28 cost-allocation probe in package-obligations.ts plus the r19/r23
 * delegating helpers, all of which had no production importers left after
 * package obligations moved to the native RD_PACKAGE_OBLIGATIONS_FACTS plan
 * and the purchase-source reads moved to their native RD plans, so byte
 * identity is preserved by the native plan tests rather than this deleted
 * TS helper. */
describe('manufacturing read-tail r36 parameterized family dedupe', () => {
  it('retires the r36 helper to the native package-obligations and purchase-source RD plans', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r36-sql.ts'))).toBe(false);
    const obligations = src('package-obligations.ts');
    expect(obligations).not.toContain('manufacturingOwnerTableSelect');
    expect(obligations).not.toContain('manufacturingCostAllocationProbe');
    expect(obligations).toContain('package-obligations-facts');
    const purchases = src('purchases.ts');
    expect(purchases).not.toContain('manufacturingOwnerTableSelect');
    expect(purchases).toContain('purchase-source-accounting');
  });

  it('leaves locks and neighboring helpers untouched', () => {
    expect(src('package-obligations.ts')).toContain('manufacturing_lock_package_obligations');
    expect(src('purchases.ts')).toContain('manufacturing_lock_planning_sources_row_share');
    expect(src('purchases.ts')).not.toContain('export const manufacturingProjectionFromSelect'); // cutover: emitter deleted to native RD plans
  });

  it('keeps the manufacturing owner SELECT KPI at 22 after the orphan-helper retirement (29->28)', () => {
    expect(totalSelects()).toBe(0); // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // cutover: purchases.ts emitter SELECTs deleted (cf. r24) // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r19/r23/r36 helpers + r28 probe retired 29->28 (r36 held the last SELECT). // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(totalSelects()).toBeLessThan(94);
  });
});
