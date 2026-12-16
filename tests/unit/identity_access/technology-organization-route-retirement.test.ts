import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

/**
 * Technology organization branch-gone pin (organization alias stage).
 * GET technology/organization is native-owned: exact axum literal in
 * access_http.rs (organization_access_router), alias fence in composition
 * organization_access.rs, PDA mount unchanged (same router/targets),
 * gateway pin in native-api-paths.json, register routes[75] stays
 * present (the TS catch-all still serves provisioning/fields/evidence).
 * Precedent shape: technology-gpo-rules-route-retirement.test.ts.
 */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const ROUTE =
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route.ts';
const APP_REEXPORT =
  'apps/admin/src/app/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route.ts';
const HTTP = 'modules/organization/server/src/adapters/access_http.rs';
const COMPOSITION = 'platform/composition/src/organization_access.rs';
const PDA = 'platform/composition/src/private_development_api.rs';
const GATEWAY = 'scripts/local/native-api-paths.json';
const REGISTER = 'docs/status/next-api-route-retirement.json';

describe('technology organization: TS branch gone, catch-all stays', () => {
  it('keeps the route files but drops the organization branch and import', () => {
    expect(existsSync(resolve(root, ROUTE)), ROUTE).toBe(true);
    expect(existsSync(resolve(root, APP_REEXPORT)), APP_REEXPORT).toBe(true);
    expect(read(APP_REEXPORT)).toContain(
      '@erpx/product-admin-ui/routes/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route',
    );
    const route = read(ROUTE);
    expect(route).not.toContain('readAdminOrganization(');
    expect(route).not.toContain('native-admin-organization');
    // Retained families untouched by the organization flip:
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
  });
});

describe('technology organization: Rust alias literals are native-owned', () => {
  it('serves the alias and people/access literals from organization_access_router', () => {
    const http = read(HTTP);
    expect(http).toContain('pub fn organization_access_router(');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/people/access"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/technology/organization"');
    expect(http).toContain('get(read_handler)');
    expect(http).toContain('get(technology_read_handler)');
    expect(http).toContain('technology_organization: bool');
  });

  it('keeps the alias fence in composition with the retained TS codes', () => {
    const ia = read(COMPOSITION);
    expect(ia).toContain('WorkPermissionRequirement::AnyOf');
    expect(ia).toContain('"iam.read"');
    expect(ia).toContain('"organization.manage"');
    expect(ia).toContain('technology_organization');
    expect(ia).toContain('NATIVE_ORGANIZATION_UNAVAILABLE');
    expect(ia).toContain('The organization workspace is unavailable.');
    expect(ia).toContain('Your selected role cannot view organization and access.');
    const pda = read(PDA);
    expect(pda).toContain('organization_access::organization_access_router(');
  });
});

describe('technology organization: gateway pin is exactly one GET', () => {
  it('pins GET technology/organization on every holding host', () => {
    const cfg = loadNativeApiPaths(resolve(root, GATEWAY));
    const org = (cfg.holdingPaths ?? []).filter(
      (entry) => entry.path === 'technology/organization',
    );
    expect(org).toEqual([{ method: 'GET', path: 'technology/organization' }]);
    const technology = (cfg.holdingPaths ?? []).filter((entry) =>
      entry.path.startsWith('technology/'),
    );
    expect(technology).toHaveLength(23);
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/technology/organization`;
      expect(nativeApiPath(env, base, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, base, hostname, 'POST')).toBe(false);
      expect(nativeApiPath(env, base, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });
});

describe('technology organization: register entry [75] still present', () => {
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
    expect(rust[12]).toEqual({
      path: '/api/v1/holdings/{holding_slug}/technology/organization',
      methods: ['GET'],
      executesSql: true,
      planOnly: false,
    });
    expect(rust[13]).toEqual({
      path: '/api/v1/holdings/{holding_slug}/technology',
      methods: ['GET'],
      executesSql: true,
      planOnly: false,
    });
    const gateway = route!['gatewayEntries'] as string[];
    expect(gateway).toHaveLength(24);
    expect(gateway[22]).toBe(
      'acme.jesadakorn.com|GET|/api/v1/holdings/{holdingSlug}/technology/organization',
    );
    expect(gateway[23]).toBe(
      'acme.jesadakorn.com|GET|/api/v1/holdings/{holdingSlug}/technology',
    );
    const blockers = route!['blockers'] as string[];
    expect(blockers).toHaveLength(4);
    expect(blockers[3]).toBe(
      'Provisioning evidence router unmounted in composition; files-prepare port unwired',
    );
  });
});

