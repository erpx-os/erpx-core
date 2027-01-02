import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;

// Verbatim pre-dedupe renderings from HEAD for the Planning command-source
// single-row readers. Byte-identity oracles only, never live query sources.
// Lane 36 retired both TS reads; their sole authority is now the native
// Planning owner route, so these strings are historical oracles only.
const SCENARIO = 'SELECT * FROM planning_scenarios WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?)';
const SCOPED_RECOMMENDATION = 'SELECT r.*,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.context_json,s.created_by scenario_created_by FROM planning_recommendations r JOIN planning_scenarios s ON s.id=r.scenario_id WHERE r.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?)';

describe('Planning read-tail r9 parameterized branch-scoped single-row family', () => {
  test('retired row reads are now served by the native owner route', () => {
    const text = src('scenarios.ts');
    for (const literal of [SCENARIO, SCOPED_RECOMMENDATION]) expect(text).not.toContain(literal);
    expect(text).not.toContain('planningScopedBranchRow(');
    expect(text).toContain("from './native-lane-36/client'"); // comparison + scenario + scopedRecommendation single rows are lane-36 native-owned
    expect(text).toContain('nativePlanningLane36Scenario(companyId,branchId,id)'); // scenario single row is lane-36 native-owned
    expect(text).not.toContain('nativeScenario(');
    expect(text).not.toContain('nativeScopedRecommendation(');
    expect(text).toContain('nativePlanningLane36ScopedRecommendation(companyId,branchId,id)'); // scoped recommendation single row is lane-36 native-owned
    expect(text).toContain('nativePlanningLane36Scenarios(companyId,branchId)'); // scenarios list is lane-36 native-owned
    expect(text).toContain('nativePlanningGuard('); // r3 family is owner-planned
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-row-sql.ts'))).toBe(false);
  });

  test('the historical row oracles are read-only SELECTs', () => {
    for (const sql of [SCENARIO, SCOPED_RECOMMENDATION]) {
      expect(selectCount(sql)).toBe(1);
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('r4-r8 helpers, native read-source consumers and all lock statements stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-guard-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-command-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-attachment-target-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-attachment-target-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-list-sql.ts'))).toBe(false);
    const executiveMetrics = readFileSync(resolve(__dirname, '../../../platform/runtime/server/src/adapters/executive/metrics.ts'), 'utf8');
    expect(executiveMetrics).not.toContain('planningBranchDisplayLabelSql');
    expect(executiveMetrics).not.toContain('metricLabelCountProjection');
    expect(executiveMetrics).toContain('execMetricKind');
    expect(src('native-planning-read.ts')).not.toContain('resources.guard-calendar-version');
    expect(src('scenarios.ts')).toContain('function planningCommandSources');
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
    expect(src('scenarios.ts')).toContain('NATIVE_PLANNING_REQUIRED');
  });

  test('retirement:ts-statements stays strictly below the r9 BEFORE=33 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(33);
    expect(total).toBeLessThanOrEqual(32);
  });
});
