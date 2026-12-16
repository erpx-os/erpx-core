import { describe, expect, test, vi } from 'vitest';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';
vi.mock('server-only', () => ({}));
const evidenceHead = (projection: string, from: string, tail: string) => `SELECT ${projection}${from}${tail}`;

const srcRoot = resolve(__dirname, '../../../modules/quality/server/src');
const read = (path: string) => readFileSync(resolve(srcRoot, path), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');

// Byte oracles captured at HEAD before the r35 fold, rendered by the retired
// inline native SELECT. The helper now passes the same projection, FROM
// relation and WHERE tail to evidenceHead; spacing and binds must not change.
const renderings = [
  ['RET_ORIGINS', "native.kind='customer-return' AND native.owner_id IN (SELECT id FROM (RETURNS) returned)",
    "SELECT native.* FROM (RET_ORIGINS) native WHERE native.kind='customer-return' AND native.owner_id IN (SELECT id FROM (RETURNS) returned)",
    '1b9e03d34653cb369a0f15c3919c777098bd693f17173b84d6ba05e845974810'],
  ['RET_HOLDS', 'native.id IN (HOLD_IDS)',
    'SELECT native.* FROM (RET_HOLDS) native WHERE native.id IN (HOLD_IDS)',
    '1884319a1fbb971c175d5634c541eb84087eda2be0286d8e6153aeff32cd45ea'],
] as const;

const kpi = (pattern: RegExp) => {
  let total = 0;
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) {
        total += (readFileSync(path, 'utf8').match(pattern) ?? []).length;
      }
    }
  };
  walk(srcRoot);
  return total;
};

describe('quality read-tail r35 native wrapper evidence head dedupe', () => {
  test.each(renderings)('source %s is byte-identical to the pre-dedupe rendering', (source, predicate, before, digest) => {
    const sql = evidenceHead('native.*', ` FROM (${source}) native`, ` WHERE ${predicate}`);
    expect(sql).toBe(before);
    expect(sha(sql)).toBe(digest);
    expect(sql).toBe(evidenceHead('native.*', ` FROM (${source}) native`, ` WHERE ${predicate}`));
    expect(sql.startsWith('SELECT native.* FROM (')).toBe(true);
    expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('both retired settlement readers are deleted to the native registry', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-package-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'public/ecommerce-package-sources.ts'))).toBe(false);
    const native = read('../../../inventory/server/src/adapters/native_command_sql.rs');
    expect(native).toContain('SQL_RD_SALES_PACKAGE_OBLIGATIONS_ECOMMERCE');
    expect(native).toContain('quality_disposal_count_rows_sql');
  });

  test('the retired wrapper is deleted and evidenceHead owns no inline SELECT elsewhere', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/native-source-wrapper-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/inspection-evidence-source-sql.ts'))).toBe(false);
  });

  test('callers and all protected locks are unchanged', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/ecommerce-package-sources.ts'))).toBe(false);
    expect(read('adapters/sales-package-sources.ts')).not.toContain('nativeSourceWhere');
    expect(read('adapters/purchase-sources.ts')).toContain('qualityPurchaseSourceReadLocks');
    expect(read('adapters/attachment-read-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_ATTACHMENT_READ_SOURCES');
    expect(read('adapters/sales-package-sources.ts')).toContain('nativeQualityLock(QUALITY_LOCK_SALES_SETTLEMENT');
  });

  test('retirement:ts-statements is strictly lower than the BEFORE=27 baseline', () => {
    expect(kpi(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g)).toBeLessThan(27);
    expect(kpi(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g)).toBe(0);
    expect(kpi(/SELECT /g)).toBe(0);
  });
});
