import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const registry = readFileSync(resolve(srcRoot, 'public/read_source.rs'), 'utf8');
const registrySql = (name: string) => { const start = registry.indexOf(`const ${name}: &str`); const body = registry.slice(start, registry.indexOf(';', start)); return (body.match(/"([^"]*)"/g) ?? []).map(p => p.slice(1, -1)).join(''); };

// Verbatim pre-dedupe renderings from HEAD, evaluated for the Planning
// command-source guards. Byte-identity oracles only, never live query sources.
const COMPARISON = 'EXISTS(SELECT 1 FROM planning_scenarios WHERE id=? AND company_id=? AND branch_id=? AND specification_id=? AND version=?)';
const UNRELEASED = "EXISTS(SELECT 1 FROM planning_scenarios WHERE id=? AND company_id=? AND version=? AND status='calculated')";
const INDEPENDENT = "EXISTS(SELECT 1 FROM planning_recommendations WHERE id=? AND version=? AND status='proposed' AND created_by<>?)";

const generated = [
  registrySql('SQL_GUARD_COMPARISON'),
  registrySql('SQL_GUARD_UNRELEASED_SCENARIO'),
  registrySql('SQL_GUARD_INDEPENDENT_RECOMMENDATION'),
];

describe('Planning read-tail r7 parameterized command-source guard family', () => {
  test('guard builder reproduces all three originals byte-identically', () => {
    expect(generated).toEqual([COMPARISON, UNRELEASED, INDEPENDENT]);
  });

  test('every former guard site composes the owner plan and keeps its own descriptor/binds', () => {
    const text = src('scenarios.ts');
    for (const literal of [COMPARISON, UNRELEASED, INDEPENDENT]) expect(text).not.toContain(literal);
    expect(text.match(/nativePlanningGuard\(/g) ?? []).toHaveLength(7); // five command-source guard call sites plus the two retained allocated guards (W304)
    expect(text).toContain('native-planning-read');
    expect(text).toContain('[comparisonScenarioId, companyId, value2, specificationId, value3]');
    expect(text).toContain('[id, companyId, expectedVersion]');
    expect(text).toContain('[id, expectedVersion, userId]');
  });

  test('shared TS module is deleted; registered guards stay read-only', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-command-guard-sql.ts'))).toBe(false);
    for (const sql of generated) {
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('r4/r5/r6 helpers and all lock statements stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-guard-sql.ts');
    expect(src('native-planning-read.ts')).not.toContain('resources.guard-calendar-version');
    const executiveMetrics = readFileSync(resolve(__dirname, '../../../platform/runtime/server/src/adapters/executive/metrics.ts'), 'utf8');
    expect(executiveMetrics).not.toContain('planningBranchDisplayLabelSql');
    expect(executiveMetrics).not.toContain('metricLabelCountProjection');
    expect(executiveMetrics).toContain('execMetricKind');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-attachment-target-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-attachment-target-sql.ts');
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
  });

  test('retirement:ts-statements stays strictly below the r7 BEFORE=37 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(37);
    expect(total).toBeLessThanOrEqual(35);
  });
});
