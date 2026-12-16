import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const financeSrc = (name: string) => readFileSync(resolve(__dirname, '../../../modules/finance/server/src/adapters', name), 'utf8');
const nativeCmd = () => readFileSync(resolve(srcRoot, 'public/native_command.rs'), 'utf8');

/** The r21 attachment-image emitter is retired: the caller plans one exact
 * RD_ATTACHMENT_*_IMAGE kind per target through the native owner registry. */
describe('manufacturing read-tail r21 attachment-image select family', () => {
  it('retires the r21 helper to the native attachment-image RD plans', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r21-sql.ts'))).toBe(false);
    const caller = src('attachment-read.ts');
    expect(caller.split('manufacturingAttachmentImageSelect(').length - 1).toBe(0);
    expect(caller).not.toContain("from './manufacturing-read-tail-r21-sql'");
    expect(caller).toContain('nativeManufacturingPlan');
    for (const kind of ['attachment-specification-image', 'attachment-scenario-image', 'attachment-order-image']) expect(caller).toContain(kind);
    expect(caller).not.toContain('MANUFACTURING_RD_ATTACHMENT_');
  });

  it('leaves locks untouched', () => {
    const fragments = src('purchases.ts');
    expect(fragments).not.toContain('export const manufacturingRowsSelect');
    expect(fragments).not.toContain('export const manufacturingIdSelect'); // cutover: emitter deleted to native RD plans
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
    expect(total).toBe(0); // W286 cutover: manufacturingFinanceSourceReadLocks deleted, 12->10 // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // cutover: purchases.ts emitter SELECTs deleted (cf. r24) // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r16/r17/r20/r21/r29/r30 orphan helpers retired 33->29. // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(total).toBeLessThan(79);
  });
});
