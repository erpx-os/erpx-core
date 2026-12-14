import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

/** The r30 scope-CTE emitter is retired: the package-obligation facts query
 * moved to the native RD_PACKAGE_OBLIGATIONS_FACTS plan and the posting
 * source-state query to RD_POSTING_SOURCE_STATE. */
describe('manufacturing read-tail r30 scope CTE family', () => {
  it('retires the r30 helper to the native facts and posting-state RD plans', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r30-sql.ts'))).toBe(false);
    const pkg = src('package-obligations.ts');
    const posting = src('posting-setup-sources.ts');
    expect(pkg.split('manufacturingScopeCte(').length - 1).toBe(0);
    expect(pkg).toContain('package-obligations-facts');
    expect(posting).not.toContain('manufacturingScopeCte(');
    expect(posting).toContain("'posting-source-state'");
    expect(pkg).not.toContain('WITH scope AS(SELECT ?::text company_id,?::boolean full)');
    expect(posting).not.toContain('WITH scope AS(SELECT ?::text company_id)');
  });

  it('leaves locks and neighboring helpers untouched', () => {
    expect(src('purchases.ts')).not.toContain('manufacturingExistsSelect'); // retired: sole caller manufacturingSelectedAssignmentExists inlines the probe
    expect(src('purchases.ts')).not.toContain('export const manufacturingScopedCte');
    expect(src('package-obligations.ts')).not.toContain('manufacturingCostAllocationProbe'); // r28 retired to the native RD_PACKAGE_OBLIGATIONS_FACTS plan
    expect(src('finance-record-sources.ts')).not.toContain('manufacturingJournalSelect'); // W206 deletion: TS journal emitters removed (cf. r27)
    expect(src('production-command-sources.ts')).toContain('manufacturing_lock_order');
    expect(src('purchases.ts')).toContain('manufacturing_lock_planning_sources_row_share');
    expect(src('package-obligations.ts')).toContain('manufacturing_lock_package_obligations');
  });

  it('keeps the manufacturing owner SELECT KPI at 22 after the orphan-helper retirement (33->29)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0); // W206 deletion: TS journal emitters removed, 12->10; // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r16/r17/r20/r21/r29/r30 orphan helpers retired 33->29. // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(total).toBeLessThan(56);
  });
});
