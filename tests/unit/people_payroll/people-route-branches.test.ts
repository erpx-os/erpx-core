import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

// Branch pin for /api/v1/holdings/{slug}/people/[...path] (workplace catch-all)
// Only branches proven
// native-mounted (composition) + gated (private_development_api.rs arm per
// subpath) were deleted from TS; the route files remain because every other
// branch is TS-only, hybrid, or ungated (pinned below). Lead next actions:
// add the seven catalogue entries exercised synthetically here to
// scripts/local/native-api-paths.json (gateway catalogue is lead-owned), and
// register this suite in tests/catalogue/suite-manifest.json.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const route =
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts';
const gateway = 'platform/composition/src/private_development_api.rs';
const summaryHttp = 'modules/people-payroll/server/src/adapters/payroll_summary_http.rs';
const runHttp = 'modules/people-payroll/server/src/adapters/payroll_run_http.rs';

const deletedBranches = [
  'ownedPeoplePayrollSummary',
  'ownedPeoplePayrollRuns',
  'ownedPeoplePayrollRun',
  'payrollRunSchema',
  'payrollCancelSchema',
  'runs/${p[2]}/calculate',
  'runs/${p[2]}/cancel',
  'runs/${p[2]}/post',
  // N264 M0: payroll approval native (gateway pin); TS arm+import deleted.
  'approvePayrollRun',
  // N135: organization default-pay + spending-template saves, proven by
  // exact Rust routes + composition mounts + gateway catalogue entries.
  'savePositionPayDefault(',
  'saveSpendingTemplate(',
  'positionPayInput',
  'spendingTemplateSchema',
  'getPerson',
  'payrollReadiness',
  'getPayrollOtherLiabilities',
  'nativeOrganizationAcceptance',
];

// Browser paths whose TS branches were deleted; each must be served by the
// exact native route once the lead adds the matching catalogue entry.
const nativePaths = [
  ['GET', '/api/v1/holdings/{slug}/people/payroll/summary'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/runs'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/calculate'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/cancel'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/post'],
  ['POST', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/approve'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/spending-template'],
  ['POST', '/api/v1/holdings/{slug}/people/organization/positions/{positionId}/default-pay'],
  ['GET', '/api/v1/holdings/{slug}/people/{personId}'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/readiness'],
  ['GET', '/api/v1/holdings/{slug}/people/payroll/runs/{runId}/other-liabilities'],
  ['GET', '/api/v1/holdings/{slug}/people/organization/acceptance'],
] as const;

describe('people catch-all retired payroll branches are native transport', () => {
  it('removes the eight proven-native payroll branches and their dead imports', () => {
    const source = read(route);
    for (const marker of deletedBranches) expect(source, marker).not.toContain(marker);
  });

  it('serves the deleted reads and commands from exact native axum routes', () => {
    const summary = read(summaryHttp);
    expect(summary).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/summary"');
    expect(summary).toContain('get(read_summary)');
    expect(summary).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs"');
    expect(summary).toContain('get(read_runs)');
    const run = read(runHttp);
    expect(run).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}"');
    expect(run).toContain('get(detail_run)');
    expect(run).toContain('post(create_run)');
    expect(run).toContain('post(calculate_run)');
    expect(run).toContain('post(cancel_run)');
    expect(run).toContain('post(post_run)');
    expect(run).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/approve"');
    expect(run).toContain('post(approve_run)');
    const spending = read('modules/organization/server/src/adapters/native_spending_template/http.rs');
    expect(spending).toContain('"/api/v1/holdings/{holding_slug}/people/organization/spending-template"');
    expect(spending).toContain('post(save)');
    const defaultPay = read('modules/organization/server/src/adapters/native_default_pay/http.rs');
    expect(defaultPay).toContain('"/api/v1/holdings/{holding_slug}/people/organization/positions/{position_id}/default-pay"');
    expect(defaultPay).toContain('post(save)');
  });

  it('mounts both native payroll routers and gates people/payroll to Holding audiences', () => {
    const gate = read(gateway);
    expect(gate).toContain('payroll_summary_http::people_payroll_router(');
    expect(gate).toContain('people_payroll_targets');
    expect(gate).toContain('payroll_run_http::people_payroll_command_router(');
    expect(gate).toContain('people_payroll_command_targets');
    expect(gate).toContain('"people", "payroll", ..');
    expect(gate).toContain('state.policy.audience(host).is_some()');
    expect(gate).toContain('native_spending_template::router_for_holdings(');
    expect(gate).toContain('native_default_pay::router_for_holdings(');
  });

  it('keeps the catch-all and access route files for the branches that remain TS-owned', () => {
    const files = [
      route,
      'apps/people/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
      'apps/learn/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
      'apps/projects/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
    ];
    for (const file of files) expect(existsSync(resolve(root, file)), file).toBe(true);
    const source = read(route);
    // Retained TS-only or ungated branches must stay reachable in the catch-all:
    // posting prerequisites, directory operations, lifecycle, hybrid
    // organization workspace merge, workforce directory proxy (no private arm
    // for people/directory), and the pay-groups schedule proxy (no private arm
    // for people/pay-groups; native route lives under people/payroll/groups).
    for (const marker of [
      'posting-prerequisites',
      'directory-operations',
      'final-pay-cancellation',
      'nativeOrganizationWorkspace',
      'createNativeWorkforceClient',
      'groups/${p[1]}/schedule',
    ]) {
      expect(source, marker).toContain(marker);
    }
  });

  it('planned gateway entries match every registered Holding without a rewrite', () => {
    const gatewayEnv = {
      NODE_ENV: 'test' as const,
      ERPX_DEV_NATIVE_PATHS: holdingHosts
        .flatMap(({ hostname, holdingSlug }) =>
          nativePaths.map(
            ([method, template]) =>
              `${hostname}|${method}|${template.replace('{slug}', holdingSlug)}`,
          ),
        )
        .join(','),
      ERPX_DEV_NATIVE_REWRITES: '',
    };
    for (const { hostname, holdingSlug } of holdingHosts) {
      for (const [method, template] of nativePaths) {
        const path = template
          .replace('{slug}', holdingSlug)
          .replace('{runId}', 'run-1')
          .replace('{positionId}', 'pos-1').replace('{personId}', 'person-1');
        expect(nativeApiPath(gatewayEnv, path, hostname, method), `${method} ${path}`).toBe(true);
        // The runs collection serves both GET (list) and POST (create); every
        // other retired path is single-method.
        if (!path.endsWith('/people/payroll/runs')) {
          const wrongMethod = method === 'GET' ? 'POST' : 'GET';
          expect(nativeApiPath(gatewayEnv, path, hostname, wrongMethod), `${wrongMethod} ${path}`).toBe(false);
        }
      }
      const summaryPath = `/api/v1/holdings/${holdingSlug}/people/payroll/summary`;
      expect(nativeApiPath(gatewayEnv, summaryPath, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });

  it('serves the Packet A pin-only GETs from exact native axum routes', () => {
    const deferred = read('modules/people-payroll/server/src/adapters/native_r3_payroll_deferred/http.rs');
    expect(deferred).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/readiness"');
    expect(deferred).toContain('get(readiness)');
    expect(deferred).toContain('"/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/other-liabilities"');
    expect(deferred).toContain('get(other_liabilities_route)');
    expect(deferred).toContain('"/api/v1/holdings/{holding_slug}/people/{id}"');
    expect(deferred).toContain('get(person)');
    const acceptance = read('modules/organization/server/src/adapters/native_acceptance_read/http.rs');
    expect(acceptance).toContain('"/api/v1/holdings/{holding_slug}/people/organization/acceptance"');
    const pda = read(gateway);
    expect(pda).toContain('native_r3_payroll_deferred::router(');
    expect(pda).toContain('crate::native_lane_mounts::mount(router, config, pools)?');
  });
});
