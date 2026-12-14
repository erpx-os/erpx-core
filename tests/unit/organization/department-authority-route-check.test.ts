import { describe, expect, it, vi, beforeEach } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

vi.mock('server-only', () => ({}));

const nativeOrgSql = vi.hoisted(() => vi.fn());
vi.mock('../../../modules/organization/server/src/adapters/native-organization-owner-write', () => ({
  nativeOrgSql,
  nativeOrgAll: vi.fn(async () => []),
  nativeOrgOne: vi.fn(async () => null),
}));

import { departmentRouteChecks } from '../../../modules/organization/server/src/adapters/department-authority-reads';
import { routeCheckAssertion } from '@erpx/workflow-server/public/command-assertions';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import type { AuthorityCheck } from '@erpx/organization-server/domain/department-authority';

// Closed ROUTE_CHECK_CONDITIONS in the Workflow Rust planner
// (modules/workflow/server/src/domain/workflow_wave3.rs:73-78), byte
// lengths 88/407/377/81. This producer emits #1 (department-policy version)
// and #2 (staff-engagement version+Company+active); #3 (department-head
// join) and #4 (engagement without Company) are not emitted here.
const POLICY_CHECK = 'EXISTS(SELECT 1 FROM department_flow_versions WHERE id=? AND company_id=? AND version=?)';
const ENGAGEMENT_CHECK = 'EXISTS(SELECT 1 FROM (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) hr_engagements WHERE id=? AND company_id=? AND version=? AND status=\'active\')';

const db = { batch: () => { throw new Error('unexpected batch'); } } as unknown as SqlDatabase;

const policy = (id: string, version: number): AuthorityCheck => ({ kind: 'department-policy', id, companyId: 'company-1', version });
const engagement = (id: string, version: number): AuthorityCheck => ({ kind: 'staff-engagement', id, companyId: 'company-1', version });

describe('organization department-authority route checks (OCW973)', () => {
  beforeEach(() => {
    nativeOrgSql.mockReset();
    nativeOrgSql.mockImplementation(async (_companyId: string, kind: string, values: unknown[]) => ({
      query: kind === 'dept_auth_read_policy_check' ? POLICY_CHECK : ENGAGEMENT_CHECK,
      args: [...values] as (string | number | null)[],
    }));
  });

  it('emits the policy then each engagement, byte-identical to the closed Rust conditions', async () => {
    const checks = await departmentRouteChecks('company-1', [policy('policy-1', 3), engagement('engagement-1', 2), engagement('engagement-2', 5)]);
    expect(checks).toEqual([
      { query: POLICY_CHECK, args: ['policy-1', 'company-1', 3] },
      { query: ENGAGEMENT_CHECK, args: ['engagement-1', 'company-1', 2] },
      { query: ENGAGEMENT_CHECK, args: ['engagement-2', 'company-1', 5] },
    ]);
    expect(POLICY_CHECK).toHaveLength(88);
    expect(ENGAGEMENT_CHECK).toHaveLength(407);
    for (const check of checks)
      expect(check.query.match(/\?/g)).toHaveLength(check.args.length);
    expect(nativeOrgSql.mock.calls).toEqual([
      ['company-1', 'dept_auth_read_policy_check', ['policy-1', 'company-1', 3]],
      ['company-1', 'dept_auth_read_engagement_check', ['engagement-1', 'company-1', 2]],
      ['company-1', 'dept_auth_read_engagement_check', ['engagement-2', 'company-1', 5]],
    ]);
  });

  it('keeps the no-policy and empty shapes byte-identical', async () => {
    expect(await departmentRouteChecks('company-1', [engagement('engagement-1', 2)])).toEqual([
      { query: ENGAGEMENT_CHECK, args: ['engagement-1', 'company-1', 2] },
    ]);
    nativeOrgSql.mockClear();
    expect(await departmentRouteChecks('company-1', [])).toEqual([]);
    expect(nativeOrgSql).not.toHaveBeenCalled();
  });

  it('byte-matches the closed ROUTE_CHECK_CONDITIONS and the Organization owner registry in Rust order', () => {
    const workflow = readFileSync(new URL('../../../modules/workflow/server/src/domain/workflow_wave3.rs', import.meta.url), 'utf8')
      .replaceAll('\\"', '"');
    for (const condition of [POLICY_CHECK, ENGAGEMENT_CHECK])
      expect(workflow).toContain(condition);
    expect(workflow).toContain('WF_NATIVE_ROUTE_CHECK_ASSERTION');
    expect(workflow).toContain('ROUTE_CHECK_CONDITIONS');
    // Closed-set order is policy (#1) before engagement-by-Company (#2).
    expect(workflow.indexOf(POLICY_CHECK)).toBeLessThan(workflow.indexOf(ENGAGEMENT_CHECK));
    const organization = readFileSync(new URL('../../../modules/organization/server/src/adapters/organization_owner_write.rs', import.meta.url), 'utf8')
      .replaceAll('\\"', '"');
    for (const condition of [POLICY_CHECK, ENGAGEMENT_CHECK])
      expect(organization).toContain(condition);
    expect(organization).toContain('DEPT_AUTH_READ_POLICY_CHECK');
    expect(organization).toContain('DEPT_AUTH_READ_ENGAGEMENT_CHECK');
  });

  it('stages emitted checks through the typed workflow routeCheckAssertion descriptor', async () => {
    const checks = await departmentRouteChecks('company-1', [policy('policy-1', 3), engagement('engagement-1', 2)]);
    checks.forEach((check, index) => {
      const stmt = routeCheckAssertion(db, 'key-1', `route-snapshot-${index}`, check) as unknown as { kind: string; values: unknown[] };
      expect(stmt.kind).toBe('wf_native_route_check_assertion');
      expect(stmt.values).toEqual(['key-1', `route-snapshot-${index}`, ...check.args, check.query]);
    });
  });

  it('wires nativeRoute to the named producer with one rendering per condition', () => {
    const src = readFileSync(new URL('../../../modules/organization/server/src/adapters/department-authority-reads.ts', import.meta.url), 'utf8');
    expect(src).toContain('await departmentRouteChecks(companyId,checks)');
    expect(src).toContain("c.kind==='department-policy'?'dept_auth_read_policy_check':'dept_auth_read_engagement_check'");
    expect(src).toContain('[c.id,c.companyId,c.version]');
    expect(src.match(/dept_auth_read_policy_check/g)).toHaveLength(1);
    expect(src.match(/dept_auth_read_engagement_check/g)).toHaveLength(1);
    // Conditions stay rendered by the Rust owner registry, never inlined.
    expect(src).not.toContain(POLICY_CHECK);
    expect(src).not.toContain(ENGAGEMENT_CHECK);
    expect(src).toContain('routeCheckAssertion');
    expect(src).toContain('wf_native_route_check_assertion');
  });
});

describe('authority flow preview route-gone (native-owned)', () => {
  const repoFile = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
  const read = (p: string) => readFileSync(repoFile(p), 'utf8');
  const checkedIn = loadNativeApiPaths(repoFile('scripts/local/native-api-paths.json'));
  const environment = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(checkedIn, holdingHosts).paths };

  it('deletes the TS handler, the sole app consumer, and the package export', () => {
    for (const file of [
      'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/authority/flows/preview/route.ts',
      'apps/admin/src/app/api/v1/holdings/[holdingSlug]/authority/flows/preview/route.ts',
    ]) expect(existsSync(repoFile(file)), file).toBe(false);
    const pkg = JSON.parse(read('products/admin/ui/package.json')) as { exports?: Record<string, string> };
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/authority/flows/preview/route']).toBeUndefined();
  });

  it('pins POST authority/flows/preview on every public holding host and no other method', () => {
    expect(checkedIn.holdingPaths).toContainEqual({ method: 'POST', path: 'authority/flows/preview' });
    for (const { hostname, holdingSlug } of holdingHosts) {
      const path = `/api/v1/holdings/${holdingSlug}/authority/flows/preview`;
      expect(nativeApiPath(environment, path, hostname, 'POST'), `${hostname} POST ${path}`).toBe(true);
      expect(nativeApiPath(environment, path, hostname, 'GET'), `${hostname} GET ${path}`).toBe(false);
      expect(nativeApiPath(environment, path, 'unregistered.example.test', 'POST')).toBe(false);
    }
    const [first, second] = holdingHosts;
    if (!first || !second) throw new Error('two holding hosts required');
    expect(nativeApiPath(environment, `/api/v1/holdings/${first.holdingSlug}/authority/flows/preview`, second.hostname, 'POST')).toBe(false);
  });

  it('keeps the exact native POST route, mount, and data-envelope projection', () => {
    const composition = read('platform/composition/src/private_development_api.rs');
    expect(composition).toContain('"/api/v1/holdings/{holding_slug}/authority/flows/preview"');
    expect(composition).toContain('post(authority_flow_preview)');
    expect(composition).toContain('authority_flow_preview_router(');
    const owner = read('modules/organization/server/src/adapters/authority_flow_preview.rs');
    for (const key of ['"steps"', '"blockers"', '"simulations"', '"previousVersion"', '"newVersion"', '"previousSteps"', '"effect"'])
      expect(owner, key).toContain(key);
  });
});
