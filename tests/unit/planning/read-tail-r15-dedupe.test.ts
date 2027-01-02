import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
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

// Verbatim pre-dedupe image-source literals from HEAD (byte-identity oracles
// only, never live query sources). Both sources have the same head --
// "SELECT <columns>,\n <image> image\n FROM <from>" -- and differ only in the
// fixed server-owned columns/image/FROM fragments, so one owner-local head now
// emits both. r1-r14 deduped the nested jsonb row/agg fragments, not this head.
const COMPARISON_ROW = "(SELECT to_jsonb(comparison) FROM planning_scenarios comparison WHERE comparison.id=CASE WHEN scenario.context_json IS JSON OBJECT THEN scenario.context_json::jsonb->>'comparisonScenarioId' END AND comparison.company_id=scenario.company_id)";
const RECOMMENDATION_ROW = '(SELECT to_jsonb(recommendation) FROM planning_recommendations recommendation WHERE recommendation.scenario_id=scenario.id)';
const CALENDAR_AGG = '(SELECT jsonb_agg(to_jsonb(calendar) ORDER BY calendar.work_date) FROM production_resource_calendar calendar WHERE calendar.resource_id=resource.id)';
const RESOURCES_AGG = `(SELECT jsonb_agg(jsonb_build_object('allocation',to_jsonb(allocation),'resource',to_jsonb(resource),
 'calendar',${CALENDAR_AGG}) ORDER BY allocation.id)
 FROM planning_resource_allocations allocation LEFT JOIN production_resources resource ON resource.id=allocation.resource_id AND resource.company_id=scenario.company_id WHERE allocation.scenario_id=scenario.id)`;
const ORIG_SCENARIO = `SELECT scenario.id,scenario.company_id,scenario.specification_id,scenario.warehouse_id,
 jsonb_build_object('scenario',to_jsonb(scenario),
 'comparison',${COMPARISON_ROW},
 'recommendation',${RECOMMENDATION_ROW},
 'resources',${RESOURCES_AGG}) image
 FROM planning_scenarios scenario`;
const ORIG_RECOMMENDATION = `SELECT recommendation.id,recommendation.scenario_id,scenario.company_id,
 jsonb_build_object('recommendation',to_jsonb(recommendation),'scenario',scenario.image) image
 FROM planning_recommendations recommendation LEFT JOIN (${ORIG_SCENARIO}) scenario ON scenario.id=recommendation.scenario_id`;


describe('Planning read-tail r15 parameterized image-source row family', () => {
  test('retired TS head is deleted; native registry owns both pre-dedupe sources', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-image-source-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-jsonb-row-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/planning-jsonb-agg-sql.ts'))).toBe(false);
    for (const sql of [ORIG_SCENARIO, ORIG_RECOMMENDATION]) {
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('live attachment sources are native bindless kinds over the byte-identical registry SQL', () => {
    expect(rustConst('SQL_ATTACHMENT_SCENARIO_SOURCE')).toBe(ORIG_SCENARIO);
    expect(rustConst('SQL_ATTACHMENT_RECOMMENDATION_SOURCE')).toBe(ORIG_RECOMMENDATION);
    const bridge = src('native-planning-read.ts');
    expect(bridge).not.toContain('PLANNING_RD_ATTACHMENT_SCENARIO_SOURCE'); expect(bridge).toContain("'attachments.planning-scenario-source-rows'");
    expect(bridge).not.toContain('PLANNING_RD_ATTACHMENT_RECOMMENDATION_SOURCE'); expect(bridge).toContain("'attachments.planning-recommendation-source-rows'");
    expect(bridge).not.toContain('nativePlanningSourceSql');
  });

  test('both former sites are retired to the native kinds behind the native bridge', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/attachment-read-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'public/attachment-read-sources.ts'))).toBe(false);
  });

  test('native include_str! contract owns all three attachment-lineage heads', () => {
    const contract = JSON.parse(src('planning-read-tail-sources.json')) as Record<string, string>;
    expect(contract).toEqual({
      sourceRows: 'SELECT {columns}{lead}{fragment} {alias}{tail}{from}',
      jsonbAggOrdered: '(SELECT jsonb_agg({projection} ORDER BY {order}){from} WHERE {predicate})',
      jsonbRowByKey: '(SELECT to_jsonb({alias}) FROM {table} {alias} WHERE {predicate})',
      tableLockShare: 'LOCK TABLE planning_scenarios,planning_recommendations,planning_scenario_events,planning_resource_allocations,production_resources,production_resource_calendar IN SHARE MODE',
      tableLockShareRowExclusive: 'LOCK TABLE planning_scenarios,planning_recommendations,planning_scenario_events,planning_resource_allocations,production_resources,production_resource_calendar IN SHARE ROW EXCLUSIVE MODE',
      resourceLock: 'SELECT id FROM production_resources WHERE id=? FOR UPDATE',
    });
    expect(Object.values(contract).map(sha)).toEqual([
      '477bb78fb7cce2562ef5eff1aa9bb123a87d87ba674df34e72701b83c4a978a4',
      'ac950a6afed9a2c87e7f1a6b94a832ef49e6f3236517a8846e8548b3547a6b4b',
      '5931da2fdf4ed68e3528618423fd40497f1feb480a4891a80486ba105c73a49f',
      '5106be8880c9b99660bb873156929cbb249d3600277d7f805e5abd03c7cfe54c',
      '09ce5386316eab135d463c04aad2f764142fb37f266949a97e6959e2ff428969',
      'c4bf6da434a10e96e83ed0aad7769690359151108bd286424299463242bad683',
    ]);
    expect(src('planning_read_tail_sources.rs')).toContain('include_str!("planning-read-tail-sources.json")');
    expect(src('planning_read_tail_sources.rs')).toContain('pub const PLANNING_READ_TAIL_SOURCES_JSON');
    expect(src('mod.rs')).toContain('planning_read_tail_sources');
    expect(readFileSync(resolve(srcRoot, 'public/planning_read_tail_sources.rs'), 'utf8')).toContain('render_source_rows');
    expect(readFileSync(resolve(srcRoot, 'public/mod.rs'), 'utf8')).toContain('planning_read_tail_sources');
    expect([ORIG_SCENARIO, ORIG_RECOMMENDATION].map(sha)).toEqual([
      '58159a7f67f7f371eba17074cc4ba91b2d8a705c785043c0e4f45b105cd58a18',
      '49a44654532553bc80b4a9e4a357072979687b38458fea81d9e5cddbad0481ea',
    ]);
  });

  test('TS wrappers are deleted; the native contract port stays read-only', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-image-source-sql.ts'))).toBe(false);
    expect(src('planning-read-tail-contract.ts')).toContain("planning-read-tail-sources.json");
    expect(src('planning-read-tail-contract.ts')).toContain('planningReadTailSources');
    for (const sql of [ORIG_SCENARIO, ORIG_RECOMMENDATION]) {
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('r1-r14 helpers, native reads and all lock statements stay untouched', () => {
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
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
    expect(existsSync(resolve(srcRoot, 'adapters/package-obligations.ts'))).toBe(false);

    const nativeRead = readFileSync(resolve(srcRoot, 'adapters/planning_read.rs'), 'utf8');
    expect(nativeRead).toContain('pub async fn workspace');
    expect(nativeRead).toContain('pub fn parse_shortages');
    for (const entry of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (entry.endsWith('.rs')) expect(readFileSync(resolve(srcRoot, 'adapters', entry), 'utf8')).not.toContain('planningImageSourceRows');
    }
  });

  test('retirement:ts-statements stays strictly below the r14 BEFORE=26 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r16 folded the three purchase witness rows into the generalized source-row
    // head (25 -> 22); r17 folded the shortage/executive projection heads (22 -> 21)
    // while keeping every emitted SQL byte-identical; r18 folded the calendar/comparison
    // single-line heads (21 -> 20); r19 folded the capacity operations head into
    // the r17 builder (20 -> 19); r20 folded the production-resources guard
    // into the r7 EXISTS builder (19 -> 18).
    // r22 folded the resource-allocation point lookup into the package fact builder (17 -> 16).
    // r23 folded the resource-calendar point lookup into the single-line projection/FROM builder (16 -> 15).
    // r24 folded the scoped single-row family into that same builder (15 -> 14).
    // r25 folded the scoped branch-list family into the single-line projection/FROM builder (14 -> 13).
    expect(total).toBe(0); // final TS SELECT builder deleted with the *-sql wrappers
    expect(total).toBeLessThan(26);
  });
});
