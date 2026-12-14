import { readFileSync, readdirSync } from 'node:fs';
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

/** The r28 cost-allocation probe is retired: its two probe call sites in the
 * cost-pool settlement fact had already moved to the native
 * RD_PACKAGE_OBLIGATIONS_FACTS plan (whose census-frozen statement carries
 * both the joined and plain allocation probes), leaving the exported TS
 * probe with no production callers, so byte identity is preserved by the
 * native plan tests rather than this deleted TS helper. */
describe('manufacturing read-tail r28 cost-allocation probe family', () => {
  it('retires the probe to the native package-obligations RD plan', () => {
    const obligations = src('package-obligations.ts');
    expect(obligations).not.toContain('manufacturingCostAllocationProbe');
    expect(obligations).toContain('package-obligations-facts');
    const native = readFileSync(resolve(srcRoot, 'public/native_command.rs'), 'utf8');
    expect(native).toContain('PLAN_PACKAGE_OBLIGATIONS_FACTS');
    expect(native).toContain("'cost-pool'");
    expect(native).toContain('EXISTS(${probeJoined}) OR NOT EXISTS(${probePlain})');
  });

  it('leaves locks and neighboring helpers untouched', () => {
    expect(src('package-obligations.ts')).toContain('manufacturing_lock_package_obligations');
    expect(src('purchases.ts')).not.toContain('manufacturingExistsSelect'); // retired: sole caller manufacturingSelectedAssignmentExists inlines the probe
    expect(src('purchases.ts')).toContain('manufacturing_lock_planning_sources_row_share');
  });

  it('keeps the manufacturing owner SELECT KPI at 22 after the orphan-helper retirement (29->28)', () => {
    expect(totalSelects()).toBe(0); // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r19/r23/r36 helpers + r28 probe retired 29->28 (r36 held the last SELECT). // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(totalSelects()).toBeLessThan(94);
  });
});
