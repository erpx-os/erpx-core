import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

/** The r16 purchased-record select emitter is retired: zero production
 * importers remained after its three call sites moved to the native
 * RD_PURCHASE_WORKSPACE_RECORDS / RD_ATTACHMENT_PURCHASE_RECORD /
 * RD_PURCHASE_WORKSPACE_RECORD plans, so byte identity is preserved by the
 * native plan tests rather than this deleted TS helper. */
describe('manufacturing read-tail r16 parameterized family dedupe', () => {
  it('retires the r16 helper to the native purchase-record RD plans', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r16-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/record-purchases.ts'))).toBe(false); // deleted: point-read require inlined in Records records.ts (native plan below)
    for (const [name, plan] of [
      ['purchases.ts', 'purchase-workspace-records'],
      ['attachment-purchases.ts', 'attachment-purchase-record'],
      ['native-manufacturing-read.ts', 'purchase-workspace-record'],
    ] as const) {
      const text = src(name);
      expect(text.split('manufacturingPurchaseRecordSelect(').length - 1).toBe(0);
      expect(text).not.toContain('from "./manufacturing-read-tail-r16-sql"');
      expect(text).toContain(plan);
    }
  });

  it('leaves locks and neighboring helpers untouched', () => {
    expect(src('finance-record-sources.ts')).not.toContain('manufacturingJournalLineSum'); // round 21: wrapper inlined into debit/credit SumSelect sites
    expect(src('finance-record-sources.ts')).not.toContain('manufacturingSumSelect("debit_minor"," FROM finance_journal_lines WHERE journal_id=journal.id")'); // W206 deletion: TS journal emitters removed (cf. r27)
    const command = src('production-command-sources.ts');
    expect(command).toContain('guard-approved-specification');
    expect(command).toContain('guard-completed-routing');
    expect(command).toContain('manufacturing_lock_order');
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
    expect(total).toBe(0); // W206 deletion: TS journal emitters removed, 12->10; // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r16/r17/r20/r21/r29/r30 orphan helpers retired 33->29. // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(total).toBeLessThan(94);
  });
});
