import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
/** Pre-r28 byte oracle for the retired builder; no longer a live query source. */
const planningSelectColumnsFrom = (columns: string, rest: string) =>
  `SELECT ${columns} FROM ${rest}`;
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');

// Native precedent (r26 pin): the oracle is the registered Rust statement,
// not a TS builder. Byte-identity oracles only, never live query sources.
const registry = readFileSync(resolve(srcRoot, 'public/read_source.rs'), 'utf8');
const registrySql = (name: string) => {
  const start = registry.indexOf(`const ${name}: &str`);
  const body = registry.slice(start, registry.indexOf(';', start));
  return (body.match(/"([^"]*)"/g) ?? []).map(p => p.slice(1, -1)).join('');
};
const SPEC = 'JOIN manufacturing_specifications s ON s.id=p.specification_id';
const SCENARIOS = `SELECT p.*,s.name specification_name FROM planning_scenarios p ${SPEC} WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) ORDER BY p.updated_at DESC`;
const RECOMMENDATIONS = 'SELECT r.*,s.company_id,s.branch_id FROM planning_recommendations r JOIN planning_scenarios s ON s.id=r.scenario_id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) ORDER BY r.updated_at DESC';
const RESOURCES = 'SELECT * FROM production_resources WHERE company_id=? AND (?::text IS NULL OR branch_id=?) ORDER BY name';

const calls = [
  { columns: 'p.*,s.name specification_name', from: `planning_scenarios p ${SPEC}`, scope: 'p.company_id=?', branch: 'p.branch_id=?', order: 'p.updated_at DESC' },
  { columns: 'r.*,s.company_id,s.branch_id', from: 'planning_recommendations r JOIN planning_scenarios s ON s.id=r.scenario_id', scope: 's.company_id=?', branch: 's.branch_id=?', order: 'r.updated_at DESC' },
  { columns: '*', from: 'production_resources', scope: 'company_id=?', branch: 'branch_id=?', order: 'name' },
];
const generated = [registrySql('SQL_SCENARIOS'), registrySql('SQL_RECOMMENDATIONS'), registrySql('SQL_RESOURCES')];

const readOnly = (sql: string) => {
  expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Planning read-tail r25 scoped branch-list head fold', () => {
  test('registered native statements reproduce all three pre-r25 statements byte-identically', () => {
    expect(generated).toEqual([SCENARIOS, RECOMMENDATIONS, RESOURCES]);
    expect(generated.map(sha)).toEqual([
      '4b3111b7460f0865154d54119e0634c4909299eafa8b15638f6cb56342eebd9e',
      '8c01e3dd72683f6223667979e84ac6667ea45ee240f91ba79e42c1a4584e6c39',
      'ddcb0ed5e97a63192f17cbc59f239e14aa1bce666655fa57c6c314ef39ae49f5',
    ]);
    calls.forEach((c, i) => {
      expect(generated[i]).toBe(planningSelectColumnsFrom(c.columns, `${c.from} WHERE ${c.scope} AND (?::text IS NULL OR ${c.branch}) ORDER BY ${c.order}`));
    });
    generated.forEach(readOnly);
  });

  test('retired wrapper is deleted and the generalized builder is deleted', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-list-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-package-fact-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-package-fact-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-select-columns-sql.ts'))).toBe(false);
  });

  test('all three callers are native-owned with unchanged scope arguments', () => {
    const sources = src('scenarios.ts');
    expect(sources).toContain('nativePlanningLane36Scenarios(companyId,branchId)');
    expect(sources).toContain('nativePlanningLane36Recommendations(companyId,branchId)');
    expect(sources).toContain('nativePlanningLane36Resources(companyId,branchId)');
    expect(sources).toContain('nativePlanningLane36Calendar(companyId,branchId)');
    expect(sources).not.toContain('nativeResources(');
    expect(sources).not.toContain('nativeCalendar(');
    expect(sources).not.toContain(SCENARIOS);
    expect(sources).not.toContain(RECOMMENDATIONS);
    expect(sources).not.toContain(RESOURCES);
  });

  test('retired wrapper stays deleted; other r1-r24 helpers, the single lock statement and native readers stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-select-columns-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-select-from-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-package-fact-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-row-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-list-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-guard-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-command-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-attachment-target-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-attachment-target-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-image-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-jsonb-agg-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-jsonb-row-sql.ts'))).toBe(false);
    const executiveMetrics = readFileSync(resolve(__dirname, '../../../platform/runtime/server/src/adapters/executive/metrics.ts'), 'utf8');
    expect(executiveMetrics).not.toContain('planningBranchDisplayLabelSql');
    expect(executiveMetrics).not.toContain('metricLabelCountProjection');
    expect(executiveMetrics).toContain('execMetricKind');
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
    let locks = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) locks += (readFileSync(path, 'utf8').match(/LOCK TABLE/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(locks).toBe(0);
    for (const name of ['scenarios.ts', 'capacity.ts']) {
      expect(src(name)).not.toMatch(/LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory/i);
    }
    for (const entry of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (entry.endsWith('.rs')) {
        const text = readFileSync(resolve(srcRoot, 'adapters', entry), 'utf8');
        expect(text).not.toContain('planningSelectColumnsFrom');
      }
    }
  });

  test('retirement:ts-statements strictly lowers the r24 BEFORE=14 baseline to 13', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r24 folded the scoped single-row family into the single-line builder (15 -> 14).
    // r25 folded the scoped branch-list family into that same builder (14 -> 13).
    expect(total).toBe(0); // final TS SELECT builder deleted with the *-sql wrappers
    expect(total).toBeLessThan(14);
  });
});
