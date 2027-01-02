import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;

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
const RECOMMENDATIONS = "SELECT r.*,s.company_id,s.branch_id FROM planning_recommendations r JOIN planning_scenarios s ON s.id=r.scenario_id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) ORDER BY r.updated_at DESC";
const RESOURCES = "SELECT * FROM production_resources WHERE company_id=? AND (?::text IS NULL OR branch_id=?) ORDER BY name";

const generated = [registrySql('SQL_SCENARIOS'), registrySql('SQL_RECOMMENDATIONS'), registrySql('SQL_RESOURCES')];

describe('Planning read-tail r8 parameterized branch-scoped list family', () => {
  test('registered native statements reproduce all three originals byte-identically', () => {
    expect(generated).toEqual([SCENARIOS, RECOMMENDATIONS, RESOURCES]);
  });

  test('every former list site is native-owned; no TS prepare/bind remains', () => {
    const text = src('scenarios.ts');
    expect(text).toContain('nativePlanningLane36Scenarios(companyId,branchId)'); // scenarios list is lane-36 native-owned
    expect(text).toContain('nativePlanningLane36Recommendations(companyId,branchId)'); // recommendations list is lane-36 native-owned
    expect(text).toContain('nativePlanningLane36Resources(companyId,branchId)'); // resources list is lane-36 native-owned
    expect(text).toContain('nativePlanningLane36Calendar(companyId,branchId)'); // calendar list is lane-36 native-owned
    expect(text).not.toContain('nativeResources(');
    expect(text).not.toContain('nativeCalendar(');
    expect(text).toContain('nativePlanningGuard('); // r3 family is owner-planned
  });

  test('retired scoped-list module is deleted; registered statements stay read-only', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-scoped-list-sql.ts'))).toBe(false);
    for (const sql of generated) {
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('r4-r7 helpers, native read-source consumers and all lock statements stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-guard-sql.ts'))).toBe(false);
    expect(readdirSync(resolve(srcRoot, 'adapters'))).not.toContain('planning-guard-sql.ts');
    expect(existsSync(resolve(srcRoot, 'adapters/planning-command-guard-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-attachment-target-sql.ts'))).toBe(false);
    const executiveMetrics = readFileSync(resolve(__dirname, '../../../platform/runtime/server/src/adapters/executive/metrics.ts'), 'utf8');
    expect(executiveMetrics).not.toContain('planningBranchDisplayLabelSql');
    expect(executiveMetrics).toContain('execMetricKind');
    expect(src('native-planning-read.ts')).not.toContain('resources.guard-calendar-version');
    expect(src('scenarios.ts')).toContain('function planningCommandSources');
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
    expect(src('scenarios.ts')).toContain('NATIVE_PLANNING_REQUIRED');
  });

  test('retirement:ts-statements stays strictly below the r8 BEFORE=35 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(35);
    expect(total).toBeLessThanOrEqual(33);
  });
});
