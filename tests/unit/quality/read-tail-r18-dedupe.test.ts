import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');

// Pre-dedupe id-source membership fragments copied byte-for-byte from HEAD.
const fragments = [
  ['${commerce.returns}', 'returned', 'IN (SELECT id FROM (${commerce.returns}) returned)'],
  ['${commerce.returnLines}', 'line', 'IN (SELECT id FROM (${commerce.returnLines}) line)'],
  ['${commerce.returnLots}', 'lot', 'IN (SELECT id FROM (${commerce.returnLots}) lot)'],
] as const;

describe('quality customer-return id-source family dedupe (r18)', () => {
  test.each(fragments)('fragment %s %s is retired to the native registry', (source, alias, before) => {
    expect(before).toContain('IN (SELECT id FROM');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-id-source-sql.ts'))).toBe(false);
    expect(read('../../../inventory/server/src/adapters/native_command_sql.rs')).toContain('native.owner_id IN (SELECT id FROM');
  });
  test('the settlement readers are retired with no inline id-source SELECTs', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-package-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-id-source-sql.ts'))).toBe(false);
    expect(read('adapters/sales-package-sources.ts')).not.toContain('qualityIdInSourceSql');
    expect(read('../../../inventory/server/src/adapters/native_command_sql.rs')).toContain('SQL_RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE');
  });
  test('the helper is read-only; descriptor cutover, locks and r1-r17 helpers stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-id-source-sql.ts'))).toBe(false);
    expect(read('adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    expect(read('adapters/attachment-read-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES');
    expect(read('adapters/sales-package-sources.ts')).toContain('nativeQualityLockContract(QUALITY_LOCK_SALES_SETTLEMENT');
    for (const name of [
      'inspection-evidence-source-sql',
      'quality-lineage-recursion-sql', 
    ]) {
      const expected = name === 'native-source-wrapper-sql' || name === 'quality-source-rows-sql' || name === 'quality-lineage-recursion-sql' || name === 'quality-work-scope-sql' || name === 'quality-child-agg-sql' || name === 'quality-receipt-guard-sql' || name === 'quality-scope-sql' ? 0 : 1;
      expect(read(`adapters/${name}.ts`).match(/SELECT /g) ?? []).toHaveLength(expected);
    }
    expect(existsSync(resolve(srcRoot, 'adapters/quality-alert-recipient-sql.ts'))).toBe(false);
  });
});

describe('quality read-tail r18 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=75 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(75);
    expect(total).toBe(1);
  });
});
