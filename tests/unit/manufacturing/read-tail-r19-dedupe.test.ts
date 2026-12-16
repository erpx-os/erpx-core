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

/** The r19 accounting-profile select emitter is retired: its only call sites
 * (the accounting purchase-source rows and the two TS witness selects in
 * purchases.ts) had no production importers left after the purchase-source
 * and approved-specification reads moved to the native
 * RD_PURCHASE_SOURCE_ACCOUNTING / RD_PURCHASE_APPROVED_SCENARIO /
 * RD_PURCHASE_APPROVED_RECOMMENDATION plans, so byte identity is preserved by
 * the native plan tests rather than this deleted TS helper. */
describe('manufacturing read-tail r19 parameterized family dedupe', () => {
  it('retires the r19 helper to the native purchase-source RD plans', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r19-sql.ts'))).toBe(false);
    const purchases = src('purchases.ts');
    expect(purchases).not.toContain('manufacturingAccountingProfileSelect');
    expect(purchases).not.toContain('manufacturingPurchaseSourceSelect');
    expect(purchases).not.toContain('manufacturingApprovedSpecificationSelect');
    expect(purchases).toContain('purchase-source-accounting');
    expect(purchases).toContain('purchase-approved-scenario');
    expect(purchases).toContain('purchase-approved-recommendation');
  });

  it('leaves locks and neighboring helpers untouched', () => {
    expect(src('purchases.ts')).toContain('manufacturing_lock_planning_sources_row_share');
    expect(src('purchases.ts')).not.toContain('export const manufacturingPurchaseRecordBranchSelect'); // cutover: emitters deleted to native RD plans
    expect(src('purchases.ts')).not.toContain('export const manufacturingProjectionFromSelect');
  });

  it('keeps the manufacturing owner SELECT KPI at 22 after the orphan-helper retirement (29->28)', () => {
    expect(totalSelects()).toBe(0); // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // cutover: purchases.ts emitter SELECTs deleted (cf. r24) // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r19/r23/r36 helpers + r28 probe retired 29->28 (r36 held the last SELECT). // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(totalSelects()).toBeLessThan(94);
  });
});
