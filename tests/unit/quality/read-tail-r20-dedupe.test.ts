import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
import { evidenceHead } from '../../../modules/quality/server/src/adapters/inspection-evidence-source-sql';
const qualitySourceArmHead = (columns: string, source: string, predicate = '') => evidenceHead(columns, ` FROM ${source}`, predicate);

const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');

// Pre-dedupe UNION ALL arms copied byte-for-byte from HEAD (r19 source). The
// retired qualitySourceUnionSelect joined five fragments; r33 routes the same
// comma-joined projection and source relation through the shared arm head.
const rows = '(${qualityPurchaseSourceRows})';
const families = [
  ['s.id,s.company_id,s.branch_id,NULL::text department_id,s.kind', `${rows} s`,
    `SELECT s.id,s.company_id,s.branch_id,NULL::text department_id,s.kind FROM ${rows} s`],
  ['a.id,s.company_id,s.branch_id,NULL::text,s.kind', `inventory_quality_alerts a JOIN ${rows} s ON s.id=a.hold_id`,
    `SELECT a.id,s.company_id,s.branch_id,NULL::text,s.kind FROM inventory_quality_alerts a JOIN ${rows} s ON s.id=a.hold_id`],
  ['id,company_id,NULL::text,NULL::text,\'advanced\'', 'inventory_quality_specs',
    'SELECT id,company_id,NULL::text,NULL::text,\'advanced\' FROM inventory_quality_specs'],
] as const;

describe('quality source projection UNION family dedupe (r20)', () => {
  test.each(families)('shared arm head reproduces the pre-dedupe projection byte-for-byte', (columns, from, before) => {
    const sql = qualitySourceArmHead(columns, from);
    expect(sql).toBe(before);
    expect(sql.match(/SELECT /g)).toHaveLength(1);
    expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
  test('byte-for-byte recomposition of the three-arm UNION ALL', () => {
    const native = families.map(([columns, from]) => qualitySourceArmHead(columns, from)).join(' UNION ALL ');
    expect(native).toBe(
      `SELECT s.id,s.company_id,s.branch_id,NULL::text department_id,s.kind FROM ${rows} s UNION ALL ` +
      `SELECT a.id,s.company_id,s.branch_id,NULL::text,s.kind FROM inventory_quality_alerts a JOIN ${rows} s ON s.id=a.hold_id UNION ALL ` +
      `SELECT id,company_id,NULL::text,NULL::text,'advanced' FROM inventory_quality_specs`);
    expect(native.match(/\?/g)).toBeNull();
  });
  test('the workspace source reader shares the head with no inline projections', () => {
    const text = read('adapters/record-purchases.ts');
    expect(text.match(/qualitySourceArmHead\(/g)).toBeNull();
    expect(text.match(/UNION ALL /g)).toBeNull();
    expect(text).toContain('quality_rd_record_source_visible_records');
    for (const [, , before] of families) expect(text).not.toContain(before);
    expect(text).not.toContain('quality-source-arm-head');
    expect(text).not.toContain('qualitySourceUnionSelect');
    expect(text).not.toContain('quality-source-union-sql');
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-union-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
  });
  test('the shared head is read-only; locks, descriptor cutover and r1-r19 helpers stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/quality-source-arm-head.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/quality-scope-sql.ts'))).toBe(false);
    expect(read('adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    expect(read('adapters/attachment-read-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES');
    expect(read('adapters/sales-package-sources.ts')).toContain('nativeQualityLockContract(QUALITY_LOCK_SALES_SETTLEMENT');
    expect(read('adapters/attachments-policy-facts.ts')).toContain('descriptorTargets');
    const counts: Record<string, number> = {
      'inspection-evidence-source-sql': 1,
      'quality-lineage-recursion-sql': 0, 
    };
    for (const [name, count] of Object.entries(counts)) {
      expect(read(`adapters/${name}.ts`).match(/SELECT /g) ?? []).toHaveLength(count);
    }
  });
});

describe('quality read-tail r20 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=72 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(72);
    expect(total).toBe(1);
  });
});
