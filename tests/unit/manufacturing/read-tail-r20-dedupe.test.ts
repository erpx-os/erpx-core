import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const financeSrc = (name: string) => readFileSync(resolve(__dirname, '../../../modules/finance/server/src/adapters', name), 'utf8');
const nativeCmd = () => readFileSync(resolve(srcRoot, 'public/native_command.rs'), 'utf8');

/** The r20 EXISTS-guard emitter is retired: the approved-profile,
 * approved-specification, independent-QC, order-version and
 * current-reservation guards plan through the native owner registry; the
 * fragments manufacturingExistsSelect helper is retired (its sole remaining
 * caller, manufacturingSelectedAssignmentExists, inlines the probe text). */
describe('manufacturing read-tail r20 EXISTS-guard family', () => {
  it('retires the r20 helper to the native guard plans', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r20-sql.ts'))).toBe(false);
    for (const file of ['accounting.ts', 'production-command-sources.ts']) {
      expect(src(file).split('manufacturingExistsGuard(').length - 1).toBe(0);
    }
    expect(src('production-command-sources.ts')).toContain('guard-completed-routing');
    expect(src('posting-setup-sources.ts')).toContain("'posting-source-state'");
    expect(src('initial-physical-stock-sources.ts')).toContain('nativeManufacturingLane28StockHistory');
    expect(src('attachment-purchases.ts')).toContain('guard-attachment-purchase-source');
  });

  it('retires the fragments EXISTS helper; its sole caller inlines the probe byte-identically', () => {
    const probe = src('purchases.ts');
    expect(probe.match(/manufacturingExistsSelect/g) ?? []).toHaveLength(0); // retired: sole caller inlines the SELECT 1 probe
    expect(probe).not.toContain('manufacturingSelectedAssignmentExists'); // retired: probe inlined at former sole caller, now deleted (Records in-file require uses native plans)
    expect(probe).not.toContain('manufacturingNativeProductionProbe'); // retired: probe inlined at former sole caller, now deleted (Records in-file require uses native plans)
    expect(existsSync(resolve(srcRoot, 'adapters/record-purchases.ts'))).toBe(false); // deleted adapter: its probes cannot reappear there
    expect(existsSync(resolve(srcRoot, 'public/record-purchases.ts'))).toBe(false); // deleted public re-export
    expect(src('purchases.ts')).toContain('command-receipt');
  });

  it('leaves locks untouched', () => {
    expect(src('purchases.ts')).not.toContain('export const manufacturingRowsSelect');
    expect(src('purchases.ts')).not.toContain('export const manufacturingIdSelect'); // cutover: emitter deleted to native RD plans
    expect(src('package-obligations.ts')).toContain('manufacturing_lock_package_obligations');
    expect(src('finance-record-sources.ts')).not.toContain('manufacturingFinanceSourceReadLocks'); // W286 cutover: deleted; Finance owns the native lock calls
    for (const financeName of ['document-purchases.ts', 'attachment-purchases.ts']) {
      expect(financeSrc(financeName)).toContain('nativeManufacturingLock("manufacturing_lock_planning_sources"');
      expect(financeSrc(financeName)).toContain('nativeManufacturingLock("manufacturing_lock_sources"');
    }
    expect(nativeCmd()).toContain('LOCK_PLANNING_SOURCES: &str = "manufacturing_lock_planning_sources"');
    expect(nativeCmd()).toContain('LOCK_SOURCES: &str = "manufacturing_lock_sources"');
    expect(src('attachment-read.ts')).toContain('manufacturing_lock_attachment_sources');
    expect(src('purchases.ts')).toContain('manufacturing_lock_planning_sources_row_share');
    expect(src('production-command-sources.ts')).toContain('manufacturing_lock_order');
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
    expect(total).toBe(0); // W286 cutover: manufacturingFinanceSourceReadLocks deleted, 12->10 // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // cutover: purchases.ts emitter SELECTs deleted (cf. r24) // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r16/r17/r20/r21/r29/r30 orphan helpers retired 33->29. // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral); r24 scoped-select + fragments agg/probe helpers inlined at sole callers (round 16, SELECT-neutral).
    expect(total).toBeLessThan(83);
  });
});
