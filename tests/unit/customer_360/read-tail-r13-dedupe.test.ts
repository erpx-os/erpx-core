import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/customer-360/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Customer 360 read-tail scoped-projection retirement', () => {
  it('retires the TS scoped-projection head and its scope CTE rendering; Rust kinds own the SQL', () => {
    const reads = src('customer-read-sources.ts');
    expect(reads).not.toContain('scopedProjection');
    expect(reads).not.toContain('companyScopeSource');
    expect(reads).not.toContain('finalRootOwnerProjectionSources');
    expect(reads).toContain('export function timelineScope(');
    expect(reads).toContain('...legal.values');

    // The TS timeline transport is deleted; the retained bridge imports only
    // the scope binds for the live metric planner. Events-page kinds are
    // retired family-2 (native timeline port executes owner-side).
    expect(existsSync(resolve(srcRoot, 'adapters/timeline.ts'))).toBe(false);
    const bridge = src('native-customer-360-read.ts');
    expect(bridge).not.toContain('scopedProjection');
    expect(bridge).not.toContain('const eventSelect=');
    expect(bridge).not.toContain('const eventRow=');
    expect(bridge).not.toContain('customerTimelineEvents');
    expect(bridge).toContain("import { timelinePurchasedSupport, timelineScope, timelineSupportVisible } from './customer-read-sources';");
    expect(bridge).not.toContain('export const RD_TIMELINE_EVENTS'); // retired export; Rust owns the kind family
    expect(src('native_360_read_sql.rs')).not.toContain('pub const RD_TIMELINE_EVENTS_32'); // family-2 retired
    expect(src('native_360_read_sql.rs')).toContain('"c360_rd_timeline_events_32"'); // tombstone pin
  });

  it('r3-r12 helpers, locks, native reads and cross-owner pins stay untouched', () => {
    const reads = src('customer-read-sources.ts');
    expect(reads).not.toContain('customerVisiblePredicate('); // retired: Rust-owned visibility kinds
    expect(reads).not.toContain('export const companyScopeSource ='); // r18: native read plan
    const obligations = src('package-obligations.ts');
    expect(obligations).toContain("nativeC360ReadStatement('c360_rd_portal_package_obligations',[input.companyId])"); // r20: whole fact UNION is native
    expect(obligations).not.toContain('RD_PORTAL_PACKAGE_OBLIGATIONS');
    expect(obligations).toContain('nativeC360LockStatement(LK_PORTAL_ACTIONS_SOURCE,[])'); // r20: lock kind
    expect(obligations).toContain('assertPortalAuthorityPackageObligationSources');
    expect(obligations).not.toContain('const supportConclusionExists=');
    expect(obligations).not.toContain('LOCK TABLE customer_portal_actions');
    expect(obligations).not.toContain('${actionHead.sql}');
    expect(obligations).not.toContain('${ackHead.sql}');
    // The TS portal transport is deleted; its action reads execute in the
    // native portal port (portal.rs). The by-key plan kind is retired
    // family-2 (zero production executors); only a tombstone remains.
    expect(existsSync(resolve(srcRoot, 'adapters/portal.ts'))).toBe(false);
    const rustPortal = src('native_360_read_sql.rs');
    expect(rustPortal).not.toContain('const SQL_PORTAL_ACTION_BY_KEY'); // family-2 retired
    expect(rustPortal).toContain('"c360_rd_portal_action_by_key"'); // tombstone pin
    expect(src('native-customer-360-read.ts')).toContain('export function nativeC360ReadStatement(');
    const native: string[] = [];
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.rs')) native.push(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(native.some((source) => source.includes('scopedProjection'))).toBe(false);
  });

  it('family-2 obligation audit: whole fact UNION is one native Rust kind, zero TS UNION heads', () => {
    const tsFiles: string[] = [];
    const walkTs = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walkTs(path);
        else if (entry.name.endsWith('.ts')) tsFiles.push(readFileSync(path, 'utf8'));
      }
    };
    walkTs(srcRoot);
    const all = tsFiles.join('\n');
    expect(all.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(all.match(/UNION/g) ?? []).toHaveLength(0);
    expect(all).not.toContain('@source');
    expect(all).not.toContain('actionHead');
    expect(all).not.toContain('ackHead');
    expect(all).not.toContain('supportConclusionExists');

    const obligations = src('package-obligations.ts');
    expect(obligations.match(/nativeC360ReadStatement\('c360_rd_portal_package_obligations',\[input\.companyId\]\)/g) ?? []).toHaveLength(1);
    expect(obligations.match(/nativeC360LockStatement\(LK_PORTAL_ACTIONS_SOURCE,\[\]\)/g) ?? []).toHaveLength(1);
    expect(obligations).toContain('assertPortalAuthorityPackageObligationSources'); // cross-owner pin retained
    expect(obligations).not.toContain('LOCK TABLE');

    const rust = src('native_360_read_sql.rs');
    const segStart = rust.indexOf('const SQL_PORTAL_PACKAGE_OBLIGATIONS');
    const seg = rust.slice(segStart, rust.indexOf('"#;', segStart));
    expect(seg.match(/UNION ALL/g) ?? []).toHaveLength(3);
    expect(seg).toContain("SELECT 'action' kind");
    expect(seg).toContain("SELECT 'acknowledgement'");
    expect(seg.endsWith('ORDER BY kind,id'));
    expect(seg.match(/\?/g) ?? []).toHaveLength(1);

    const handler = src('package_obligations.rs');
    expect(handler).toContain('plan_for(RD_PORTAL_PACKAGE_OBLIGATIONS, 1)');
  });

  it('family-4 portal-release audit: TRUE/FALSE/ENG probe kinds deleted from Rust registry', () => {
    const rust = src('native_360_read_sql.rs');
    expect(rust).not.toContain('RD_PORTAL_RELEASE_TRUE');
    expect(rust).not.toContain('RD_PORTAL_RELEASE_FALSE');
    expect(rust).not.toContain('SQL_PORTAL_RELEASE_TRUE');
    expect(rust).not.toContain('SQL_PORTAL_RELEASE_FALSE');
    // Family-4: the ENG dynamic planner (const, template, scheduled-fragment
    // validators, plan_portal_release_eng, release_version) is deleted; it had
    // zero callers (TS bridge excluded it since family-1; no Rust/composition
    // caller planned it). The release decision executes under customer-authority.
    expect(rust).not.toContain('RD_PORTAL_RELEASE_ENG');
    expect(rust).not.toContain('SQL_PORTAL_RELEASE_ENG_TEMPLATE');
    expect(rust).not.toContain('plan_portal_release_eng');
    expect(rust).not.toContain('validate_portal_eng_scheduled');
    // Fail-closed tombstones stay pinned in the Rust registry tests.
    expect(rust).toContain('assert!(plan_for("c360_rd_portal_release_true", 1).is_err());');
    expect(rust).toContain('assert!(plan_for("c360_rd_portal_release_false", 1).is_err());');
    expect(rust).toContain('assert!(plan_for("c360_rd_portal_release_eng", 2).is_err());');
    expect(rust).toContain('assert!(plan_timeline_metric("c360_rd_portal_release_eng", &[]).is_none());');

    const pub = readFileSync(resolve(srcRoot, 'public/native_360_read.rs'), 'utf8');
    expect(pub).not.toContain('RD_PORTAL_RELEASE_TRUE');
    expect(pub).not.toContain('RD_PORTAL_RELEASE_FALSE');
    expect(pub).not.toContain('RD_PORTAL_RELEASE_ENG');
    expect(pub).not.toContain('plan_portal_release_eng');

    const http = src('native_360_read_http.rs');
    expect(http).not.toContain('plan_portal_release_eng');
    expect(http).not.toContain('RD_PORTAL_RELEASE_ENG');
    expect(http).toContain('body("c360_rd_portal_release_eng"'); // HTTP tombstone pin

    const bridge = src('native-customer-360-read.ts');
    expect(bridge).not.toContain('c360_rd_portal_release_true');
    expect(bridge).not.toContain('c360_rd_portal_release_false');
    expect(bridge).not.toContain('c360_rd_portal_release_eng');
  });

  it('family-2 dead plan kinds deleted: timeline trio + portal-action registrations gone, tombstones pinned', () => {
    const rust = src('native_360_read_sql.rs');
    for (const gone of [
      'pub const RD_PORTAL_ACTION_BY_KEY',
      'pub const RD_PORTAL_ACTION_BY_BINDING',
      'pub const RD_TIMELINE_DIRECTORY_1',
      'pub const RD_TIMELINE_VISIBLE_CUSTOMER_1',
      'pub const RD_TIMELINE_EVENTS_1',
      'pub const RD_TIMELINE_EVENTS_32',
      'const SQL_PORTAL_ACTION_BY_KEY',
      'const SQL_PORTAL_ACTION_BY_BINDING',
      'const SQL_TIMELINE_DIRECTORY_1',
      'const SQL_TIMELINE_VISIBLE_CUSTOMER_1',
      'const SQL_TIMELINE_EVENTS_32',
    ]) expect(rust).not.toContain(gone);
    // Fail-closed tombstones stay pinned in the Rust registry tests.
    expect(rust).toContain('"c360_rd_portal_action_by_key"');
    expect(rust).toContain('"c360_rd_portal_action_by_binding"');
    expect(rust).toContain('"c360_rd_timeline_directory_1"');
    expect(rust).toContain('"c360_rd_timeline_events_32"');
    // Live kinds retained: obligations UNION, metric planners, source lock.
    expect(rust).toContain('pub const RD_PORTAL_PACKAGE_OBLIGATIONS');
    expect(rust).toContain('pub const RD_TIMELINE_METRIC_MONTH');
    expect(rust).toContain('pub const LK_PORTAL_ACTIONS_SOURCE');

    const pub = readFileSync(resolve(srcRoot, 'public/native_360_read.rs'), 'utf8');
    expect(pub).not.toContain('RD_PORTAL_ACTION');
    expect(pub).not.toContain('RD_TIMELINE_DIRECTORY');
    expect(pub).not.toContain('RD_TIMELINE_EVENTS');
    expect(pub).toContain('RD_PORTAL_PACKAGE_OBLIGATIONS');

    const http = src('native_360_read_http.rs');
    expect(http).not.toContain('RD_TIMELINE_EVENTS_32');
    expect(http).toContain('body("c360_rd_timeline_events_32"'); // HTTP tombstone pin

    const bridge = src('native-customer-360-read.ts');
    expect(bridge).not.toContain('c360_rd_timeline_directory');
    expect(bridge).not.toContain('c360_rd_timeline_visible_customer');
    expect(bridge).not.toContain('c360_rd_timeline_events');
    expect(bridge).not.toContain('c360_rd_portal_action');
    expect(bridge).not.toContain('rdSeq(');
    expect(bridge).toContain("const RD_PORTAL_PACKAGE_OBLIGATIONS = 'c360_rd_portal_package_obligations';");
  });

  it('retirement:ts-statements is 0 (was BEFORE=7, expected 4, now 0)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(7);
  });
});
