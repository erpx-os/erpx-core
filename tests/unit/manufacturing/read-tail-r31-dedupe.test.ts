import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

/** The r31 allowed-select emitter (`SELECT <predicate> allowed`) is retired:
 * zero production importers remained after its three call sites moved to the
 * native RD_ATTACHMENT_PURCHASE_ALLOWED_* / RD_PURCHASE_ASSIGNMENT_* plans
 * (Rust `native_command.rs`), so the byte-identical rendering assertions are
 * preserved by the native plan tests rather than this deleted TS helper. */
describe('manufacturing read-tail r31 allowed-select head family', () => {
  it('retires the r31 helper to the native allowed/assignment RD plans', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r31-sql.ts'))).toBe(false); // r31 retired to native RD_ATTACHMENT_PURCHASE_ALLOWED_* / RD_PURCHASE_ASSIGNMENT_* plans
    const attachment = src('attachment-purchases.ts');
    const purchases = src('purchases.ts');
    expect(attachment.split('manufacturingAllowedSelect(').length - 1).toBe(0);
    expect(attachment).toContain('attachment-purchase-allowed-read');
    expect(attachment).toContain('attachment-purchase-allowed-write');
    expect(attachment).not.toContain('MANUFACTURING_RD_ATTACHMENT_PURCHASE_');
    expect(purchases.split('manufacturingAllowedSelect(').length - 1).toBe(0);
    expect(purchases).toContain('purchase-assignment-read');
    expect(purchases).toContain('purchase-assignment-write');
    expect(purchases).toContain('purchase-assignment-review');
    expect(attachment).not.toContain('`SELECT ${sourcePredicate(');
    expect(purchases).not.toContain('`SELECT ${assignmentReadSql(');
    expect(purchases).not.toContain('"SELECT (jsonb_array_length(');
  });

  it('leaves the r4/r11/r15-r30 helpers, locks and FOR UPDATE witness untouched', () => {
    expect(src('purchases.ts')).not.toContain('manufacturingExistsSelect'); // retired: sole caller manufacturingSelectedAssignmentExists inlines the probe
    expect(src('purchases.ts')).not.toContain('export const manufacturingScopedCte');
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r29-sql.ts'))).toBe(false); // r29 retired to its native RD plans
    expect(existsSync(resolve(srcRoot, 'adapters/manufacturing-read-tail-r30-sql.ts'))).toBe(false); // r30 retired to its native RD plans
    expect(src('package-obligations.ts')).not.toContain('manufacturingCostAllocationProbe'); // r28 retired to the native RD_PACKAGE_OBLIGATIONS_FACTS plan
    expect(src('finance-record-sources.ts')).not.toContain('manufacturingJournalSelect'); // W206 deletion: TS journal emitters removed (cf. r27)
    expect(src('production-command-sources.ts')).toContain('manufacturing_lock_order');
    expect(src('purchases.ts')).toContain('manufacturing_lock_planning_sources_row_share');
    expect(src('package-obligations.ts')).toContain('manufacturing_lock_package_obligations');
  });

  it('keeps retirement:ts-statements strictly below the r30 BEFORE=55 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0); // W206 deletion: TS journal emitters removed, 12->10; // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // dead-fragment trio (manufacturingScopedCte/manufacturingActorScopeRows/manufacturingRowsSelect) retired 28->25; native RD plans in native_command.rs carry the scope/actor/rows text. // r31 retired to native RD plans 34->33; prior chain: r30 left 55; r31 55->53; r32 53->52; r34 52->51; r35 51->50; r36 50->49; r37 49->48; r22 46->45; purchased-source heads 42->34; bool-full/attachment-actor slice 27->26; posting-eng bridge mirror 26->34. // inventory-reservation-alert retirement (round 14) 25->22; manufacturingExistsSelect inlined (round 15, SELECT-neutral).
    expect(total).toBeLessThan(55);
  });
});
