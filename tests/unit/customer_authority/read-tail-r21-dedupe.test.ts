import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Customer Authority read-tail r21 retired TS builders', () => {
  test('jsonbAggFact and bindingsExists are absent; the native owner plan carries the SQL', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'portal-projection-unit.ts'))).toBe(false);
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain('SQL_RD_PORTAL_PROJECTION_CORE');
    expect(owner).toContain('jsonb_agg(to_jsonb(b) ORDER BY b.id)');
    expect(owner).toContain('EXISTS(SELECT 1 FROM bindings b');
    expect(owner).not.toContain('jsonbAggFact(');
  });

  test('retirement:ts-statements stays strictly below the BEFORE=78 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(78);
    expect(total).toBe(0);
  });
});
