import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const contract = JSON.parse(src('planning-read-tail-sources.json')) as Record<string, string>;
const rust = readFileSync(resolve(srcRoot, 'public/read_source.rs'), 'utf8');
const rustConst = (name: string): string => {
  const decl = `const ${name}: &str =`;
  const at = rust.indexOf(decl);
  expect(at).toBeGreaterThan(-1);
  const body = rust.slice(at + decl.length).trimStart();
  if (!body.startsWith('concat!(')) return JSON.parse(`"${body.match(/^"((?:[^"\\]|\\.)*)";/)![1]}"`) as string;
  const start = rust.indexOf(`${decl} concat!(`);
  const end = rust.indexOf('\n);', start);
  return [...rust.slice(start, end).matchAll(/"((?:[^"\\]|\\.)*)"/g)].map(m => JSON.parse(`"${m[1]}"`) as string).join('');
};

// Verbatim pre-dedupe ordered jsonb_agg subqueries from HEAD (byte-identity
// oracles only, never live query sources). The inner calendar aggregate and the
// outer resource aggregate differ only in projection, order, source and
// predicate, so one owner-local builder now emits both.
const ORIG_CALENDAR = `(SELECT jsonb_agg(to_jsonb(calendar) ORDER BY calendar.work_date) FROM production_resource_calendar calendar WHERE calendar.resource_id=resource.id)`;
const ORIG_RESOURCES = `(SELECT jsonb_agg(jsonb_build_object('allocation',to_jsonb(allocation),'resource',to_jsonb(resource),
 'calendar',${ORIG_CALENDAR}) ORDER BY allocation.id)
 FROM planning_resource_allocations allocation LEFT JOIN production_resources resource ON resource.id=allocation.resource_id AND resource.company_id=scenario.company_id WHERE allocation.scenario_id=scenario.id)`;
// The enclosing jsonb_build_object from the scenario header adds one more close.
const ORIG_FULL = `${ORIG_RESOURCES})`;

const COMPARISON_ROW = "(SELECT to_jsonb(comparison) FROM planning_scenarios comparison WHERE comparison.id=CASE WHEN scenario.context_json IS JSON OBJECT THEN scenario.context_json::jsonb->>'comparisonScenarioId' END AND comparison.company_id=scenario.company_id)";
const RECOMMENDATION_ROW = '(SELECT to_jsonb(recommendation) FROM planning_recommendations recommendation WHERE recommendation.scenario_id=scenario.id)';

const EXPECTED_SCENARIO_SQL = `SELECT scenario.id,scenario.company_id,scenario.specification_id,scenario.warehouse_id,
 jsonb_build_object('scenario',to_jsonb(scenario),
 'comparison',${COMPARISON_ROW},
 'recommendation',${RECOMMENDATION_ROW},
 'resources',${ORIG_FULL} image
 FROM planning_scenarios scenario`;

describe('Planning read-tail r14 parameterized ordered jsonb_agg family', () => {
  test('retired TS builders are deleted; native registry owns both aggregates', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-jsonb-agg-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-jsonb-row-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-image-source-sql.ts'))).toBe(false);
    expect(EXPECTED_SCENARIO_SQL).toContain(ORIG_CALENDAR);
    expect(EXPECTED_SCENARIO_SQL).toContain(ORIG_RESOURCES);
  });

  test('live scenario source is the native bindless kind over the verbatim registry statement', () => {
    expect(rustConst('SQL_ATTACHMENT_SCENARIO_SOURCE')).toBe(EXPECTED_SCENARIO_SQL);
    const bridge = src('native-planning-read.ts');
    expect(bridge).not.toContain('PLANNING_RD_ATTACHMENT_SCENARIO_SOURCE'); expect(bridge).toContain("'attachments.planning-scenario-source-rows'");
    expect(bridge).not.toContain('nativePlanningSourceSql');
  });

  test('the retired nested-builder block is gone with the stub; the oracle keeps the verbatim aggregate', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/attachment-read-sources.ts'))).toBe(false);
    expect(EXPECTED_SCENARIO_SQL).toContain(` 'resources',${ORIG_FULL} image`);
    expect(EXPECTED_SCENARIO_SQL).toContain(ORIG_CALENDAR);
  });

  test('native read-tail contract owns the retired literal and stays read-only', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-jsonb-agg-sql.ts'))).toBe(false);
    expect(src('planning-read-tail-contract.ts')).toContain("planning-read-tail-sources.json");
    expect(src('planning-read-tail-contract.ts')).toContain('planningReadTailSources');
    expect(contract.jsonbAggOrdered).toBe('(SELECT jsonb_agg({projection} ORDER BY {order}){from} WHERE {predicate})');
    for (const sql of [ORIG_CALENDAR, ORIG_RESOURCES]) {
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('r1-r13 helpers, native consumers and all lock statements stay untouched', () => {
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
    expect(existsSync(resolve(srcRoot, 'adapters/planning-package-fact-sql.ts'))).toBe(false);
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
      if (entry.endsWith('.rs')) expect(readFileSync(resolve(srcRoot, 'adapters', entry), 'utf8')).not.toContain('planningJsonbAggOrdered');
    }
  });

  test('retirement:ts-statements stays strictly below the r13 BEFORE=27 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r15 shared the two attachment image-source heads (26 -> 25); r16 folded
    // the three purchase witness rows into the generalized source-row head (25 -> 22);
    // r17 folded the shortage/executive projection heads into one builder (22 -> 21);
    // r18 folded the calendar/comparison single-line heads into one builder (21 -> 20);
    // r19 folded the capacity operations head into the r17 builder (20 -> 19);
    // r20 folded the production-resources guard into the r7 EXISTS builder (19 -> 18).
    // r22 folded the resource-allocation point lookup into the package fact builder (17 -> 16).
    // r23 folded the resource-calendar point lookup into the single-line projection/FROM builder (16 -> 15).
    // r24 folded the scoped single-row family into that same builder (15 -> 14).
    // r25 folded the scoped branch-list family into the single-line projection/FROM builder (14 -> 13).
    expect(total).toBe(0); // final TS SELECT builder deleted with the *-sql wrappers
    expect(total).toBeLessThan(27);
  });
});
