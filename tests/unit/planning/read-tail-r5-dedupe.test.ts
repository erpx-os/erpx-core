import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const registry = readFileSync(resolve(srcRoot, 'public/read_source.rs'), 'utf8');
const registrySql = (name: string) => { const start = registry.indexOf(`const ${name}: &str`); const body = registry.slice(start, registry.indexOf(';', start)); return (body.match(/"([^"]*)"/g) ?? []).map(p => p.slice(1, -1)).join(''); };

// Verbatim pre-dedupe literals from HEAD. Byte-identity oracles only, never
// live query sources. Each generated guard must equal its oracle exactly.
const oracle = [
  'EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND branch_id=? AND version=?)',
  "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND status='active' AND version=? AND (?::text IS NULL OR branch_id=?))",
  "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND version=? AND status='active')",
  "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND status='active' AND (?::text IS NULL OR branch_id=?))",
  'COALESCE((SELECT sum(minutes) FROM planning_resource_allocations WHERE resource_id=? AND work_date=? AND released_at IS NULL),0)<=?',
  'COALESCE((SELECT sum(minutes) FROM planning_resource_allocations WHERE resource_id=? AND work_date=? AND released_at IS NULL),0)+?<=?',
];
const generated = [
  registrySql('SQL_GUARD_RESOURCE_VERSION'),
  registrySql('SQL_GUARD_ACTIVE_RESOURCE_VERSION'),
  registrySql('SQL_GUARD_ALLOCATED_RESOURCE_VERSION'),
  registrySql('SQL_GUARD_ROUTING_RESOURCE'),
  registrySql('SQL_GUARD_RELEASED_CAPACITY'),
  registrySql('SQL_GUARD_CAPACITY_RESERVATION'),
];

describe('Planning read-tail r5 byte-identical guard family dedupe', () => {
  test('every parameterized guard is byte-identical to its pre-dedupe literal', () => {
    expect(generated).toEqual(oracle);
  });

  test('both inlined guard families are gone from the owner sources', () => {
    for (const name of ['scenarios.ts']) {
      const text = src(name);
      for (const literal of oracle) expect(text).not.toContain(literal);
      expect(text).toContain('nativePlanningGuard(');
      expect(text).toContain('guard-'); // literalized guard kinds
      expect(text).toContain('native-planning-read');
    }
    const nativeResources = src('resources.rs');
    for (const literal of oracle) expect(nativeResources).not.toContain(literal);
    expect(nativeResources).toContain('PgPlanningResources');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-guard-sql.ts');
    expect(src('native-planning-read.ts')).not.toContain('PLANNING_GUARD_RESOURCE_VERSION'); expect(src('native-planning-read.ts')).toContain("'resources.guard-resource-version'");
    expect(src('native-planning-read.ts')).not.toContain('PLANNING_GUARD_CAPACITY_RESERVATION'); expect(src('native-planning-read.ts')).toContain("'command-sources.guard-capacity-reservation'");
  });

  test('the TS guard helper is deleted and no lock text entered the native kinds', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(src('scenarios.ts')).not.toMatch(/LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory/i);
  });

  test('all lock statements stay untouched with the read-only purchase source locks intact', () => {
    for (const name of ['scenarios.ts']) {
      expect(src(name)).not.toMatch(/LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory/i);
    }
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
  });

  test('retirement:ts-statements stays strictly below the r5 BEFORE=43 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(43);
    expect(total).toBeLessThanOrEqual(39);
  });
});
