import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

/**
 * Technology gpo-rules branch-gone pin (gpo-only flip stage).
 * The seven gpo-rules routes are native-owned: exact axum literals in
 * position_gpo_http.rs (position_gpo_http_router), backend commands on the
 * existing PositionGpoHttpBackend trait, PDA mount unchanged (no boundary
 * arm), gateway pins in native-api-paths.json, register routes[75] stays
 * present (the TS catch-all still serves organization/provisioning/fields).
 * Precedent shape: native-technology-directory-route.test.ts (sibling in the
 * same suite, commit-3 partial catch-all pin for routes[75]).
 * Landed together with: Rust alias paste, TS branch deletion
 * (route.ts gpo arms + native-position-gpo.ts :333-476 + barrel 7 names),
 * and the A-dual validator fix (W-VALIDATOR).
 */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const ROUTE =
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route.ts';
const APP_REEXPORT =
  'apps/admin/src/app/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route.ts';
const GPOHTTP = 'modules/identity-access/server/src/adapters/position_gpo_http.rs';
const TRANSLATOR = 'modules/identity-access/server/src/adapters/native-position-gpo.ts';
const BARREL = 'modules/identity-access/server/src/public/native-position-gpo.ts';
const PDA = 'platform/composition/src/private_development_api.rs';
const GATEWAY = 'scripts/local/native-api-paths.json';
const REGISTER = 'docs/status/next-api-route-retirement.json';

const GPO_POSTS = ['preview', 'publish', 'remove-preview', 'remove', 'not-required', 'retry-config'];
const GPO_FNS = [
  'nativeGpoRulesOverview',
  'nativePreviewGpoRule',
  'nativePublishGpoRule',
  'nativePreviewRemoveGpoRule',
  'nativeRemoveGpoRule',
  'nativeRetryGpoRuleConfig',
  'nativeMarkPositionGpoNotRequired',
];

describe('technology gpo-rules: TS branch gone, catch-all stays', () => {
  it('keeps the route files but drops every gpo-rules branch and translator', () => {
    expect(existsSync(resolve(root, ROUTE)), ROUTE).toBe(true);
    expect(existsSync(resolve(root, APP_REEXPORT)), APP_REEXPORT).toBe(true);
    expect(read(APP_REEXPORT)).toContain(
      '@erpx/product-admin-ui/routes/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route',
    );
    const route = read(ROUTE);
    expect(route).not.toContain('gpo-rules');
    for (const fn of GPO_FNS) expect(route, fn).not.toContain(fn);
    // Retained families untouched by the gpo flip:
    for (const retained of [
      'technologyData(',
      'bindProvisioningEvidence(',
      'directoryOperationsApi(',
      'readAdminOrganization(',
      'nativePositionGpoOverview(',
      'nativePositionGpoCommand(',
      'previewProvisioning(',
      'applyProvisioning(',
      'retryProvisioning(',
    ]) {
      expect(route, retained).toContain(retained);
    }
    const translator = read(TRANSLATOR);
    for (const fn of GPO_FNS) expect(translator, fn).not.toContain(fn);
    for (const helper of [
      'function projectPreview',
      'function rulePositionById',
      'function nativeRuleInput',
      'function nativePreview',
      'function removalInput',
      'function rulePosition',
    ]) {
      expect(translator, helper).not.toContain(helper);
    }
    expect(translator).toContain('export async function nativePositionGpoCommand');
    const barrel = read(BARREL);
    for (const fn of GPO_FNS) expect(barrel, fn).not.toContain(fn);
    expect(barrel).toContain('nativePositionGpoCommand');
  });
});

describe('technology gpo-rules: Rust alias literals are native-owned', () => {
  it('serves the 7 literals from position_gpo_http_router', () => {
    const gpo = read(GPOHTTP);
    expect(gpo).toContain('pub fn position_gpo_http_router(');
    expect(gpo).toContain('"/api/v1/holdings/{holding_slug}/technology/gpo-rules"');
    expect(gpo).toContain('get(gpo_rules_overview)');
    for (const op of GPO_POSTS) {
      expect(gpo).toContain(
        `"/api/v1/holdings/{holding_slug}/technology/gpo-rules/${op}"`,
      );
    }
    expect(gpo).toContain('post(gpo_rules_preview)');
    expect(gpo).toContain('post(gpo_rules_publish)');
    expect(gpo).toContain('post(gpo_rules_remove_preview)');
    expect(gpo).toContain('post(gpo_rules_remove)');
    expect(gpo).toContain('post(gpo_rules_not_required)');
    expect(gpo).toContain('post(gpo_rules_retry_config)');
  });

  it('keeps the PDA mount and needs no boundary arm', () => {
    const pda = read(PDA);
    expect(pda).toContain('position_gpo_http::position_gpo_http_router(');
    expect(pda).toContain('PRIVATE_API_POSITION_GPO_CONFIGURATION_INVALID');
    expect(pda).not.toContain('technology/gpo-rules');
  });
});

describe('technology gpo-rules: gateway pins unchanged', () => {
  it('pins exactly the 7 gpo-rules routes on every holding host', () => {
    const cfg = loadNativeApiPaths(resolve(root, GATEWAY));
    const gpo = (cfg.holdingPaths ?? []).filter((entry) =>
      entry.path.startsWith('technology/gpo-rules'),
    );
    expect(gpo).toEqual([
      { method: 'GET', path: 'technology/gpo-rules' },
      ...GPO_POSTS.map((op) => ({ method: 'POST', path: `technology/gpo-rules/${op}` })),
    ]);
    const technology = (cfg.holdingPaths ?? []).filter((entry) =>
      entry.path === 'technology' || entry.path.startsWith('technology/'),
    );
    expect(technology).toHaveLength(22);
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/technology/gpo-rules`;
      expect(nativeApiPath(env, base, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, base, hostname, 'POST')).toBe(false);
      for (const op of GPO_POSTS) {
        expect(nativeApiPath(env, `${base}/${op}`, hostname, 'POST')).toBe(true);
        expect(nativeApiPath(env, `${base}/${op}`, hostname, 'GET')).toBe(false);
      }
      expect(nativeApiPath(env, base, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });
});

describe('technology gpo-rules: register entry [75] still present', () => {
  it('records routes[75] present with 12 rust / 22 gateway / 5 blockers', () => {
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
    expect(route!['rust']).toHaveLength(12);
    expect(route!['gatewayEntries']).toHaveLength(22);
    expect(route!['blockers']).toHaveLength(5);
    const rust = route!['rust'] as Array<Record<string, unknown>>;
    expect(rust[10]).toEqual({
      path: '/api/v1/holdings/{holding_slug}/technology/gpo-rules',
      methods: ['GET'],
      executesSql: true,
      planOnly: false,
    });
    expect(rust[11]).toEqual({
      path: '/api/v1/holdings/{holding_slug}/technology/gpo-rules/{preview,publish,remove-preview,remove,not-required,retry-config}',
      methods: ['POST'],
      executesSql: true,
      planOnly: false,
    });
  });
});
