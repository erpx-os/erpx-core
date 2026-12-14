import {existsSync,  readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const financeSrc = (name: string) => readFileSync(resolve(__dirname, '../../../modules/finance/server/src/adapters', name), 'utf8');
const nativeCmd = () => readFileSync(resolve(srcRoot, 'public/native_command.rs'), 'utf8');

/** The former TS journal statement and its private emitters were deleted
 * after the W206 Finance repoint to the native journal source statement
 * (kind `finance-journal-sources`): zero prod consumers remained under
 * modules/. This suite pins that deletion, the surviving native statement
 * plus lock set, and the SELECT KPI drop 12->10. */
describe('manufacturing read-tail r27 journal projection family', () => {
  it('deletes the TS journal statement and both private emitters', () => {
    const source = src('finance-record-sources.ts');
    expect(source).not.toContain('manufacturingFinanceRecordSources');
    expect(source).not.toContain('manufacturingJournalSelect');
    expect(source).not.toContain('manufacturingSumSelect');
    expect(source).not.toContain('const journal=');
    expect(source).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
  });

  it('keeps the native journal statement and locks with no text-only emitter', () => {
    const source = src('finance-record-sources.ts');
    expect(source).toContain('export function manufacturingFinanceJournalSourceStatement()');
    expect(source).toContain('nativeManufacturingPlan("finance-journal-sources")');
    expect(source).not.toContain('manufacturingFinanceSourceReadLocks'); // W286 cutover: deleted; Finance owns the native lock calls
    for (const financeName of ['document-purchases.ts', 'attachment-purchases.ts']) {
      expect(financeSrc(financeName)).toContain('nativeManufacturingLock("manufacturing_lock_planning_sources"');
      expect(financeSrc(financeName)).toContain('nativeManufacturingLock("manufacturing_lock_sources"');
    }
    expect(nativeCmd()).toContain('LOCK_PLANNING_SOURCES: &str = "manufacturing_lock_planning_sources"');
    expect(nativeCmd()).toContain('LOCK_SOURCES: &str = "manufacturing_lock_sources"');
    expect(source).not.toContain('.replace(');
    expect(source.match(/prepare\(/g) ?? []).toHaveLength(0); // locks now plan through the owner contract
  });

  it('leaves the r4/r11/r15-r26 helpers, locks and FOR UPDATE witness untouched', () => {
    expect(src('purchases.ts')).not.toContain('manufacturingExistsSelect'); // retired: sole caller manufacturingSelectedAssignmentExists inlines the probe
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r20-sql.ts'))).toBe(false); // r20 retired to its native RD plans
    expect(src('purchases.ts')).not.toContain('export const manufacturingJsonbAggSql'); // lane170 proved-correct fix: emitter deleted to native RD plans (cf. r29/r37 absence pins; zero hits in owner TS)
    expect(financeSrc('document-purchases.ts')).toContain('nativeManufacturingLock("manufacturing_lock_planning_sources"');
    expect(nativeCmd()).toContain('LOCK_PLANNING_SOURCES: &str = "manufacturing_lock_planning_sources"');
    expect(src('purchases.ts')).toContain('manufacturing_lock_planning_sources_row_share');
    expect(src('production-command-sources.ts')).toContain('manufacturing_lock_order');
    expect(src('attachment-read.ts')).toContain('manufacturing_lock_attachment_sources');
  });

  it('keeps retirement:ts-statements strictly below the r26 BEFORE=60 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0); // W206 deletion: TS journal emitters removed, 12->10; // lane170: posting member deleted, SELECT-neutral (shared emitter retained) // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r26 left 60; r27 parameterizes the journal projection family 60->58; r28 cost-allocation probe 58->57; r29 scoped EXISTS probe 57->56; r30 scope CTE family 56->55; r31 allowed-select head family 55->53; r32 metric breakdown head 53->52; r34 r15/r23 head fold 52->51; r35 scope-row head fold 51->50; r36 owner-table head fold 50->49; r37 projection-from-source head fold 49->48; r22 native detail-read cut 46->45; purchased-source heads 42->34. // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(total).toBeLessThan(60);
  });
});
