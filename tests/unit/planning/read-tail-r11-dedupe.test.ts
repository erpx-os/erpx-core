import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const registry = readFileSync(resolve(srcRoot, 'public/read_source.rs'), 'utf8');
const registrySql = (name: string) => { const start = registry.indexOf(`const ${name}: &str`); const body = registry.slice(start, registry.indexOf(';', start)); return (body.match(/"([^"]*)"/g) ?? []).map(p => p.slice(1, -1)).join(''); };

// Verbatim pre-dedupe literals from HEAD for the two production resource-allocation
// point lookups keyed by resource_id/released_at. Byte-identity oracles only, never
// live query sources.
const CAPACITY_MINUTES = 'SELECT COALESCE(sum(minutes),0) minutes FROM planning_resource_allocations WHERE resource_id=? AND work_date=? AND released_at IS NULL';
const ACTIVE_ALLOCATION_GUARD = 'NOT EXISTS(SELECT 1 FROM planning_resource_allocations WHERE resource_id=? AND released_at IS NULL)';

const generated = [
  registrySql('SQL_CAPACITY_ALLOCATED_MINUTES'),
  registrySql('SQL_GUARD_NO_ACTIVE_ALLOCATION'),
];

describe('Planning read-tail r11 parameterized resource-allocation point-lookup family', () => {
  test('builder reproduces both originals byte-identically', () => {
    expect(generated).toEqual([CAPACITY_MINUTES, ACTIVE_ALLOCATION_GUARD]);
  });

  test('both former sites are native-owned and keep their own call-site binds', () => {
    const capacity = src('capacity.ts');
    expect(capacity).not.toContain(CAPACITY_MINUTES);
    expect(capacity).toContain('"capacity.allocated-minutes"');
    expect(capacity).toContain('nativePlanningReadFirst<{ minutes: number }>("capacity.allocated-minutes", [resourceId, date], db)');
    expect(capacity).toContain('native-planning-read');

    const resources = src('resources.rs');
    expect(resources).not.toContain(ACTIVE_ALLOCATION_GUARD);
    expect(registry).toContain('resources.guard-no-active-allocation');
    expect(resources).toContain('has_active_allocation');
    expect(resources).toContain('PgPlanningResources');
  });

  test('shared TS module is deleted; registered statements stay read-only', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-resource-allocation-sql.ts'))).toBe(false);
    for (const sql of generated) {
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('r4-r10 helpers, native read consumers and all lock statements stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-guard-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-command-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-attachment-target-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-attachment-target-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-list-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-row-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-calendar-source-sql.ts'))).toBe(false);
    const executiveMetrics = readFileSync(resolve(__dirname, '../../../platform/runtime/server/src/adapters/executive/metrics.ts'), 'utf8');
    expect(executiveMetrics).not.toContain('planningBranchDisplayLabelSql');
    expect(executiveMetrics).not.toContain('metricLabelCountProjection');
    expect(executiveMetrics).toContain('execMetricKind');
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
    expect(src('capacity.ts')).not.toMatch(/LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory/i);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);

    const nativeRead = readFileSync(resolve(srcRoot, 'adapters', 'planning_read.rs'), 'utf8');
    expect(nativeRead).toContain('pub async fn workspace');
    expect(nativeRead).toContain('pub fn parse_shortages');
  });

  test('retirement:ts-statements stays strictly below the r11 BEFORE=31 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(31);
    expect(total).toBeLessThanOrEqual(30);
  });
});
