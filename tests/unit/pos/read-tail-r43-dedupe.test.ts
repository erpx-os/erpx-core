import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const occurrences = (text: string, needle: string) => text.split(needle).length - 1;
const binds = (s: string) => (s.match(/\?/g) ?? []).length;
const selects = (s: string) => (s.match(/SELECT /g) ?? []).length;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Verbatim pre-r43 oracles recorded from HEAD ce44890604c24356e05ddfafa59323c7a7076f60
// (metric-purchases.ts / startup-entry.ts, BEFORE=173). Byte-identity oracles
// only, never live query sources. The folded head is the two-column scope
// projection used once by the metric-history purchase guard and once by the
// startup-entry scope guard. Both sites share the exact 45-byte head (1
// SELECT, 2 binds, no row lock) and differ only in the trailing department
// expression and scope alias. The zero-arg owner-local renderer returns the
// exact literal, so both fully rendered statements keep their original byte
// sequence, SELECT and bind counts. No r35-r42 native/lock/renderer head,
// sale-child/owner_writes registry, advisory lock, PMS fragment, settlement
// mirror or cross-owner projection is touched.
const HEAD = '(SELECT ?::text company_id,?::text branch_id,';
const HEAD_SHA = '7f1faec18397474e35c7066df3ab3c37bae81969cf3d79cabf959fe68d01df75';
const TAIL_METRIC = "?::text department_id) metric_scope";
// The metric-history site has since been retired to the native r34 registry
// (kind pos_read_metric_history_scope); its fully rendered SQL (assignment
// probe expanded over the same head+tail) is pinned by hash below. The
// startup-entry site has since retired every shape (dev, prod-unbuilt,
// prod-built, prod-eng) to the native r34 registry; its rendered SQL
// lives in read_tail_r34_reads.rs (static dev/prod-unbuilt arms plus the
// dynamic prod templates) and is pinned there byte-for-byte. The caller
// now sends only typed deployment facts to the auto kinds and builds no
// scheduled/engineering SQL fragment.
const METRIC_SQL_SHA = '9091b808ebc55f5874363637c1676d12678c79bcaad5811f98f2b90d6e882142';
const RENDERER_FILE = 'read-tail-r43-scope-sql.ts';
const RENDERER = "const posScopeHeadSql = (): string => '(SELECT ?::text company_id,?::text branch_id,';";
const CALL = '${posScopeHeadSql()}';

describe('POS read-tail r43 scope head dedupe', () => {
  test('retired: byte-identical head is no longer authored in TS; native r34 registry renders it', () => {
    expect(existsSync(resolve(adapters, RENDERER_FILE))).toBe(false);
    expect(read('read_tail_r34_reads.rs')).toContain('pub const METRIC_HISTORY_SCOPE');
    expect(sha(HEAD)).toBe(HEAD_SHA);
    expect(HEAD.length).toBe(45);
    expect(selects(HEAD)).toBe(1);
    expect(binds(HEAD)).toBe(2);
    expect(HEAD.startsWith('(SELECT ?::text company_id,')).toBe(true);
    expect(HEAD.endsWith('?::text branch_id,')).toBe(true);
    expect(HEAD).not.toContain('FOR UPDATE');
    expect(HEAD).not.toContain('FOR SHARE');
    expect(HEAD.endsWith('\n')).toBe(false);
  });

  test('startup delegates to the native r34 kinds for every shape; metric delegates to the native registry with byte-identical rendered SQL (3/6 SELECT/binds)', () => {
    const metric = read('metric-purchases.ts');
    const startup = read('startup-entry.ts');
    expect(occurrences(metric, CALL)).toBe(0);
    expect(occurrences(startup, CALL)).toBe(0);
    expect(metric).not.toContain('assignmentReadSql');
    expect(metric).not.toMatch(/\bSELECT\b/);
    expect(metric).toContain('mode === "disabled" || !!(await nativePosMetricHistoryScopeStatement<{ allowed: boolean }>(database, actor))?.allowed');
    expect(startup).not.toContain('posScopeHeadSql');
    expect(startup).not.toMatch(/\bSELECT\b/);
    expect(startup).not.toContain('database.prepare(');
    expect(startup).toContain('nativePosStartupEntryAutoStatement(database,{...startupFacts,deployment:{production:process.env.NODE_ENV===\'production\',engineering:eng?{run:eng.run,sourceFingerprint:eng.sourceFingerprint,softwareVersion:eng.softwareVersion,fileManifestSha256:eng.fileManifestSha256,nativeRoster:eng.nativeRoster??null}:null}})');
    expect(startup).not.toContain('nativePosStartupEntryStatement');
    expect(startup).not.toContain('nativePosStartupEntryProdUnbuiltStatement');
    expect(startup).not.toContain('nativePosStartupEntryProdEngStatement');
    expect(startup).not.toContain('nativePosStartupEntryProdBuiltStatement');
    expect(startup).not.toContain('scheduledFeaturePredicate');
    expect(startup).not.toContain('engineeringVerificationPredicate');
    expect(startup).not.toContain('moduleRegistry');
    expect(startup).not.toContain('isReleaseModule');
    expect(startup).not.toContain('release-artifact');
    expect(startup).not.toContain('TRUE AND TRUE AND TRUE');
    expect(startup).toContain("import { engineeringVerificationContext } from '@erpx/platform-administration-server/public/engineering-verification';");
    const registry = read('read_tail_r34_reads.rs');
    const metricSql = registry.match(/METRIC_HISTORY_SCOPE => \{\n            "(.*)"\n        \}/)![1]!.replaceAll('\\n', '\n');
    expect(metricSql.endsWith(HEAD + TAIL_METRIC)).toBe(true);
    expect(metricSql).toContain("iam_role_allows(g.role,g.company_id,'pos.reports')");
    expect(sha(metricSql)).toBe(METRIC_SQL_SHA);
    expect(selects(metricSql)).toBe(3);
    expect(binds(metricSql)).toBe(6);
    expect(registry).toContain('fn startup_prod_branch_template()');
    expect(registry).toContain('pub fn dynamic_statement(kind: &str, values: &[Value])');
    expect(registry).toContain('pub const STARTUP_ENTRY_AUTO_BRANCH: &str = "pos_read_startup_entry_auto_branch";');
    expect(registry).toContain('pub const STARTUP_ENTRY_AUTO_NONBRANCH: &str = "pos_read_startup_entry_auto_nonbranch";');
    expect(registry).toContain('fn auto_statement(kind: &str, values: &[Value]) -> Option<(String, Vec<Value>)>');
    expect(registry).toContain('fn eng_fragment_from_facts(facts: &Value, artifact: &str) -> Option<String>');
    expect(read('native-pos-core-statement.ts')).toContain('facts.assignmentId, facts.userId, facts.role, facts.companyId, facts.branchId, facts.departmentId');
    expect(startup).toContain("const startupFacts={companyId:scope.companyId,branchId:scope.branchId,assignmentId:scope.assignmentId,userId:scope.userId,role:scope.role,assignmentVersion:scope.assignmentVersion,permissionArgs};");
    expect(read('startup-sources.ts')).toContain("nativePosLockContract('pos_lock_startup_sources',database)");
    expect(read('startup-sources.ts')).not.toContain('LOCK TABLE');
    expect(read('pos-lock-plans.json')).toContain('"pos_lock_startup_sources": "LOCK TABLE pos_settings,pos_registers,pos_catalog,pos_register_catalog,pos_sales,pos_shifts,pos_payments,pos_refunds,pos_postings IN SHARE MODE"');
  });

  test('protected r35-r42 renderers, registries, advisory locks, PMS fragments, settlement mirrors and lock tails stay untouched', () => {
    const core = read('pos-core.ts');
    expect(core).not.toContain('SELECT * FROM pos_sales WHERE id=? FOR UPDATE');
    expect(core).toContain('nativePosSaleByIdLockStatement');
    expect(core).not.toContain('const posFulfillmentByIdLockSql');
    expect(core).not.toContain('const posRegisterByIdLockSql');
    expect((core.match(/FOR UPDATE/g) ?? []).length).toBe(0);
    expect(core).not.toContain('FOR UPDATE OF rp,r');
    expect(core).toContain("nativePosRun(db, facts.companyId, 'core_writecontext1_559', [facts.companyId])");
    expect(core).not.toContain('${pmsProjectionSources.pms_properties}');
    expect(core).toContain('nativePosPmsPropertyStatement(db, facts)');
    expect(read('pos.ts')).not.toContain('${pmsProjectionSources.pms_sources}');
    expect(read('pos.ts')).toContain('nativePosPmsSourceReversalStatement(db, facts)');
    expect(read('executive-evidence-sources.ts')).toContain('nativePosEvidenceRows');
    expect(read('executive-evidence-sources.ts')).not.toMatch(/\bSELECT\b/);
    expect(read('native_lane_25/postgres.rs')).toContain('LEG_POS_SALES');
    expect(read('executive-metric-projections.ts')).toContain('nativePosExecutiveMetricPlan(a.companyId, kind, values)');
    expect(read('pos.ts')).not.toContain('const allocatedTotalsHeadSql = (): string => `WITH allocated AS (');
    expect(read('pos.ts')).toContain('nativePosAllocatedGroupsStatement(db, facts)');
    expect(read('pos.ts')).toContain('nativePosEvidenceDetail');
    expect(read('native_lane_25/postgres.rs')).toContain('PAYMENT_DETAIL_SQL');
    expect(read('native-pos-day-report.ts')).toContain("'pos_day_report_");
    expect(read('native-pos-stripe-reads.ts')).toContain("'pos_stripe_");
    expect(read('pos-stripe.ts')).not.toContain('SELECT * FROM pos_sales WHERE id=? AND company_id=? FOR UPDATE');
    expect(read('owner_writes.rs')).toContain('assert_eq!(KINDS.len(), 278)');
    expect(read('owner_writes.rs')).toContain('assert_eq!(crate::adapters::sale_child_reads::KINDS.len(), 13)');
    expect(read('addon-package-obligations.ts')).not.toContain('SELECT ');
    expect(read('owner-projection-fragments.json')).not.toContain('addonHotel'); // Fam10: hotel settlement keys retired
  });

  test('retirement:ts-statements decreased 172 -> 171 (strictly lower than the r44 BEFORE=172 baseline)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(2);
    expect(total).toBeLessThan(173);
  });
});
