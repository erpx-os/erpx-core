import { describe, expect, test } from 'vitest';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../platform/runtime/server/src');
const adapterDir = resolve(srcRoot, 'adapters');
const src = (name: string) => readFileSync(resolve(adapterDir, name), 'utf8');
const tails = () =>
  JSON.parse(readFileSync(resolve(adapterDir, 'read-tail-sources.json'), 'utf8')) as Record<string, string>;
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const writePattern = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET/i;

const tsFiles = () => {
  const found: string[] = [];
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (entry.name.endsWith('.ts')) found.push(path);
    }
  };
  walk(srcRoot);
  return found;
};

// r4 (BEFORE=54, held with evidence at e4cc41bc3: 58 distinct literals, no
// safe family) is closed by the later rounds: every runtime-owned read now
// composes the native-bound read-tail contract or plans a native control-plane
// kind. No SELECT-bearing TypeScript remains: the dev-only ezze demo carrier
// is deleted and its four consumers call the native Executive endpoints
// directly, and the dynamic metric-source drilldown over caller-supplied
// owner SQL delegates its reads to the native Executive endpoint; neither
// carries SQL.
describe('Runtime read-tail r4 closure: no runtime-owned TS read remains', () => {
  test('no file carries SELECT (0)', () => {
    const carriers = tsFiles()
      .map(file => [file.slice(srcRoot.length + 1), selectCount(readFileSync(file, 'utf8'))] as const)
      .filter(([, count]) => count > 0)
      .sort();
    expect(carriers).toEqual([]);
  });

  test('ezze carrier is deleted: consumers call the native Executive endpoints directly', () => {
    expect(existsSync(resolve(adapterDir, 'executive/ezze-demo.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'public/executive/ezze-demo.ts'))).toBe(false);
    const pkg = JSON.parse(readFileSync(resolve(srcRoot, '../package.json'), 'utf8')) as { exports: Record<string, string> };
    expect(pkg.exports['./public/executive/ezze-demo']).toBeUndefined();
    const nativeReads = src('executive/native-reads.ts');
    expect(nativeReads).not.toContain('nativeEzze');
    expect(nativeReads).not.toContain('ezze-demo/');
    expect(selectCount(nativeReads)).toBe(0);
  });

  test('ezze consumers call native Executive endpoints directly (no local TS gate)', async () => {
    const root = resolve(srcRoot, '../../../..');
    const route = readFileSync(resolve(root, 'products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/executive/[[...path]]/route.ts'), 'utf8');
    const screen = readFileSync(resolve(root, 'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/home/screen.tsx'), 'utf8');
    const presenter = readFileSync(resolve(root, 'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/home/ezze-demo.tsx'), 'utf8');
    const report = readFileSync(resolve(root, 'platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/home/ezze-report.tsx'), 'utf8');
    for (const consumer of [route, screen, presenter, report]) {
      expect(consumer).not.toContain('public/executive/ezze-demo');
      expect(consumer).not.toContain('canViewEzzeDemo');
      expect(consumer).not.toContain('ezze-dev.jesadakorn.com');
      expect(consumer).not.toContain('EZZE_DEMO_ACCESS_REQUIRED');
      expect(consumer).not.toContain('readEzzeMetrics');
      expect(consumer).not.toContain('generateEzzeNarrative');
      expect(consumer).not.toContain('readEzzeExampleDocuments');
      expect(selectCount(consumer)).toBe(0);
    }
    // Fail-closed direct native calls: config-gated transport in each server consumer.
    expect(route).toContain('ERPX_NATIVE_EXECUTIVE_READS_CONFIG');
    expect(route).toContain('ezze-demo/metrics');
    expect(route).toContain('ezze-demo/narrative');
    expect(route).toContain('nativeEzzeMetrics(actor)');
    expect(route).toContain('nativeEzzeNarrative(actor, metrics)');
    expect(presenter).toContain('ERPX_NATIVE_EXECUTIVE_READS_CONFIG');
    expect(presenter).toContain('ezze-demo/metrics');
    expect(presenter).toContain('ezze-demo/documents');
    expect(presenter).toContain('nativeEzzeDocuments(actor)');
    expect(screen).toContain('nativeEzzeMetrics(actor)');
    expect(report).toContain('export type EzzeMetrics');
    // Single shared read: screen probe result is passed to both presenters
    // (like EzzeReport initial={metrics}); the documents page reads documents.
    expect(presenter).toContain('EzzeFeedRail({ metrics }');
    expect(presenter).toContain('EzzeExecutivePage({ metrics }');
    expect(screen).toContain('<EzzeExecutivePage metrics={metrics}');
    expect(screen).toContain('<EzzeFeedRail metrics={metrics}');
    // Native deny arrives as coded Error (consumer native clients fail(code)); http.ts maps it to 403, not 500.
    const http = src('http.ts');
    expect(http).toContain('message === "EZZE_DEMO_ACCESS_REQUIRED"');
    expect(http).toContain('new ApiError(403, "EZZE_DEMO_ACCESS_REQUIRED", "Select the Ezze Demo Owner work role.")');
    const { errorResponse } = await import('@erpx/platform-runtime-server/adapters/http');
    const denied = errorResponse(new Error('EZZE_DEMO_ACCESS_REQUIRED'));
    expect(denied.status).toBe(403);
    expect((await denied.json()).error).toMatchObject({ code: 'EZZE_DEMO_ACCESS_REQUIRED', message: 'Select the Ezze Demo Owner work role.' });
  });

  test('metric-sources facade deleted: metrics.ts delegates owner SQL to the native endpoint and owns no table read', () => {
    // W274 cutover: the adapters/executive/metric-sources facade is deleted;
    // its only in-scope consumer (support/brand source closures in
    // adapters/executive/metrics.ts) now calls the native client directly,
    // keeping the legacy ApiError mapping and page shape local. Rust owner:
    // read_metric_sources/dispatch_metric_sources (executive_reads.rs),
    // route POST executive/metric-sources, composition-mounted.
    expect(existsSync(resolve(adapterDir, 'executive/metric-sources.ts'))).toBe(false);
    const metric = src('executive/metrics.ts');
    expect(metric).toContain('async function readMetricSources(actor: WorkContext');
    expect(metric).toContain('nativeMetricSources(actor');
    expect(metric).toContain('METRIC_GROUP_NOT_FOUND');
    expect(metric).not.toContain('public/executive/metric-sources');
    expect(metric).not.toContain('metricSourceQuery');
    expect(selectCount(metric)).toBe(0);
    expect(metric).not.toMatch(writePattern);
    for (const owned of ['holding_bindings', 'executive_generation_jobs', 'runtime_health']) {
      expect(metric).not.toContain(owned);
    }
  });

  test('no runtime TypeScript file carries a write statement', () => {
    for (const file of tsFiles()) {
      expect(readFileSync(file, 'utf8'), file).not.toMatch(writePattern);
    }
  });

  test('the native-bound read-tail contract is intact and authors no SQL in TS', () => {
    expect(Object.keys(tails()).sort()).toEqual([
      'executiveConnectionHoldingBinding',
      'executiveGenerationJobs',
      'executiveReportRevisions',
      'executiveReportShares',
      'executiveReports',
      'executiveTokenActive',
      'executiveTokenByHash',
      'holdingBindings',
      'jobsActiveHoldingBindings',
      'jobsHoldingBindingById',
      'jobsUsageHoldingBindings',
      'mcpDashboardHead',
      'mcpDashboardTail',
      'projectDependencyRowsHead',
      'projectOwnerOrMember',
      'projectOwnerOrMemberColumn',
      'reportByIdCompany',
      'reportByIdVersion',
      'reportLibraryJoin',
      'reportLock',
      'reportRevisionByVersion',
      'reportRevisionsRecent',
      'reportShareByIdVersion',
      'reportShareByRecipient',
      'reportShareForReportAlias',
      'reportShareForUser',
      'reportSharesById',
      'reportSharesByReport',
      'reportSharesSet',
      'reportVersionGuard',
      'runtimeHealth',
    ]);
    expect(tails()).not.toHaveProperty('executiveExternalTokens');
    const shared = src('read-tail-sql.ts');
    expect(shared).toContain('read-tail-sources.json');
    expect(shared).not.toMatch(/SELECT |INSERT |DELETE |UPDATE /);
    expect(readFileSync(resolve(adapterDir, 'read_tail.rs'), 'utf8'))
      .toContain('include_str!("read-tail-sources.json")');
  });

  // Retention audit (deletion trial at c9f2af6d9): moving both carriers out
  // of src made runtime tsc exit 1 with 33 TS2307 errors (32 public +
  // 1 domain metric-sources). Restored byte-identical (sha256 verified).
  // The Rust successor (adapters/executive_reads.rs + public facade) is now
  // exposed over composition HTTP (`executive_reads_ezze_router` mounted
  // beside `executive_reads_router`). The ezze consumers (4) now call the
  // native endpoints directly and the ezze carrier is deleted. W274: module
  // metric-source consumers now import the native client
  // (adapters/executive/native-reads) directly, so no module imports the
  // public metric-sources facade; the adapter facade is deleted and its
  // in-scope consumer repointed in metrics.ts. W261 (0e9305c016) deleted
  // the public facade and repointed the 27 module consumers to the native
  // client. The lead has since removed the dangling public package export;
  // the domain types export stays (asserted below).
  test('retention audit: Rust successor exists; ezze and adapter metric-source facade cut over', () => {
    const root = resolve(srcRoot, '../../../..');
    const walkFiles = (dir: string, exts: string[]) => {
      const found: string[] = [];
      const walk = (d: string) => {
        for (const e of readdirSync(d, { withFileTypes: true })) {
          if (e.name === 'node_modules') continue;
          const p = resolve(d, e.name);
          if (e.isDirectory()) walk(p);
          else if (exts.some(x => e.name.endsWith(x))) found.push(p);
        }
      };
      walk(dir);
      return found;
    };
    const symbols = ['readEzzeMetrics', 'generateEzzeNarrative',
      'readEzzeExampleDocuments', 'metricSourceQuery', 'readMetricSources', 'metricSourceSelection',
      'can_view_ezze_demo', 'read_ezze_metrics', 'generate_ezze_narrative',
      'read_ezze_example_documents', 'metric_source_query', 'read_metric_sources',
      'metric_source_selection', 'EzzeDemo', 'EzzeMetrics'];
    const successor = readFileSync(resolve(srcRoot, 'adapters/executive_reads.rs'), 'utf8');
    for (const s of symbols.filter(s => s.includes('_'))) expect(successor, s).toContain(s);
    expect(readFileSync(resolve(srcRoot, 'public/executive_reads.rs'), 'utf8'))
      .toContain('read_metric_sources');
    const ezzeConsumers = [...walkFiles(resolve(root, 'platform/workplace/src'), ['.ts', '.tsx']),
      ...walkFiles(resolve(root, 'products/apps/ui/src'), ['.ts', '.tsx'])]
      .filter(f => readFileSync(f, 'utf8').includes('public/executive/ezze-demo'));
    expect(ezzeConsumers.length).toBe(0);
    const metricConsumers = walkFiles(resolve(root, 'modules'), ['.ts'])
      .filter(f => readFileSync(f, 'utf8').includes('public/executive/metric-sources'));
    expect(metricConsumers.length).toBe(0);
    const pkg = JSON.parse(readFileSync(
      resolve(root, 'platform/runtime/server/package.json'), 'utf8')) as { exports: Record<string, string> };
    // './domain/executive/metric-sources' types stay (live TS contract).
    // W261 deleted the public facade file and the lead removed the dangling
    // './public/executive/metric-sources' package export; no module consumer
    // imports it (asserted above), so the export stays removed.
    expect(pkg.exports['./domain/executive/metric-sources']).toBeDefined();
    expect(pkg.exports['./public/executive/metric-sources']).toBeUndefined();
    expect(existsSync(resolve(srcRoot, 'public/executive/metric-sources.ts'))).toBe(false);
    expect(existsSync(resolve(adapterDir, 'executive/metric-sources.ts'))).toBe(false);
    expect(pkg.exports['./public/executive/ezze-demo']).toBeUndefined();
  }, 30_000);

  test('retirement:ts-statements records BEFORE=54 strictly lower to 0', () => {
    let total = 0;
    for (const file of tsFiles()) total += selectCount(readFileSync(file, 'utf8'));
    expect(total).toBe(0);
    expect(total).toBeLessThan(54);
  });
});
