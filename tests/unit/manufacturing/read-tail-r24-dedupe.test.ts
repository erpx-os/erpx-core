import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

/** Aggressive cutover: the TS purchased-source fragment emitters
 * (manufacturingPurchaseScopedRows/manufacturingProjectionFromSelect/
 * manufacturingIdSelect/manufacturingClockCte/manufacturingJsonbAggSql/
 * manufacturingPurchaseRecordBranchSelect and the specification/order/
 * planning/record row builders) are deleted from purchases.ts. Their
 * Rust equivalents are frozen in public/native_command.rs
 * (PLAN_PURCHASE_WORKSPACE_RECORD(S), PLAN_METRIC_*_ENFORCED,
 * PLAN_PURCHASE_SOURCE_*); metric-purchases is now a native-gate shim
 * and its executive consumers select RD_METRIC_*_ENFORCED kinds. */

describe('manufacturing read-tail r24 purchased-source cutover', () => {
  it('deletes every TS purchased-source emitter from purchases.ts', () => {
    const purchases = src('purchases.ts');
    for (const emitter of [
      'manufacturingPurchaseScopedRows',
      'manufacturingProjectionFromSelect',
      'manufacturingIdSelect',
      'manufacturingClockCte',
      'manufacturingJsonbAggSql',
      'manufacturingPurchaseRecordBranchSelect',
      'manufacturingPurchaseRecordRows',
      'manufacturingPurchaseSpecificationRows',
      'manufacturingPurchaseOrderRows',
      'nativePlanningSourceSql',
      'manufacturingWarehouseSources',
      'manufacturingProductSources',
    ]) {
      expect(purchases).not.toContain(emitter);
    }
    expect(purchases).not.toContain('SELECT');
    // Retained logic runs on native RD kinds and owner locks.
    expect(purchases).toContain('purchase-workspace-records');
    expect(purchases).toContain('purchase-source-specification');
    expect(purchases).toContain('manufacturing_lock_planning_sources_row_share');
    expect(purchases).toContain('manufacturingPurchaseSourceReadLocks');
  });

  it('cuts metric-purchases to the native gate and keeps retired fragment files absent', () => {
    const metric = src('metric-purchases.ts');
    expect(metric).toContain('requireManufacturingPurchasedRead');
    expect(metric).not.toContain('manufacturingPurchaseScopedRows(');
    expect(metric).not.toContain('manufacturingProjectionFromSelect(');
    expect(metric).not.toContain('manufacturingClockCte(');
    expect(metric).not.toContain('purchasedCapabilityPredicate');
    for (const retired of [
      'manufacturing-read-tail-r16-sql.ts',
      'manufacturing-read-tail-r17-sql.ts',
      'manufacturing-read-tail-r19-sql.ts',
      'manufacturing-read-tail-r20-sql.ts',
      'manufacturing-read-tail-r21-sql.ts',
      'manufacturing-read-tail-r22-sql.ts',
      'manufacturing-read-tail-r23-sql.ts',
      'manufacturing-read-tail-r24-sql.ts',
    ]) {
      expect(existsSync(resolve(srcRoot, 'adapters', retired))).toBe(false);
    }
    expect(src('attachment-purchases.ts')).toContain('guard-attachment-purchase-source');
    expect(src('attachment-purchases.ts')).not.toContain('manufacturingPurchaseScopedRows(');
  });

  it('keeps total TS SELECT count at the post-cutover baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    // 20 before cutover; purchases.ts fragments accounted for 6, the
    // metric shim re-adds 1 inline id-select carrier.
    expect(total).toBe(10); // OCW792 census: recomputed at HEAD (all 10 in native-manufacturing-read.ts validators) // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12
  });
});
