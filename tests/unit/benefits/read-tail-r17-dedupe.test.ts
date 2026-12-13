import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// benefitMetricCountSql retired: executive metric counts are owned by the
// native RD_EXEC_METRIC_* kinds (native_owner_read_sql.rs) dispatched from
// executive-metric-projections.ts; no TS SQL generator remains.
describe('Benefits read-tail r17 retired executive metric generator', () => {
  test('generator is absent from both former owner and caller', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'benefits-read-sql.ts'))).toBe(false);
    const text = src('executive-metric-projections.ts');
    expect(text).not.toContain('count(*)::text value');
    expect(text.match(/sql = benefitMetricCountSql\(/g) ?? []).toHaveLength(0);
  });

  test('the retired generator family adds no write or lock statement', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'benefits-read-sql.ts'))).toBe(false);
    expect(src('executive-metric-projections.ts')).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
});

describe('Benefits read-tail r17 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r17 BEFORE=47 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(47);
  });
});
