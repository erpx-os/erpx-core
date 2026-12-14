import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

/** The completed-orders and production-cost projections formerly composed a
 * TS-side SQL string (r32 emitter + branchDisplayLabel) solely to pass it to
 * readMetricSources. Raw rows already run via the native RD_* kind plans, and
 * the drilldown now routes by owner/kind, so that dead sql composition is
 * retired; only the values array (native drilldown params) is retained. */
describe('manufacturing read-tail r32 metric breakdown head family', () => {
  it('retires the TS sql composition: no emitter, label fragment or let sql remains', () => {
    const projections = src('executive-metric-projections.ts');
    expect(projections).not.toContain('manufacturingMetricBreakdownSelect');
    expect(projections).not.toContain('branchDisplayLabel');
    expect(projections).not.toContain('let sql');
    expect(projections).not.toContain('source.sql');
    expect(projections).not.toContain('commerceProjectionSources');
    expect(projections).not.toContain('financeProjectionSources');
    expect(projections).not.toContain('organizationProjectionSources');
  });

  it('routes both callers through owner/kind with retained values', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r32-sql.ts'))).toBe(false); // r32 emitter retired
    const projections = src('executive-metric-projections.ts');
    expect(projections).toContain('nativeMetricSources(a, { metric: id, owner: "manufacturing", kind: kind, values: values,');
    expect(projections).toContain('nativeManufacturingReadAll<RawMetricRow>(kind, planScope, sourceDb)');
    expect(projections).toContain('values=[...source.args,...values];');
  });

  it('leaves the r4/r11/r15-r30 helpers and locks untouched', () => {
    expect(src('purchases.ts')).not.toContain('manufacturingExistsSelect'); // retired: sole caller manufacturingSelectedAssignmentExists inlines the probe
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r29-sql.ts'))).toBe(false); // r29 retired to its native RD plans
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r30-sql.ts'))).toBe(false); // r30 retired to its native RD plans
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r31-sql.ts'))).toBe(false); // r31 retired to native RD_ATTACHMENT_PURCHASE_ALLOWED_* / RD_PURCHASE_ASSIGNMENT_* plans
    expect(src('package-obligations.ts')).not.toContain('manufacturingCostAllocationProbe'); // r28 retired to the native RD_PACKAGE_OBLIGATIONS_FACTS plan
    expect(src('executive-metric-projections.ts')).not.toContain('const branchDisplayLabel ='); // retired with dead TS sql branch; native RD_* plans carry the label
    expect(src('production-command-sources.ts')).toContain('manufacturing_lock_order');
    expect(src('purchases.ts')).toContain('manufacturing_lock_planning_sources_row_share');
    expect(src('package-obligations.ts')).toContain('manufacturing_lock_package_obligations');
  });

  it('keeps retirement:ts-statements strictly below the r31 BEFORE=53 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0); // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // r32 owner/kind cutover: dead TS sql branch (branchDisplayLabel SELECT + emitter SELECT) removed 15->13. // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r31 helper retired to native RD plans 34->33; r31 left 53; r32 parameterizes the metric breakdown head family 53->52; r34 r15/r23 head fold 52->51; r35 scope-row head fold 51->50; r36 owner-table head fold 50->49; r37 projection-from-source head fold 49->48; r22 native detail-read cut 46->45; purchased-source heads 42->34; bool-full/attachment-actor slice 27->26; posting-eng bridge mirror 26->34. // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(total).toBeLessThan(53);
  });
});
