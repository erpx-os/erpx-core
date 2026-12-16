import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

/**
 * Technology-directory commit-3 pin (post-smoke). The seven directory POST
 * ops (refresh/configure/preview/submit/apply/cancel/retry) are native-owned:
 * exact axum literals in technology_http.rs, backend+mount in composition,
 * gateway pins in native-api-paths.json, register flip in routes[75]. The TS
 * catch-all route stays for provisioning/GPO and
 * the directory/fields/{preview,sync} family, so the route file is NOT
 * deleted; instead its directory branch is narrowed to fields only and the
 * seven pinned ops fail loud (404) in Next if a pin is ever missing.
 * Precedent shape: stock-counts-route-gone + iam-route-branches (partial
 * catch-all pins) and brand-ai-route-gone (gateway expansion per host).
 * Lead: copy to tests/unit/identity_access/ and add the file to the
 * identity_access.technology-services.unit suite in
 * tests/catalogue/suite-manifest.json.
 */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const OPS = ['refresh', 'configure', 'preview', 'submit', 'apply', 'cancel', 'retry'];
const ROUTE =
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route.ts';
const APP_REEXPORT =
  'apps/admin/src/app/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route.ts';
const HTTP = 'modules/identity-access/server/src/adapters/technology_http.rs';
const COMPOSITION_IA = 'platform/composition/src/identity_access.rs';
const PDA = 'platform/composition/src/private_development_api.rs';
const GATEWAY = 'scripts/local/native-api-paths.json';
const REGISTER = 'docs/status/next-api-route-retirement.json';

describe('technology directory: TS catch-all narrowed to fields (route stays)', () => {
  it('keeps the source route and the admin app re-export', () => {
    expect(existsSync(resolve(root, ROUTE)), ROUTE).toBe(true);
    expect(existsSync(resolve(root, APP_REEXPORT)), APP_REEXPORT).toBe(true);
    expect(read(APP_REEXPORT)).toContain(
      '@erpx/product-admin-ui/routes/api/v1/holdings/[holdingSlug]/technology/[[...path]]/route',
    );
  });

  it('narrows the directory branch to fields and retains the other TS families', () => {
    const route = read(ROUTE);
    expect(route).toContain('path[0] === "directory" && path[1] === "fields"');
    expect(route).not.toContain('path[0] === "directory")');
    // fields/{preview,sync} still delegates to the TS directoryOperationsApi.
    expect(route).toContain('directoryOperationsApi(');
    // Retained catch-all families are untouched by commit 3.
    for (const retained of [
      'previewProvisioning(',
      'applyProvisioning(',
      'retryProvisioning(',
      'nativePositionGpoCommand(',
    ]) {

      expect(route).toContain(retained);
    }
    // Pinned ops that slip past the gateway hit the loud final 404.
    expect(route).toContain('throw new ApiError(404, "NOT_FOUND", "Technology operation not found.")');
  });
});

describe('technology directory: exact native routes, backend and mount', () => {
  it('serves the seven POST literals from technology_http_router', () => {
    const http = read(HTTP);
    expect(http).toContain('pub fn technology_http_router(');
    for (const op of OPS) {
      expect(http).toContain(
        `"/api/v1/holdings/{holding_slug}/technology/directory/${op}"`,
      );
    }
    // The fields literals exist in the same router but are fail-closed in
    // composition and stay on TS; they must not be gateway-pinned (below).
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/technology/directory/fields/preview"',
    );
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/technology/directory/fields/sync"',
    );
  });

  it('keeps the composition backend, D2-A destination and PDA mount/arm', () => {
    const ia = read(COMPOSITION_IA);
    expect(ia).toContain('pub async fn technology_command');
    expect(ia).toContain('TechnologyHttpBackend for IdentityAccessBackend');
    expect(ia).toContain('destination: "technology".into()');
    const pda = read(PDA);
    expect(pda).toContain('technology_http_router(');
    expect(pda).toContain('PRIVATE_API_TECHNOLOGY_CONFIGURATION_INVALID');
    expect(pda).toContain('let technology_directory');
    expect(pda).toContain('"refresh" | "configure" | "preview" | "submit" | "apply" | "cancel" | "retry"');
    // D4 as landed (737a90a20d): positive group only, no negated-group copy.
    expect(pda.match(/technology_directory/g)).toHaveLength(2);
  });

  it('authorizes Overview as a read: iam.read and mutation=false', () => {
    const ia = read(COMPOSITION_IA);
    const routeAccess = ia.slice(
      ia.indexOf('fn technology_route_access'),
      ia.indexOf('fn management_route_access'),
    );
    expect(routeAccess).toContain('TechnologyHttpCommand::Overview => WorkPermissionRequirement::Exact("iam.read".into())');
    expect(ia).toContain('let mutation = !matches!(command, TechnologyHttpCommand::Overview)');
    expect(ia).not.toContain('let mutation = true;');
  });

  it('authorizes provisioning commands as iam.directory.apply', () => {
    const ia = read(COMPOSITION_IA);
    const routeAccess = ia.slice(
      ia.indexOf('fn technology_route_access'),
      ia.indexOf('fn management_route_access'),
    );
    expect(routeAccess).toContain('TechnologyHttpCommand::Preview { .. }');
    expect(routeAccess).toContain('TechnologyHttpCommand::Apply { .. }');
    expect(routeAccess).toContain('TechnologyHttpCommand::Retry { .. }');
  });
});

describe('technology directory: gateway pins are exactly the seven POSTs', () => {
  it('pins POST technology/directory/<op> on every holding host, nothing else', () => {
    const cfg = loadNativeApiPaths(resolve(root, GATEWAY));
    const pins = (cfg.holdingPaths ?? []).filter((entry) =>
      entry.path.startsWith('technology/directory'),
    );
    expect(pins).toEqual(OPS.map((op) => ({ method: 'POST', path: `technology/directory/${op}` })));
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/technology/directory`;
      for (const op of OPS) {
        expect(nativeApiPath(env, `${base}/${op}`, hostname, 'POST'), `${hostname} POST ${op}`).toBe(true);
        expect(nativeApiPath(env, `${base}/${op}`, hostname, 'GET'), `${hostname} GET ${op}`).toBe(false);
      }
      // fields stays on the TS catch-all: no gateway pin.
      expect(nativeApiPath(env, `${base}/fields/preview`, hostname, 'POST')).toBe(false);
      expect(nativeApiPath(env, `${base}/fields/sync`, hostname, 'POST')).toBe(false);
      expect(nativeApiPath(env, `${base}/refresh`, 'unregistered.example.test', 'POST')).toBe(false);
    }
  });
  it('pins the fifteen GPO routes and nothing else technology-side', () => {
    const cfg = loadNativeApiPaths(resolve(root, GATEWAY));
    const gpo = (cfg.holdingPaths ?? []).filter((entry) =>
      entry.path.startsWith('technology/position-gpo') ||
      entry.path.startsWith('technology/gpo-rules'),
    );
    expect(gpo).toEqual([
      { method: 'GET', path: 'technology/position-gpo' },
      { method: 'POST', path: 'technology/position-gpo/preview' },
      { method: 'POST', path: 'technology/position-gpo/publish' },
      { method: 'POST', path: 'technology/position-gpo/unmap-preview' },
      { method: 'POST', path: 'technology/position-gpo/unmap' },
      { method: 'POST', path: 'technology/position-gpo/not-required' },
      { method: 'POST', path: 'technology/position-gpo/retry' },
      { method: 'POST', path: 'technology/position-gpo/retry-config' },
      { method: 'GET', path: 'technology/gpo-rules' },
      { method: 'POST', path: 'technology/gpo-rules/preview' },
      { method: 'POST', path: 'technology/gpo-rules/publish' },
      { method: 'POST', path: 'technology/gpo-rules/remove-preview' },
      { method: 'POST', path: 'technology/gpo-rules/remove' },
      { method: 'POST', path: 'technology/gpo-rules/not-required' },
      { method: 'POST', path: 'technology/gpo-rules/retry-config' },
    ]);
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/technology`;
      expect(nativeApiPath(env, `${base}/position-gpo`, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/gpo-rules`, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/position-gpo/retry`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/provisioning/preview`, hostname, 'POST')).toBe(false);
      expect(nativeApiPath(env, `${base}/provisioning/apply`, hostname, 'POST')).toBe(false);
      expect(nativeApiPath(env, base, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, base, hostname, 'POST')).toBe(false);
    }
  });
});

describe('technology directory: register flip (routes[75], still present)', () => {
  it('records 14 rust entries + 24 gateway entries and four blockers', () => {

    const register = JSON.parse(read(REGISTER)) as {
      routes: Array<Record<string, unknown>>;
    };
    const route = register.routes.find(
      (entry) => entry['path'] === '/api/v1/holdings/{holdingSlug}/technology/{...path}',
    );
    expect(route).toBeDefined();
    const rust = route!['rust'] as Array<{ path: string; methods: string[]; executesSql: boolean; planOnly: boolean }>;
    expect(rust).toHaveLength(14);

    expect(rust.slice(3, 10)).toEqual(
      OPS.map((op) => ({
        path: `/api/v1/holdings/{holding_slug}/technology/directory/${op}`,
        methods: ['POST'],
        executesSql: true,
        planOnly: false,
      })),
    );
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

    const GPO = [
      'GET|/api/v1/holdings/{holdingSlug}/technology/position-gpo',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/preview',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/publish',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/unmap-preview',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/unmap',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/not-required',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/retry',
      'POST|/api/v1/holdings/{holdingSlug}/technology/position-gpo/retry-config',
      'GET|/api/v1/holdings/{holdingSlug}/technology/gpo-rules',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/preview',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/publish',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/remove-preview',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/remove',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/not-required',
      'POST|/api/v1/holdings/{holdingSlug}/technology/gpo-rules/retry-config',
    ];
    expect(route!['gatewayEntries']).toEqual([
      ...OPS.map(
        (op) =>
          `acme.jesadakorn.com|POST|/api/v1/holdings/{holdingSlug}/technology/directory/${op}`,
      ),
      ...GPO.map((entry) => {
        const [method, path] = entry.split('|');
        return `acme.jesadakorn.com|${method}|${path}`;
      }),
      'acme.jesadakorn.com|GET|/api/v1/holdings/{holdingSlug}/technology/organization',
      'acme.jesadakorn.com|GET|/api/v1/holdings/{holdingSlug}/technology',
    ]);

    const blockers = route!['blockers'] as string[];
    expect(blockers[0]).toBe(
      'Catch-all still serves TS provisioning preview/apply/retry, directory/fields preview/sync and provisioning evidence paths',
    );

    expect(blockers[1]).toBe('R3: TS executes SQL on the retained paths');
    expect(blockers[2]).toBe(
      'Provisioning/fields Rust ingress is fail-closed in composition; owner executors not implemented',
    );
    expect(blockers[3]).toBe(
      'Provisioning evidence router unmounted in composition; files-prepare port unwired',
    );
    // Partial pin: the catch-all itself is neither retired nor delete-ready.

    expect(route!['status']).toBe('present');
    expect(route!['deleteReady']).toBe(false);
    expect(route!['catchAll']).toBe(true);
  });
});
