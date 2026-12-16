import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const financeAdapter = (name: string) => readFileSync(resolve(__dirname, '../../../modules/finance/server/src/adapters', name), 'utf8');
const publicSrc = (name: string) => readFileSync(resolve(srcRoot, 'public', name), 'utf8');
const sha256 = (text: string) => createHash('sha256').update(text).digest('hex');

/** Cutover: the r37 projection-from-source emitter (relocated into purchases.ts
 * in round 17) is deleted with every other TS purchased-source emitter; the
 * frozen Rust plans in public/native_command.rs carry those heads and
 * metric-purchases is a native-gate shim (cf. r24 suite). */
const NATIVE_COMMAND_SHA256 = 'a2d7faed4e9cdfaf7624a9c93b3bb71e2c3fdbafa21a7a25480ee67d36f7b183'; // OCW792 census: recomputed at HEAD (cargo census tests pass) // recomputed: stale pin at HEAD + W209 finance-journal comment refresh (comments only)
const FINANCE_RECORD_SHA256 = '7e10143f07bebb772bd9095b992587865f9ed026e7a9fba91a634ce008599392'; // W286 cutover: finance locks deleted (SHA recomputed) // W206 deletion: TS journal emitters removed (SHA recomputed); lane170: prod-dead posting member deleted (SHA recomputed); lane540: planning lock literalized (SHA recomputed)
const COMMAND_CALLER_SHA256 = '7103fcd9641ce4593833a4d9c417b1c58e0662672cdd89c26dc144744f74b4c5'; // production-lots round 25: six dead command-source methods + latestReportActor helper deleted (SHA recomputed; prior pin stale at HEAD)
const OBLIGATIONS_CALLER_SHA256 = 'c363cf86309f541a7bce8440f148940e6e23b36f69dbeb5579c4c88328df5169'; // next-read-family: lock batch resolved via planLockEffects (SHA recomputed)

describe('manufacturing read-tail r37 purchased-source emitter cutover', () => {
  it('deletes every TS emitter and the spec/order/record row builders from purchases.ts', () => {
    const purchases = adapter('purchases.ts');
    for (const emitter of [
      'manufacturingProjectionFromSelect',
      'manufacturingPurchaseScopedRows',
      'manufacturingIdSelect',
      'manufacturingClockCte',
      'manufacturingJsonbAggSql',
      'manufacturingPurchaseRecordBranchSelect',
      'manufacturingPurchaseRecordRows',
      'manufacturingPurchaseSpecificationRows',
      'manufacturingPurchaseOrderRows',
      'packageClockSql',
    ]) expect(purchases).not.toContain(emitter);
    expect(purchases).not.toContain('SELECT');
    expect(purchases).toContain('purchase-workspace-records');
    expect(purchases).toContain('purchase-source-specification');
    expect(purchases).toContain('manufacturing_lock_planning_sources_row_share');
    expect(purchases).toContain('manufacturingPurchaseSourceReadLocks');
    const publicPurchases = publicSrc('purchases.ts');
    expect(publicPurchases).not.toContain('manufacturingPurchaseSpecificationRows');
    expect(publicPurchases).not.toContain('manufacturingPurchaseOrderRows');
    expect(publicPurchases).not.toContain('manufacturingPurchaseRecordRows');
  });

  it('cuts metric-purchases to the native gate and keeps retired fragment files absent', () => {
    const metric = adapter('metric-purchases.ts');
    expect(metric).toContain('requireManufacturingPurchasedRead');
    expect(metric).not.toContain('manufacturingPurchaseScopedRows(');
    expect(metric).not.toContain('manufacturingProjectionFromSelect(');
    expect(metric).not.toContain('manufacturingClockCte(');
    expect(adapter('executive-metric-projections.ts')).toContain('metric-orders-month-enforced');
    expect(adapter('attachment-purchases.ts')).toContain('guard-attachment-purchase-source');
    expect(adapter('attachment-purchases.ts')).not.toContain('manufacturingPurchaseScopedRows(');
    for (const retired of ['manufacturing-read-tail-r17-sql.ts', 'manufacturing-read-tail-r24-sql.ts', 'manufacturing-read-tail-r37-sql.ts']) {
      expect(existsSync(resolve(srcRoot, 'adapters', retired)), retired).toBe(false);
    }
    expect(existsSync(resolve(srcRoot, 'adapters/record-purchases.ts'))).toBe(false);
  });

  it('keeps settlement/obligation sources retired to the native RD plan', () => {
    const obligations = adapter('package-obligations.ts');
    expect(obligations).not.toContain('manufacturingPackageSettlementOrdersCte');
    expect(obligations).not.toContain('manufacturingPackageSettlementSources');
    expect(obligations).not.toContain('manufacturingSettlementFactSelect(');
    expect(obligations.split('SELECT').length - 1).toBe(0);
    expect(obligations).toContain('package-obligations-facts');
    expect(obligations).toContain('manufacturing_lock_package_obligations');
  });

  it('leaves locks/native/cross-owner witnesses untouched', () => {
    expect(sha256(publicSrc('native_command.rs'))).toBe(NATIVE_COMMAND_SHA256);
    expect(sha256(adapter('finance-record-sources.ts'))).toBe(FINANCE_RECORD_SHA256);
    expect(sha256(adapter('production-command-sources.ts'))).toBe(COMMAND_CALLER_SHA256);
    expect(sha256(adapter('package-obligations.ts'))).toBe(OBLIGATIONS_CALLER_SHA256);
    expect(adapter('finance-record-sources.ts')).not.toContain('manufacturingFinanceSourceReadLocks'); // W286 cutover: deleted; Finance owns the native lock calls
    for (const financeName of ['document-purchases.ts', 'attachment-purchases.ts']) {
      expect(financeAdapter(financeName)).toContain('nativeManufacturingLock("manufacturing_lock_planning_sources"');
      expect(financeAdapter(financeName)).toContain('nativeManufacturingLock("manufacturing_lock_sources"');
    }
    expect(publicSrc('native_command.rs')).toContain('LOCK_PLANNING_SOURCES: &str = "manufacturing_lock_planning_sources"');
    expect(publicSrc('native_command.rs')).toContain('LOCK_SOURCES: &str = "manufacturing_lock_sources"');
    expect(adapter('production-command-sources.ts')).toContain('manufacturing_lock_order');
  });

  it('keeps the manufacturing owner SELECT KPI at the post-cutover baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0); // W206 deletion: TS journal emitters removed, 12->10; // lane170: posting member deleted, SELECT-neutral // lane158: metric-shim dead sql carrier removed, owner SELECT 13->12 // cutover: purchases.ts emitter SELECTs (6) deleted, metric shim re-adds 1 (cf. r24)
  });
});
