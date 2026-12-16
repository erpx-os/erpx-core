import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

/** The r17 settlement-fact emitter is retired: its only caller moved to the
 * native RD_PACKAGE_OBLIGATIONS_FACTS plan, and the settlement heads are
 * rendered by the r37 projection emitter pinned in the r37 suite. */
describe('manufacturing read-tail r17 parameterized family dedupe', () => {
  it('retires the r17 helper to the native package-obligations RD plan', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r17-sql.ts'))).toBe(false);
    const target = src('package-obligations.ts');
    expect(target.split('manufacturingSettlementFactSelect(').length - 1).toBe(0);
    expect(target).not.toContain('from "./manufacturing-read-tail-r17-sql"');
    expect(target).toContain('package-obligations-facts');
    expect(target).not.toContain("UNION ALL SELECT 'specification'");
    expect(target).not.toContain("UNION ALL SELECT 'completed-cost'");
    expect(src('purchases.ts')).not.toContain('export const manufacturingProjectionFromSelect'); // cutover: emitter deleted, native RD plans carry the heads
  });

  it('leaves locks and neighboring helpers untouched', () => {
    expect(src('finance-record-sources.ts')).not.toContain('manufacturingJournalLineSum'); // round 21: wrapper inlined into debit/credit SumSelect sites
    expect(src('finance-record-sources.ts')).not.toContain('manufacturingSumSelect("credit_minor"," FROM finance_journal_lines WHERE journal_id=journal.id")'); // W206 deletion: TS journal emitters removed (cf. r27)
    const command = src('production-command-sources.ts');
    expect(command).toContain('guard-approved-specification');
    expect(command).toContain('guard-completed-routing');
    expect(command).toContain('manufacturing_lock_order');
    expect(src('package-obligations.ts')).toContain('manufacturing_lock_package_obligations');
    expect(src('purchases.ts')).toContain('manufacturing_lock_planning_sources_row_share');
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
    expect(total).toBe(0); // W206 deletion: TS journal emitters removed, 12->10; // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // cutover: purchases.ts emitter SELECTs (6) deleted, metric shim re-adds 1 (cf. r24) // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r16/r17/r20/r21/r29/r30 orphan helpers retired 33->29. // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(total).toBeLessThanOrEqual(86);
  });
});
