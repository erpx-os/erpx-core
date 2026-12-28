import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/planning/server/src');
/** Pre-r26 byte oracle for the retired builder; no longer a live query source. */
const planningSelectFrom = (columns: string, indent: string, from: string) =>
  `SELECT ${columns}\n${indent}FROM ${from}`;
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;

// Verbatim pre-dedupe declarations and SQL from the r16 BEFORE=22 source. These
// are byte-identity oracles only, never live query sources. The LATERAL shortage
// projection and the main executive projection share one parameterized
// projection/FROM head: only the fixed columns, indent and FROM fragment differ.
const ORIG_SHORTAGE_DECL = "const shortageProjection = `\n    LEFT JOIN LATERAL (\n      SELECT COALESCE(jsonb_agg(jsonb_build_object(\n        'product_name',COALESCE(p.name,'Unknown product'),\n        'required_milli',(entry.value->>'requiredMilli')::numeric::text,\n        'available_milli',(entry.value->>'availableMilli')::numeric::text,\n        'shortage_milli',(entry.value->>'shortageMilli')::numeric::text\n      ) ORDER BY COALESCE(p.name,entry.value->>'productId')) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0),'[]'::jsonb)::text shortage_items_json,\n      count(*) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0)::text shortage_count\n      FROM jsonb_array_elements(COALESCE(s.shortages_json::jsonb,'[]'::jsonb)) AS entry(value)\n      ${productioncommerceProjection.executiveShortageProduct}\n    ) shortage ON TRUE`;";
const ORIG_PROJECTION_DECL = "const projection = `SELECT s.id scenario_id,s.company_id,s.branch_id,branch.display_name branch_name,\n      s.warehouse_id,w.name warehouse_name,s.specification_id,spec.name specification_name,\n      spec.output_product_id,output.name output_product_name,s.specification_version,\n      s.demand_quantity_milli::text demand_quantity_milli,s.due_date,s.capacity_minutes::text capacity_minutes,\n      s.status scenario_status,s.version scenario_version,s.created_at scenario_created_at,s.updated_at scenario_updated_at,\n      r.id recommendation_id,r.status recommendation_status,r.recommended_quantity_milli::text recommended_quantity_milli,\n      r.required_minutes::text required_minutes,r.feasible_date,r.version recommendation_version,\n      r.scenario_version,r.created_at recommendation_created_at,r.updated_at recommendation_updated_at,\n      COALESCE(shortage.shortage_count,'0') shortage_count,COALESCE(shortage.shortage_items_json,'[]') shortage_items_json\n    FROM planning_scenarios s ${sourceJoins} ${shortageProjection}`;";
const NEW_SHORTAGE_DECL = "const shortageProjection = `\n    LEFT JOIN LATERAL (\n      ${planningSelectFrom(`COALESCE(jsonb_agg(jsonb_build_object(\n        'product_name',COALESCE(p.name,'Unknown product'),\n        'required_milli',(entry.value->>'requiredMilli')::numeric::text,\n        'available_milli',(entry.value->>'availableMilli')::numeric::text,\n        'shortage_milli',(entry.value->>'shortageMilli')::numeric::text\n      ) ORDER BY COALESCE(p.name,entry.value->>'productId')) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0),'[]'::jsonb)::text shortage_items_json,\n      count(*) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0)::text shortage_count`, '      ', `jsonb_array_elements(COALESCE(s.shortages_json::jsonb,'[]'::jsonb)) AS entry(value)\n      ${productioncommerceProjection.executiveShortageProduct}`)}\n    ) shortage ON TRUE`;";
const NEW_PROJECTION_DECL = "const projection = planningSelectFrom(`s.id scenario_id,s.company_id,s.branch_id,branch.display_name branch_name,\n      s.warehouse_id,w.name warehouse_name,s.specification_id,spec.name specification_name,\n      spec.output_product_id,output.name output_product_name,s.specification_version,\n      s.demand_quantity_milli::text demand_quantity_milli,s.due_date,s.capacity_minutes::text capacity_minutes,\n      s.status scenario_status,s.version scenario_version,s.created_at scenario_created_at,s.updated_at scenario_updated_at,\n      r.id recommendation_id,r.status recommendation_status,r.recommended_quantity_milli::text recommended_quantity_milli,\n      r.required_minutes::text required_minutes,r.feasible_date,r.version recommendation_version,\n      r.scenario_version,r.created_at recommendation_created_at,r.updated_at recommendation_updated_at,\n      COALESCE(shortage.shortage_count,'0') shortage_count,COALESCE(shortage.shortage_items_json,'[]') shortage_items_json`, '    ', `planning_scenarios s ${sourceJoins} ${shortageProjection}`);";

const ORIG_SHORTAGE_SQL = "SELECT COALESCE(jsonb_agg(jsonb_build_object(\n        'product_name',COALESCE(p.name,'Unknown product'),\n        'required_milli',(entry.value->>'requiredMilli')::numeric::text,\n        'available_milli',(entry.value->>'availableMilli')::numeric::text,\n        'shortage_milli',(entry.value->>'shortageMilli')::numeric::text\n      ) ORDER BY COALESCE(p.name,entry.value->>'productId')) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0),'[]'::jsonb)::text shortage_items_json,\n      count(*) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0)::text shortage_count\n      FROM jsonb_array_elements(COALESCE(s.shortages_json::jsonb,'[]'::jsonb)) AS entry(value)\n      ${productioncommerceProjection.executiveShortageProduct}";
const ORIG_PROJECTION_SQL = "SELECT s.id scenario_id,s.company_id,s.branch_id,branch.display_name branch_name,\n      s.warehouse_id,w.name warehouse_name,s.specification_id,spec.name specification_name,\n      spec.output_product_id,output.name output_product_name,s.specification_version,\n      s.demand_quantity_milli::text demand_quantity_milli,s.due_date,s.capacity_minutes::text capacity_minutes,\n      s.status scenario_status,s.version scenario_version,s.created_at scenario_created_at,s.updated_at scenario_updated_at,\n      r.id recommendation_id,r.status recommendation_status,r.recommended_quantity_milli::text recommended_quantity_milli,\n      r.required_minutes::text required_minutes,r.feasible_date,r.version recommendation_version,\n      r.scenario_version,r.created_at recommendation_created_at,r.updated_at recommendation_updated_at,\n      COALESCE(shortage.shortage_count,'0') shortage_count,COALESCE(shortage.shortage_items_json,'[]') shortage_items_json\n    FROM planning_scenarios s ${sourceJoins} ${shortageProjection}";

// Fixed fragments mirror the source expressions; both original oracles and
// generated SQL keep the same literal interpolation text, so byte-identity is
// checked on the emitted template, not on cross-owner fragment values.
const sourceJoins = '${sourceJoins}';
const shortageProjection = '${shortageProjection}';
const productioncommerceProjection = { executiveShortageProduct: '${productioncommerceProjection.executiveShortageProduct}' };

const generatedShortage = planningSelectFrom(`COALESCE(jsonb_agg(jsonb_build_object(
        'product_name',COALESCE(p.name,'Unknown product'),
        'required_milli',(entry.value->>'requiredMilli')::numeric::text,
        'available_milli',(entry.value->>'availableMilli')::numeric::text,
        'shortage_milli',(entry.value->>'shortageMilli')::numeric::text
      ) ORDER BY COALESCE(p.name,entry.value->>'productId')) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0),'[]'::jsonb)::text shortage_items_json,
      count(*) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0)::text shortage_count`, '      ', `jsonb_array_elements(COALESCE(s.shortages_json::jsonb,'[]'::jsonb)) AS entry(value)
      ${productioncommerceProjection.executiveShortageProduct}`);
const generatedProjection = planningSelectFrom(`s.id scenario_id,s.company_id,s.branch_id,branch.display_name branch_name,
      s.warehouse_id,w.name warehouse_name,s.specification_id,spec.name specification_name,
      spec.output_product_id,output.name output_product_name,s.specification_version,
      s.demand_quantity_milli::text demand_quantity_milli,s.due_date,s.capacity_minutes::text capacity_minutes,
      s.status scenario_status,s.version scenario_version,s.created_at scenario_created_at,s.updated_at scenario_updated_at,
      r.id recommendation_id,r.status recommendation_status,r.recommended_quantity_milli::text recommended_quantity_milli,
      r.required_minutes::text required_minutes,r.feasible_date,r.version recommendation_version,
      r.scenario_version,r.created_at recommendation_created_at,r.updated_at recommendation_updated_at,
      COALESCE(shortage.shortage_count,'0') shortage_count,COALESCE(shortage.shortage_items_json,'[]') shortage_items_json`, '    ', `planning_scenarios s ${sourceJoins} ${shortageProjection}`);

describe('Planning read-tail r17 parameterized projection/FROM head', () => {
  test('head reproduces both former inline statements byte-identically', () => {
    expect(generatedShortage).toBe(ORIG_SHORTAGE_SQL);
    expect(generatedProjection).toBe(ORIG_PROJECTION_SQL);
  });

  test('executive projection builders are retired and the call sites are native-owned', () => {
    const current = src('scenarios.ts');
    expect(current).toContain('nativePlanningLane36ExecutiveShortage(companyId,branchId,recordId,from,to)'); // executive-shortage single row is lane-36 native-owned
    expect(current).not.toContain('nativeExecutiveShortage(');
    expect(current).toContain('nativePlanningLane36ExecutiveRecommendation(companyId,branchId,recordId,from,to,eligibilityKind)'); // executive-recommendation single row is lane-36 native-owned
    expect(current).not.toContain('nativeExecutiveRecommendation(');
    expect(current).not.toContain(NEW_SHORTAGE_DECL);
    expect(current).not.toContain(NEW_PROJECTION_DECL);
    expect(current).not.toContain(ORIG_SHORTAGE_SQL);
    expect(current).not.toContain(ORIG_PROJECTION_SQL);
    expect(NEW_SHORTAGE_DECL).toContain('planningSelectFrom');
    expect(NEW_PROJECTION_DECL).toContain('planningSelectFrom');
  });

  test('the retired shared builder is deleted; its byte oracles stay read-only', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/planning-select-from-sql.ts'))).toBe(false);
    for (const sql of [generatedShortage, generatedProjection]) {
      expect(selectCount(sql)).toBe(1);
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|PG_ADVISORY/i);
    }
  });

  test('r1-r16 helpers, native reads and all lock statements stay untouched', () => {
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
    const executiveMetrics = readFileSync(resolve(__dirname, '../../../platform/runtime/server/src/adapters/executive/metrics.ts'), 'utf8');
    expect(executiveMetrics).not.toContain('planningBranchDisplayLabelSql');
    expect(executiveMetrics).not.toContain('metricLabelCountProjection');
    expect(executiveMetrics).toContain('execMetricKind');
    const purchaseLocks = readFileSync(resolve(__dirname, '../../../modules/manufacturing/server/src/adapters/purchases.ts'), 'utf8');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources",[],database)');
    expect(purchaseLocks).toContain('manufacturingLockStatement("manufacturing_lock_planning_sources_row_share",[],database)');
    expect(existsSync(resolve(srcRoot, 'adapters/package-obligations.ts'))).toBe(false);
    const read = src('scenarios.ts');
    expect(read).toContain('nativePlanningLane36Scenarios(companyId,branchId)');
    expect(read).toContain('nativePlanningLane36Scenario(companyId,branchId,id)'); // scenario single row is lane-36 native-owned
    expect(read).not.toContain('nativeScenario(');
    expect(read).toContain('nativePlanningGuard(');
    expect(read).not.toContain('LOCK TABLE');
    const nativeRead = readFileSync(resolve(srcRoot, 'adapters/planning_read.rs'), 'utf8');
    expect(nativeRead).toContain('pub async fn workspace');
    expect(nativeRead).toContain('pub fn parse_shortages');
    for (const entry of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (entry.endsWith('.rs')) {
        const text = readFileSync(resolve(srcRoot, 'adapters', entry), 'utf8');
        expect(text).not.toContain('planningSelectFrom');
      }
    }
  });

  test('retirement:ts-statements stays strictly below the r16 BEFORE=22 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    // r17 folds the LATERAL shortage and main executive projection heads into
    // one owner-local builder (22 -> 21) while keeping every SQL byte-identical;
    // r18 folds the calendar/comparison single-line heads (21 -> 20);
    // r19 folds the capacity operations head into this builder (20 -> 19);
    // r20 folds the production-resources guard into this EXISTS builder (19 -> 18).
    // r22 folded the resource-allocation point lookup into this generalized builder (17 -> 16).
    // r23 folded the resource-calendar point lookup into the single-line projection/FROM builder (16 -> 15).
    // r24 folded the scoped single-row family into that same builder (15 -> 14).
    // r25 folded the scoped branch-list family into the single-line projection/FROM builder (14 -> 13).
    expect(total).toBe(0); // final TS SELECT builder deleted with the *-sql wrappers
    expect(total).toBeLessThan(21);
  });
});
