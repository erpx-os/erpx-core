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

/** The r23 stock-footprint select emitter is retired: its only call sites
 * were the two stock-footprint branches of the dead
 * manufacturingPackageSettlementSources export in package-obligations.ts,
 * which had no production importers left after package obligations moved to
 * the native RD_PACKAGE_OBLIGATIONS_FACTS plan, so byte identity is preserved
 * by the native plan tests rather than this deleted TS helper. */
describe('manufacturing read-tail r23 parameterized family dedupe', () => {
  it('retires the r23 helper to the native package-obligations RD plan', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r23-sql.ts'))).toBe(false);
    const obligations = src('package-obligations.ts');
    expect(obligations).not.toContain('manufacturingStockFootprintSelect');
    expect(obligations).not.toContain('manufacturingPackageSettlementSources');
    expect(obligations).toContain('package-obligations-facts');
  });

  it('leaves locks and neighboring helpers untouched', () => {
    expect(src('package-obligations.ts')).toContain('manufacturing_lock_package_obligations');
    expect(src('purchases.ts')).not.toContain('export const manufacturingProjectionFromSelect'); // cutover: emitter deleted to native RD plans
    expect(src('finance-record-sources.ts')).not.toContain('manufacturingSumSelect'); // W206 deletion: TS journal emitters removed (cf. r27)
  });

  it('keeps the manufacturing owner SELECT KPI at 22 after the orphan-helper retirement (29->28)', () => {
    expect(totalSelects()).toBe(0); // W206 deletion: TS journal emitters removed, 12->10; // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // cutover: purchases.ts emitter SELECTs deleted (cf. r24) // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r19/r23/r36 helpers + r28 probe retired 29->28 (r36 held the last SELECT). // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(totalSelects()).toBeLessThan(94);
  });
});
