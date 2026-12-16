import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

/**
 * Technology overview (GET default) branch-gone pin (overview stage).
 * GET technology is native-owned: exact axum literal in
 * technology_http.rs (technology_http_router), fact loaders +
 * assemble_overview in composition identity_access.rs over the
 * people-payroll owner read plans, PDA mount unchanged (same router),
 * gateway pin in native-api-paths.json, register routes[75] stays
 * present (the TS catch-all still serves provisioning/fields/evidence
 * and the position-gpo translator arm). Precedent shape:
 * technology-organization-route-retirement.test.ts.
 */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const ROUTE =
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route.ts';
const APP_REEXPORT =
  'apps/admin/src/app/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route.ts';
const HTTP = 'modules/identity-access/server/src/adapters/technology_http.rs';
const COMPOSITION = 'platform/composition/src/identity_access.rs';
const PDA = 'platform/composition/src/private_development_api.rs';
const GATEWAY = 'scripts/local/native-api-paths.json';
const REGISTER = 'docs/status/next-api-route-retirement.json';

describe('technology overview: TS default branch gone, catch-all stays', () => {
  it('keeps the route files but drops the technologyData default arm', () => {
    expect(existsSync(resolve(root, ROUTE)), ROUTE).toBe(true);
    expect(existsSync(resolve(root, APP_REEXPORT)), APP_REEXPORT).toBe(true);
    expect(read(APP_REEXPORT)).toContain(
      '@erpx/product-admin-ui/routes/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route',
    );
    const route = read(ROUTE);
    expect(route).not.toContain('technologyData(');
    // Retained families untouched by the overview flip:
    for (const retained of [
      'bindProvisioningEvidence(',
      'directoryOperationsApi(',
      'nativePositionGpoOverview(',
      'nativePositionGpoCommand(',
      'previewProvisioning(',
      'applyProvisioning(',
      'retryProvisioning(',
    ]) {
      expect(route, retained).toContain(retained);
    }
    // Unpinned direct-Next GETs fail loud instead of returning overview data.
    expect(route).toContain('throw new ApiError(404, "NOT_FOUND", "Technology operation not found.")');
  });
});

describe('technology overview: Rust literals and composition arm are native-owned', () => {
  it('serves the exact GET technology literal from technology_http_router', () => {
    const http = read(HTTP);
    expect(http).toContain('pub fn technology_http_router(');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/technology", get(overview)');
    expect(http).toContain('TechnologyHttpCommand::Overview');
  });

  it('loads both owner facts and assembles the overview in composition', () => {
    const ia = read(COMPOSITION);
    expect(ia).toContain('assemble_overview');
    expect(ia).toContain('people_payroll_rd_tech_applications');
    expect(ia).toContain('people_payroll_rd_tech_operations');
    expect(ia).toContain('read_statement');
    expect(ia).toContain('COMPANY_SCOPE_REQUIRED');
    expect(ia).toContain('Choose an authorized company scope for this operation.');
    expect(ia).toContain('workspace.department_id.is_some()');
    expect(ia).not.toContain('Fail closed this pin: Overview');
    const pda = read(PDA);
    expect(pda).toContain('technology_http::technology_http_router(');
  });
});

describe('technology overview: gateway pin is exactly one bare GET', () => {
  it('pins GET technology on every holding host', () => {
    const cfg = loadNativeApiPaths(resolve(root, GATEWAY));
    const overview = (cfg.holdingPaths ?? []).filter(
      (entry) => entry.path === 'technology',
    );
    expect(overview).toEqual([{ method: 'GET', path: 'technology' }]);
    const technology = (cfg.holdingPaths ?? []).filter(
      (entry) => entry.path === 'technology' || entry.path.startsWith('technology/'),
    );
    expect(technology).toHaveLength(24);
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/technology`;
      expect(nativeApiPath(env, base, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, base, hostname, 'POST')).toBe(false);
      expect(nativeApiPath(env, `${base}/organization`, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/provisioning/preview`, hostname, 'POST')).toBe(false);
      expect(nativeApiPath(env, base, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });
});

describe('technology overview: register entry [75] still present', () => {
  it('records routes[75] present with 14 rust / 24 gateway / 4 blockers', () => {
    const register = JSON.parse(read(REGISTER)) as {
      routes: Array<Record<string, unknown>>;
    };
    const route = register.routes.find(
      (entry) => entry['path'] === '/api/v1/holdings/{holdingSlug}/technology/{...path}',
    );
    expect(route).toBeDefined();
    expect(route!['status']).toBe('present');
    expect(route!['deleteReady']).toBe(false);
    expect(route!['catchAll']).toBe(true);
    const rust = route!['rust'] as Array<Record<string, unknown>>;
    expect(rust).toHaveLength(14);
    expect(rust[13]).toEqual({
      path: '/api/v1/holdings/{holding_slug}/technology',
      methods: ['GET'],
      executesSql: true,
      planOnly: false,
    });
    const gateway = route!['gatewayEntries'] as string[];
    expect(gateway).toHaveLength(24);
    expect(gateway[23]).toBe(
      'acme.jesadakorn.com|GET|/api/v1/holdings/{holdingSlug}/technology',
    );
    const blockers = route!['blockers'] as string[];
    expect(blockers).toHaveLength(4);
    expect(blockers[0]).toBe(
      'Catch-all still serves TS provisioning preview/apply/retry, directory/fields preview/sync and provisioning evidence paths',
    );
    expect(blockers[2]).toBe(
      'Provisioning/fields Rust ingress is fail-closed in composition; owner executors not implemented',
    );
  });
});
