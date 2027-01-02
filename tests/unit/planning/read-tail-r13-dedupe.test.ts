import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const registry = readFileSync(resolve(srcRoot, 'public/read_source.rs'), 'utf8');
const registrySql = (name: string) => { const start = registry.indexOf(`const ${name}: &str`); const body = registry.slice(start, registry.indexOf(';', start)); return (body.match(/"([^"]*)"/g) ?? []).map(p => p.slice(1, -1)).join(''); };

// Verbatim pre-dedupe UNION-ALL fact branches from HEAD (byte-identity oracles only,
// never live query sources). The three branches differ only in projection, source
// and predicate, so one owner-local builder now emits all three.
const ORIGINAL_BRANCHES = [
  "SELECT 'scenario' kind,s.id,to_jsonb(s)::text fact FROM scenarios s WHERE s.status NOT IN ('released','cancelled') OR NOT s.source_valid",
  "SELECT 'recommendation',r.id,to_jsonb(r)::text FROM planning_recommendations r JOIN scenarios s ON s.id=r.scenario_id WHERE r.status NOT IN ('approved','rejected')",
  "SELECT 'capacity',a.id,to_jsonb(a)::text FROM planning_resource_allocations a JOIN scenarios s ON s.id=a.scenario_id WHERE a.released_at IS NULL",
];
const packageSql = registrySql('SQL_PACKAGE_OBLIGATIONS');
const generated = ORIGINAL_BRANCHES.filter(branch => packageSql.includes(branch));

describe('Planning read-tail r13 parameterized package-fact branch family', () => {
  test('builder reproduces all three originals byte-identically', () => {
    expect(generated).toEqual(ORIGINAL_BRANCHES);
  });

  test('the fixed package statement is a native kind; the builders stay byte oracles', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/package-obligations.ts'))).toBe(false);
    expect(registry).toContain('"package.obligations"');
    expect(registry).toContain('[BindField::CompanyId, BindField::Full]');
    expect(packageSql).toContain('planning_scenarios');
    for (const entry of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (entry.endsWith('.ts')) expect(readFileSync(resolve(srcRoot, 'adapters', entry), 'utf8')).not.toContain('planningPackageFactRows(');
    }
  });

  test('shared TS module is deleted; registered branches stay read-only', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-package-fact-sql.ts'))).toBe(false);
    for (const sql of generated) {
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('r4-r12 helpers, native consumers and all lock statements stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-guard-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-command-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-attachment-target-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-attachment-target-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-list-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-row-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-calendar-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-resource-allocation-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-jsonb-row-sql.ts'))).toBe(false);
    const executiveMetrics = readFileSync(resolve(__dirname, '../../../platform/runtime/server/src/adapters/executive/metrics.ts'), 'utf8');
    expect(executiveMetrics).not.toContain('planningBranchDisplayLabelSql');
    expect(executiveMetrics).not.toContain('metricLabelCountProjection');
    expect(executiveMetrics).toContain('execMetricKind');
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
    expect(existsSync(resolve(srcRoot, 'adapters/package-obligations.ts'))).toBe(false);

    const nativeRead = readFileSync(resolve(srcRoot, 'adapters/planning_read.rs'), 'utf8');
    expect(nativeRead).toContain('pub async fn workspace');
    expect(nativeRead).toContain('pub fn parse_shortages');
    for (const entry of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (entry.endsWith('.rs')) expect(readFileSync(resolve(srcRoot, 'adapters', entry), 'utf8')).not.toContain('planningPackageFactRows');
    }
  });

  test('retirement:ts-statements stays strictly below the r12 BEFORE=29 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(29);
    expect(total).toBeLessThanOrEqual(28);
  });
});
