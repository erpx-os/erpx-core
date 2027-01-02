import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
/** Pre-r26 byte oracle for the retired builder; no longer a live query source. */
const planningSelectFrom = (columns: string, indent: string, from: string) =>
  `SELECT ${columns}\n${indent}FROM ${from}`;
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;

// Verbatim pre-dedupe declaration from the r18 BEFORE=20 source. The capacity
// operations reader and the two executive projections share one parameterized
// projection/FROM head: only the fixed columns, indent and FROM fragment differ.
// These are byte-identity oracles only, never live query sources.
const ORIG_DECL = "      operations: async (specificationId, companyId) => (await db.prepare(`SELECT o.*,r.version resource_version,r.status,r.daily_minutes,r.work_weekdays_json,r.branch_id\n        ${productionmanufacturingProjection.routingOperations} JOIN production_resources r ON r.id=o.resource_id\n        WHERE o.specification_id=? AND r.company_id=? ORDER BY o.ordinal`).bind(specificationId, companyId).all<CapacityOperation>()).results,";
const NEW_DECL = "      operations: async (specificationId, companyId) => (await db.prepare(planningSelectFrom('o.*,r.version resource_version,r.status,r.daily_minutes,r.work_weekdays_json,r.branch_id',\n        '        ', `${productionmanufacturingProjection.routingOperations.replace(/^FROM /, '')} JOIN production_resources r ON r.id=o.resource_id\n        WHERE o.specification_id=? AND r.company_id=? ORDER BY o.ordinal`)).bind(specificationId, companyId).all<CapacityOperation>()).results,";
const ORIG_SQL = "SELECT o.*,r.version resource_version,r.status,r.daily_minutes,r.work_weekdays_json,r.branch_id\n        FROM manufacturing_specification_operations o JOIN production_resources r ON r.id=o.resource_id\n        WHERE o.specification_id=? AND r.company_id=? ORDER BY o.ordinal";
const routingOperations = 'FROM manufacturing_specification_operations o';
const generated = planningSelectFrom('o.*,r.version resource_version,r.status,r.daily_minutes,r.work_weekdays_json,r.branch_id',
  '        ', `${routingOperations.replace(/^FROM /, '')} JOIN production_resources r ON r.id=o.resource_id
        WHERE o.specification_id=? AND r.company_id=? ORDER BY o.ordinal`);

describe('Planning read-tail r19 capacity projection/FROM head', () => {
  test('head reproduces the former inline capacity statement byte-identically', () => {
    expect(generated).toBe(ORIG_SQL);
    expect(existsSync(resolve(process.cwd(), 'modules/manufacturing/server/src/adapters/production-read-projections.ts'))).toBe(false);
    expect(routingOperations).toBe('FROM manufacturing_specification_operations o');
  });

  test('capacity operations now select the fixed native kind', () => {
    const current = src('capacity.ts');
    expect(current).toContain('"capacity.operations"');
    expect(current).toContain('nativePlanningReadAll<CapacityOperation>("capacity.operations", [specificationId, companyId], db)');
    expect(current).not.toContain(NEW_DECL);
    expect(current).not.toContain(ORIG_DECL);
    expect(current).not.toContain('planningSelectFrom(');
    expect(current).not.toContain('planningPackageFactRows(');
  });

  test('the retired shared builder is deleted; its byte oracle stays read-only', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-select-from-sql.ts'))).toBe(false);
    expect(selectCount(generated)).toBe(1);
    expect(generated.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|PG_ADVISORY/i);
  });

  test('r1-r18 helpers, native reads and all lock statements stay untouched', () => {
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
    expect(existsSync(resolve(srcRoot, 'adapters/planning-jsonb-agg-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-package-fact-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-image-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-select-columns-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-select-from-sql.ts'))).toBe(false);
    const executiveMetrics = readFileSync(resolve(__dirname, '../../../platform/runtime/server/src/adapters/executive/metrics.ts'), 'utf8');
    expect(executiveMetrics).not.toContain('planningBranchDisplayLabelSql');
    expect(executiveMetrics).not.toContain('metricLabelCountProjection');
    expect(executiveMetrics).toContain('execMetricKind');
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
    expect(existsSync(resolve(srcRoot, 'adapters/package-obligations.ts'))).toBe(false);
    const capacity = src('capacity.ts');
    expect(capacity).toContain('"capacity.operations"');
    expect(capacity).toContain('"capacity.calendar"');
    expect(capacity).toContain('"capacity.allocated-minutes"');
    expect(capacity).not.toContain('LOCK TABLE');
    const read = src('scenarios.ts');
    expect(read).toContain('nativePlanningLane36ExecutiveShortage(companyId,branchId,recordId,from,to)'); // executive-shortage single row is lane-36 native-owned
    expect(read).not.toContain('nativeExecutiveShortage(');
    expect(read).toContain('nativePlanningLane36ExecutiveRecommendation(companyId,branchId,recordId,from,to,eligibilityKind)');
    expect(read).not.toContain('PLANNING_RD_EXECUTIVE_RECOMMENDATION_PROPOSED');
    expect(read).not.toContain('PLANNING_RD_EXECUTIVE_RECOMMENDATION_CAPACITY');
    expect(read).not.toContain('nativeExecutiveRecommendation(');
    expect(read).toContain('nativePlanningLane36Comparison(companyId,branch_id===null?null:String(branch_id),comparisonScenarioId,specificationId)');
    expect(read).not.toContain('LOCK TABLE');
    const nativeRead = readFileSync(resolve(srcRoot, 'adapters/planning_read.rs'), 'utf8');
    expect(nativeRead).toContain('pub async fn workspace');
    expect(nativeRead).toContain('pub fn parse_shortages');
    for (const entry of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (entry.endsWith('.rs')) {
        const text = readFileSync(resolve(srcRoot, 'adapters', entry), 'utf8');
        expect(text).not.toContain('planningSelectFrom');
        expect(text).not.toContain('planningSelectColumnsFrom');
      }
    }
  });

  test('retirement:ts-statements stays strictly below the r18 BEFORE=20 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r19 folds the capacity operations projection/FROM head into the r17
    // builder (20 -> 19) while keeping the emitted SQL byte-identical; r20
    // folds the production-resources guard into the r7 EXISTS builder (19 -> 18).
    // r22 folded the resource-allocation point lookup into the package fact builder (17 -> 16).
    // r23 folded the resource-calendar point lookup into the single-line projection/FROM builder (16 -> 15).
    // r24 folded the scoped single-row family into that same builder (15 -> 14).
    // r25 folded the scoped branch-list family into the single-line projection/FROM builder (14 -> 13).
    expect(total).toBe(0); // final TS SELECT builder deleted with the *-sql wrappers
    expect(total).toBeLessThan(19);
  });
});
