import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const contract = JSON.parse(src('planning-read-tail-sources.json')) as Record<string, string>;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');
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

// Verbatim pre-dedupe SQL from the r15 BEFORE=25 source (byte-identity
// oracles only, never live query sources). All three purchase witness rows and
// both r15 image rows share one generalized owner-local source-row head; only
// the fixed columns, projection, alias, FROM fragment and whitespace differ.
const ORIG_SCENARIO = "SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL";
const ORIG_RECOMMENDATION = "SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id";
const ORIG_RESOURCE = "SELECT id,company_id,branch_id,false advanced,jsonb_build_array(id,company_id,branch_id,created_by,created_at) witness FROM production_resources";
const ORIG_ATTACHMENT_SCENARIO = "SELECT scenario.id,scenario.company_id,scenario.specification_id,scenario.warehouse_id,\n jsonb_build_object('scenario',to_jsonb(scenario),\n 'comparison',(SELECT to_jsonb(comparison) FROM planning_scenarios comparison WHERE comparison.id=CASE WHEN scenario.context_json IS JSON OBJECT THEN scenario.context_json::jsonb->>'comparisonScenarioId' END AND comparison.company_id=scenario.company_id),\n 'recommendation',(SELECT to_jsonb(recommendation) FROM planning_recommendations recommendation WHERE recommendation.scenario_id=scenario.id),\n 'resources',(SELECT jsonb_agg(jsonb_build_object('allocation',to_jsonb(allocation),'resource',to_jsonb(resource),\n 'calendar',(SELECT jsonb_agg(to_jsonb(calendar) ORDER BY calendar.work_date) FROM production_resource_calendar calendar WHERE calendar.resource_id=resource.id)) ORDER BY allocation.id)\n FROM planning_resource_allocations allocation LEFT JOIN production_resources resource ON resource.id=allocation.resource_id AND resource.company_id=scenario.company_id WHERE allocation.scenario_id=scenario.id)) image\n FROM planning_scenarios scenario";
const ORIG_ATTACHMENT_RECOMMENDATION = "SELECT recommendation.id,recommendation.scenario_id,scenario.company_id,\n jsonb_build_object('recommendation',to_jsonb(recommendation),'scenario',scenario.image) image\n FROM planning_recommendations recommendation LEFT JOIN (SELECT scenario.id,scenario.company_id,scenario.specification_id,scenario.warehouse_id,\n jsonb_build_object('scenario',to_jsonb(scenario),\n 'comparison',(SELECT to_jsonb(comparison) FROM planning_scenarios comparison WHERE comparison.id=CASE WHEN scenario.context_json IS JSON OBJECT THEN scenario.context_json::jsonb->>'comparisonScenarioId' END AND comparison.company_id=scenario.company_id),\n 'recommendation',(SELECT to_jsonb(recommendation) FROM planning_recommendations recommendation WHERE recommendation.scenario_id=scenario.id),\n 'resources',(SELECT jsonb_agg(jsonb_build_object('allocation',to_jsonb(allocation),'resource',to_jsonb(resource),\n 'calendar',(SELECT jsonb_agg(to_jsonb(calendar) ORDER BY calendar.work_date) FROM production_resource_calendar calendar WHERE calendar.resource_id=resource.id)) ORDER BY allocation.id)\n FROM planning_resource_allocations allocation LEFT JOIN production_resources resource ON resource.id=allocation.resource_id AND resource.company_id=scenario.company_id WHERE allocation.scenario_id=scenario.id)) image\n FROM planning_scenarios scenario) scenario ON scenario.id=recommendation.scenario_id";


describe('Planning read-tail r16 generalized source-row head', () => {
  test('retired TS source-row builder is deleted; witness rows are native-owned', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-image-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-jsonb-agg-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-jsonb-row-sql.ts'))).toBe(false);
    for (const sql of [ORIG_SCENARIO, ORIG_RECOMMENDATION, ORIG_RESOURCE]) {
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|PG_ADVISORY/i);
    }
  });

  test('live purchase and attachment sources are native bindless kinds over their byte-identical registry SQL', () => {
    expect(rustConst('SQL_PURCHASE_SCENARIO_SOURCE')).toBe(ORIG_SCENARIO);
    expect(rustConst('SQL_PURCHASE_RECOMMENDATION_SOURCE')).toBe(ORIG_RECOMMENDATION);
    expect(rustConst('SQL_PURCHASE_RESOURCE_SOURCE')).toBe(ORIG_RESOURCE);
    expect(rustConst('SQL_ATTACHMENT_SCENARIO_SOURCE')).toBe(ORIG_ATTACHMENT_SCENARIO);
    expect(rustConst('SQL_ATTACHMENT_RECOMMENDATION_SOURCE')).toBe(ORIG_ATTACHMENT_RECOMMENDATION);
    const bridge = src('native-planning-read.ts');
    expect(bridge).not.toContain('PLANNING_RD_PURCHASE_SCENARIO_SOURCE'); expect(bridge).toContain("'purchases.planning-scenario-rows'");
    expect(bridge).not.toContain('PLANNING_RD_PURCHASE_RECOMMENDATION_SOURCE'); expect(bridge).toContain("'purchases.planning-recommendation-rows'");
    expect(bridge).not.toContain('PLANNING_RD_PURCHASE_RESOURCE_SOURCE'); expect(bridge).toContain("'purchases.planning-resource-rows'");
    expect(bridge).not.toContain('PLANNING_RD_ATTACHMENT_SCENARIO_SOURCE'); expect(bridge).toContain("'attachments.planning-scenario-source-rows'");
    expect(bridge).not.toContain('PLANNING_RD_ATTACHMENT_RECOMMENDATION_SOURCE'); expect(bridge).toContain("'attachments.planning-recommendation-source-rows'");
    expect(bridge).not.toContain('nativePlanningSourceSql');
  });

  test('r15 image head is owned verbatim by the native generalized head', () => {
    expect(contract.sourceRows).toBe('SELECT {columns}{lead}{fragment} {alias}{tail}{from}');
    expect(src('planning_read_tail_sources.rs')).toContain('pub fn render_source_rows');
    expect(src('planning_read_tail_sources.rs')).toContain('SELECT a,b,');
  });

  test('purchase locks are manufacturing-owned descriptors; source fragments are native kinds', () => {
    const purchase = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(selectCount(purchase)).toBe(0);
    expect(purchase).toContain('export function manufacturingPurchaseSourceReadLocks');
    expect(purchase).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchase).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
    expect(existsSync(resolve(srcRoot, 'adapters/attachment-read-sources.ts'))).toBe(false);
    expect(purchase).not.toContain('nativePlanningSourceSql');
    expect(purchase).not.toContain('PLANNING_RD_PURCHASE_SCENARIO_SOURCE');
    expect(purchase).not.toContain('PLANNING_RD_PURCHASE_RECOMMENDATION_SOURCE');
    expect(purchase).not.toContain('PLANNING_RD_PURCHASE_RESOURCE_SOURCE');
    expect(purchase).not.toContain('.bind(');
    expect(purchase).not.toContain('LOCK TABLE');
    expect(existsSync(resolve(srcRoot, 'adapters/package-obligations.ts'))).toBe(false);
    const lockRegistry = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/public/native_command.rs'), 'utf8');
    expect(lockRegistry).toContain('LOCK TABLE planning_scenarios,planning_recommendations,planning_scenario_events,planning_resource_allocations,production_resources,production_resource_calendar IN SHARE MODE');
    expect(lockRegistry).toContain('LOCK TABLE planning_scenarios,planning_recommendations,planning_scenario_events,planning_resource_allocations,production_resources,production_resource_calendar IN ROW SHARE MODE');
  });

  test('five retired sources keep their exact byte digests', () => {
    expect([ORIG_SCENARIO, ORIG_RECOMMENDATION, ORIG_RESOURCE, ORIG_ATTACHMENT_SCENARIO, ORIG_ATTACHMENT_RECOMMENDATION].map(sha)).toEqual([
      'b0700b7df65b8e7742a6a5be3530b6d32f78c6b2cb973fc8d33e5b983ffdecf4',
      '9281d9b1670d870f003663f9c3cae380525bfde6da1cd23f3ec2dd99ceda1fc2',
      'b5750ec8c4c8bc02f89ff95bda36b8e38fc63d378bbe80c0293cb4fc1d4005ca',
      '58159a7f67f7f371eba17074cc4ba91b2d8a705c785043c0e4f45b105cd58a18',
      '49a44654532553bc80b4a9e4a357072979687b38458fea81d9e5cddbad0481ea',
    ]);
  });

  test('native read-tail contract owns the retired literal and stays read-only', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-image-source-sql.ts'))).toBe(false);
    expect(src('planning-read-tail-contract.ts')).toContain("planning-read-tail-sources.json");
    expect(src('planning-read-tail-contract.ts')).toContain('planningReadTailSources');
    expect(src('planning-read-tail-contract.ts')).not.toContain('fillPlanningReadTail');
    expect(contract.sourceRows).toBe('SELECT {columns}{lead}{fragment} {alias}{tail}{from}');
    for (const sql of [ORIG_SCENARIO, ORIG_RECOMMENDATION, ORIG_RESOURCE, ORIG_ATTACHMENT_SCENARIO, ORIG_ATTACHMENT_RECOMMENDATION]) {
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|PG_ADVISORY/i);
    }
  });

  test('r1-r15 helpers, native reads and all lock statements stay untouched', () => {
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
    const executiveMetrics = readFileSync(resolve(__dirname, '../../../platform/runtime/server/src/adapters/executive/metrics.ts'), 'utf8');
    expect(executiveMetrics).not.toContain('planningBranchDisplayLabelSql');
    expect(executiveMetrics).not.toContain('metricLabelCountProjection');
    expect(executiveMetrics).toContain('execMetricKind');

    const nativeRead = readFileSync(resolve(srcRoot, 'adapters/planning_read.rs'), 'utf8');
    expect(nativeRead).toContain('pub async fn workspace');
    expect(nativeRead).toContain('pub fn parse_shortages');
    for (const entry of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (entry.endsWith('.rs')) {
        const text = readFileSync(resolve(srcRoot, 'adapters', entry), 'utf8');
        expect(text).not.toContain('planningSourceRows');
        expect(text).not.toContain('planningImageSourceRows');
      }
    }
  });

  test('retirement:ts-statements stays strictly below the r15 BEFORE=25 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r16: the two canonical purchase witness rows (-2) and the compact
    // resource witness row folded into the generalized r15 head (-1);
    // r17 folded the shortage/executive projection heads (22 -> 21);
    // r18 folded the calendar/comparison single-line heads (21 -> 20);
    // r19 folded the capacity operations head into the r17 builder (20 -> 19);
    // r20 folded the production-resources guard into the r7 EXISTS builder (19 -> 18).
    // r22 folded the resource-allocation point lookup into the package fact builder (17 -> 16).
    // r23 folded the resource-calendar point lookup into the single-line projection/FROM builder (16 -> 15).
    // r24 folded the scoped single-row family into that same builder (15 -> 14).
    // r25 folded the scoped branch-list family into the single-line projection/FROM builder (14 -> 13).
    expect(total).toBe(0); // final TS SELECT builder deleted with the *-sql wrappers
    expect(total).toBeLessThan(25);
  });
});
