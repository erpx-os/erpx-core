import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const financeSrc = (name: string) => readFileSync(resolve(__dirname, '../../../modules/finance/server/src/adapters', name), 'utf8');
const nativeCmd = () => readFileSync(resolve(srcRoot, 'public/native_command.rs'), 'utf8');
const records = () => readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/native-manufacturing-read.ts'), 'utf8');

/** Cutover lane540: path-resolved census of the remaining bridge-kind prod
 * consumers by distinct deletable const count (records 2; finance-record-
 * sources, initial-physical-stock-sources, posting-setup-sources,
 * attachments-service-facts, attachments-policy-facts 1 each; occ 4,2,2,2,2,2;
 * lines 168,27,27,13,9,4; bytes 18489,3996,1272,1148,1086,668 at census),
 * excluding lane509/514/526/530 files: the six callers call the native owner
 * with literal kind strings; the seven RD/GUARD/LOCK bridge consts are
 * deleted and the RD/GUARD literals remain in the bridge KINDS/GUARDS sets
 * (the lock kinds remain lock-plan JSON keys).
 * MANUFACTURING_LOCK_SOURCES was retained then (prod-used by
 * finance-record-sources and purchases); only its planning sibling was
 * literalized at the finance call site. Lane732 later literalized both
 * sources call sites to "manufacturing_lock_sources" and deleted it. */
describe('manufacturing read-tail r40 literalized bridge kinds (lane540)', () => {
  it('literalizes the Records workspace-record kinds in the prod caller', () => {
    const caller = records();
    expect(caller).toContain("'purchase-workspace-record'");
    expect(caller).toContain("'native-production-probe'");
    expect(caller).not.toContain('MANUFACTURING_RD_PURCHASE_WORKSPACE_RECORD');
    expect(caller).not.toContain('MANUFACTURING_RD_NATIVE_PRODUCTION_PROBE');
  });

  it('literalizes the finance planning and sources lock kinds (lane732)', () => {
    const finance = src('finance-record-sources.ts');
    expect(finance).not.toContain('manufacturingFinanceSourceReadLocks'); // W286 cutover: deleted; Finance owns the native lock calls
    expect(finance).not.toContain('MANUFACTURING_LOCK_SOURCES');
    expect(finance).not.toContain('MANUFACTURING_LOCK_PLANNING_SOURCES');
    for (const financeName of ['document-purchases.ts', 'attachment-purchases.ts']) {
      expect(financeSrc(financeName)).toContain('nativeManufacturingLock("manufacturing_lock_planning_sources"');
      expect(financeSrc(financeName)).toContain('nativeManufacturingLock("manufacturing_lock_sources"');
    }
    expect(nativeCmd()).toContain('LOCK_PLANNING_SOURCES: &str = "manufacturing_lock_planning_sources"');
    expect(nativeCmd()).toContain('LOCK_SOURCES: &str = "manufacturing_lock_sources"');
    expect(src('purchases.ts')).toContain('"manufacturing_lock_sources"');
    expect(src('purchases.ts')).not.toContain('MANUFACTURING_LOCK_SOURCES');
  });

  it('literalizes the initial-physical-stock lock kind in the prod caller', () => {
    const stock = src('initial-physical-stock-sources.ts');
    expect(stock).toContain("'manufacturing_lock_initial_physical_stock'");
    expect(stock).not.toContain('MANUFACTURING_LOCK_INITIAL_PHYSICAL_STOCK');
  });

  it('literalizes the posting-setup source-state kind in the prod caller', () => {
    const posting = src('posting-setup-sources.ts');
    expect(posting).toContain("'posting-source-state'");
    expect(posting).not.toContain('MANUFACTURING_RD_POSTING_SOURCE_STATE');
  });

  it('literalizes the attachment policy and service kinds in the prod callers', () => {
    const policy = src('attachments-policy-facts.ts');
    expect(policy).toContain('"attachment-order-descriptor-aliased"');
    expect(policy).not.toContain('MANUFACTURING_RD_ATTACHMENT_ORDER_DESCRIPTOR_ALIASED');
    const service = src('attachments-service-facts.ts');
    expect(service).toContain('"guard-attachment-order-version"');
    expect(service).not.toContain('MANUFACTURING_GUARD_ATTACHMENT_ORDER_VERSION');
  });

  it('deletes the seven bridge consts and MANUFACTURING_LOCK_SOURCES (lane732)', () => {
    const bridge = src('native-manufacturing-read.ts');
    for (const deleted of [
      'MANUFACTURING_RD_ATTACHMENT_ORDER_DESCRIPTOR_ALIASED =',
      'MANUFACTURING_RD_NATIVE_PRODUCTION_PROBE =',
      'MANUFACTURING_RD_PURCHASE_WORKSPACE_RECORD =',
      'MANUFACTURING_GUARD_ATTACHMENT_ORDER_VERSION =',
      'MANUFACTURING_LOCK_PLANNING_SOURCES =',
      'MANUFACTURING_LOCK_INITIAL_PHYSICAL_STOCK =',
      'MANUFACTURING_RD_POSTING_SOURCE_STATE =',
    ]) expect(bridge).not.toContain(deleted);
    for (const literal of [
      "'posting-source-state'",
      "'attachment-order-descriptor-aliased'",
      "'native-production-probe'",
      "'purchase-workspace-record'",
      "'guard-attachment-order-version'",
    ]) expect(bridge).toContain(literal);
    expect(bridge).not.toContain("MANUFACTURING_LOCK_SOURCES = 'manufacturing_lock_sources'");
    expect(src('finance-record-sources.ts')).not.toContain('manufacturingFinanceSourceReadLocks'); // W286 cutover: deleted; Finance owns the native lock calls
    expect(financeSrc('document-purchases.ts')).toContain('nativeManufacturingLock("manufacturing_lock_sources"');
    expect(financeSrc('attachment-purchases.ts')).toContain('nativeManufacturingLock("manufacturing_lock_sources"');
    expect(nativeCmd()).toContain('LOCK_SOURCES: &str = "manufacturing_lock_sources"');
    expect(src('finance-record-sources.ts')).not.toContain('MANUFACTURING_LOCK_SOURCES');
    expect(src('purchases.ts')).toContain('"manufacturing_lock_sources"');
    expect(src('purchases.ts')).not.toContain('MANUFACTURING_LOCK_SOURCES');
  });

  it('keeps the manufacturing owner SELECT KPI at 12', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(10); // W286 cutover: manufacturingFinanceSourceReadLocks deleted, 12->10
  });
});
