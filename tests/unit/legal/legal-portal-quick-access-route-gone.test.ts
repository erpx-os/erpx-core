import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * Legal portal quick-access + catch-all route-retirement pin (current truth).
 *
 * The native Legal portal router (`native_r3_legal_portal`) already owns
 * every subpath the two Next handlers serve — list, detail, download,
 * upload, command, presentation-snapshot, quick-access, enroll, continue
 * and the unknown-path fallback — and composition mounts it
 * (`router_with_snapshot` + `continue_router`, plus `enroll_router`) behind
 * the verified portal authority. The product handlers today are thin
 * fail-closed bridges (`native-portal.ts`) with no SQL of their own.
 *
 * Deletion still needs lead-owned steps, pinned in the last describe:
 * the continue gateway pin, the integration-test rewrite to the native
 * route, the register update, and only then deletion of the product
 * handlers, the app re-exports and the bridge. Flip those assertions when
 * the lead deletes, then delete the files this pin names.
 */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const HTTP = 'modules/legal/server/src/adapters/native_r3_legal_portal/http.rs';
const DOMAIN = 'modules/legal/server/src/adapters/native_r3_legal_portal/domain.rs';
const APPLICATION =
  'modules/legal/server/src/adapters/native_r3_legal_portal/application.rs';
const POSTGRES = 'modules/legal/server/src/adapters/native_r3_legal_portal/postgres.rs';
const COMPOSITION = 'platform/composition/src/private_development_api.rs';
const GATEWAY_PATHS = 'scripts/local/native-api-paths.json';

const QUICK_ROUTE =
  'products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/quick-access/route.ts';
const CATCHALL_ROUTE =
  'products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/[[...path]]/route.ts';
const BRIDGE =
  'products/legal-portal/ui/src/routes/api/legal-portal/[holdingSlug]/native-portal.ts';
const APP_REEXPORTS = [
  'apps/legal-portal/src/app/api/legal-portal/[holdingSlug]/quick-access/route.ts',
  'apps/legal-portal/src/app/api/legal-portal/[holdingSlug]/[[...path]]/route.ts',
];
const INTEGRATION =
  'tests/integration/legal/legal-portal-quick-access-session.test.ts';

describe('legal-portal quick-access native route and guards', () => {
  it('serves the exact native quick-access route', () => {
    const http = read(HTTP);
    expect(http).toContain('"/api/legal-portal/{holding_slug}/quick-access"');
    expect(http).toContain('get(quick_get).post(quick_post)');
  });

  it('keeps the retired origin, command-key and bounded-body contract', () => {
    const http = read(HTTP);
    expect(http).toContain('"ORIGIN_FORBIDDEN"');
    expect(http).toContain('"COMMAND_KEY_REQUIRED"');
    expect(http).toContain('"BODY_TOO_LARGE"');
    expect(http).toContain('"Request exceeds 4 KB."');
    expect(http).toContain('"Request exceeds 488 KB."');
    expect(http).toContain('"Request exceeds 10240 KB."');
    expect(http).toContain('"Request exceeds 16 KB."');
  });

  it('validates targets fail-closed and scopes the verified binding', () => {
    const http = read(HTTP);
    expect(http).toContain('fn configure_targets(');
    expect(http).toContain('struct ScopedAuthority');
    expect(http).toContain('"LEGAL_PORTAL_CONFIG_INVALID"');
    expect(http).toContain('valid_origin(&target.origin)');
    expect(read(DOMAIN)).toContain('pub fn valid_origin(origin: &str) -> bool');
  });

  it('validates available pin ids and owns preference SQL in Rust', () => {
    const application = read(APPLICATION);
    expect(application).toContain('available_ids');
    expect(application).toContain('"INVALID_JSON"');
    expect(application).toContain('"INVALID_SHORTCUTS"');
    expect(read(POSTGRES)).toContain('quick_access_preferences');
    expect(read(POSTGRES)).toContain('quick_access_preference_receipts');
  });
});

describe('legal-portal catch-all native coverage', () => {
  it('mounts every served subpath and method', () => {
    const http = read(HTTP);
    for (const route of [
      '"/api/legal-portal/{holding_slug}"',
      '"/api/legal-portal/{holding_slug}/{share_id}"',
      '"/api/legal-portal/{holding_slug}/presentation-snapshot"',
      '"/api/legal-portal/{holding_slug}/{share_id}/download"',
      '"/api/legal-portal/{holding_slug}/{share_id}/upload"',
      '"/api/legal-portal/{holding_slug}/{share_id}/{*rest}"',
      '"/api/legal-portal/{holding_slug}/continue"',
      '"/api/legal-portal/enroll"',
    ]) {
      expect(http).toContain(route);
    }
    expect(http).toContain('unknown_portal');
    expect(http).toContain('"Unknown portal resource."');
    expect(http).toContain('"Unknown portal action."');
  });

  it('is merged into the served private router by composition', () => {
    const composition = read(COMPOSITION);
    expect(composition).toContain('native_r3_legal_portal::router_with_snapshot(');
    expect(composition).toContain('native_r3_legal_portal::continue_router(');
    expect(composition).toContain('native_r3_legal_portal::enroll_router(');
    expect(composition).toContain('PgPortalPreferences::new(');
    expect(composition).toContain('legal_portal_authority::LegalPortalAuthority::new(');
  });
});

describe('legal-portal gateway pins', () => {
  const gateway = JSON.parse(read(GATEWAY_PATHS)) as {
    platform: Array<{ host: string; method: string; path: string }>;
  };
  const pins = gateway.platform.filter((entry) =>
    entry.path.startsWith('/api/legal-portal'),
  );

  it('proxies enroll plus the eight holding routes on each holding host', () => {
    expect(pins).toHaveLength(37);
    expect(pins).toContainEqual({
      host: 'account-dev-erpx.jesadakorn.com',
      method: 'POST',
      path: '/api/legal-portal/enroll',
    });
    const holdingPaths = [
      ['GET', '/api/legal-portal/{holdingSlug}'],
      ['POST', '/api/legal-portal/{holdingSlug}'],
      ['GET', '/api/legal-portal/{holdingSlug}/quick-access'],
      ['POST', '/api/legal-portal/{holdingSlug}/quick-access'],
      ['GET', '/api/legal-portal/{holdingSlug}/{shareId}'],
      ['GET', '/api/legal-portal/{holdingSlug}/presentation-snapshot'],
      ['GET', '/api/legal-portal/{holdingSlug}/{shareId}/download'],
      ['POST', '/api/legal-portal/{holdingSlug}/{shareId}/upload'],
    ];
    for (const host of [
      'acme.jesadakorn.com',
      'northstar.jesadakorn.com',
      'admin.jesadakorn.com',
      'ezze-dev.jesadakorn.com',
    ]) {
      for (const [method, path] of holdingPaths) {
        expect(pins).toContainEqual({ host, method, path });
      }
    }
  });

  it('pins the continue API path on the four legal-portal hosts', () => {
    const cont = pins.filter((entry) => entry.path.endsWith('/continue'));
    expect(cont).toHaveLength(4);
    for (const entry of cont) expect(entry.method).toBe('GET');
  });
});

describe('legal-portal handlers retired (native-owned)', () => {
  it('has no product handlers, bridge or app re-exports', () => {
    for (const file of [QUICK_ROUTE, CATCHALL_ROUTE, BRIDGE, ...APP_REEXPORTS]) {
      expect(existsSync(resolve(root, file)), file).toBe(false);
    }
  });

  it('retired the Next-route session suite with the handlers', () => {
    expect(existsSync(resolve(root, INTEGRATION)), INTEGRATION).toBe(false);
  });
});
