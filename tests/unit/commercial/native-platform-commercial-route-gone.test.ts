import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// R16W14 deletion-ready proof for the platform commercial catch-all
// (/api/v1/platform/commercial/{...path}): every external subpath is
// gateway-pinned to a Rust route that executes SQL. Lead deletes the
// Next handler + admin re-export after this lands; the retained TS
// tunnel (providerCommercialApi) executes no SQL itself.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const commercialPins = [
  { host: 'admin.jesadakorn.com', method: 'GET', path: '/api/v1/platform/commercial' },
  { host: 'admin.jesadakorn.com', method: 'GET', path: '/api/v1/platform/commercial/packages' },
  { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/v1/platform/commercial/packages/preview' },
  { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/v1/platform/commercial/packages/apply' },
  { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/v1/platform/commercial/legacy-grants/preview' },
  { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/v1/platform/commercial/legacy-grants/apply' },
];

describe('platform commercial catch-all is native-owned', () => {
  it('pins exactly the six external subpaths on the admin platform host', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      platform: Array<{ host: string; method: string; path: string }>;
    };
    const pins = config.platform.filter((e) => e.path.startsWith('/api/v1/platform/commercial'));
    expect(pins).toHaveLength(commercialPins.length);
    for (const pin of commercialPins) expect(pins).toContainEqual(pin);
  });

  it('serves the GET reads and packages POSTs from the composition service-package router', () => {
    const http = read('platform/composition/src/field_service_package_http.rs');
    expect(http).toContain('.route("/api/v1/platform/commercial", get(companies::<C>))');
    expect(http).toContain('.route("/api/v1/platform/commercial/packages", get(overview::<C>))');
    expect(http).toContain('"/api/v1/platform/commercial/packages/preview"');
    expect(http).toContain('"/api/v1/platform/commercial/packages/apply"');
  });

  it('serves legacy-grants POSTs from the owner package-grants router', () => {
    const http = read('modules/commercial/server/src/adapters/package_grants_http.rs');
    expect(http).toContain('"/api/v1/platform/commercial/legacy-grants/preview"');
    expect(http).toContain('"/api/v1/platform/commercial/legacy-grants/apply"');
    expect(http).toContain('pub fn package_grants_router(');
    const mount = read('platform/composition/src/private_development_api.rs');
    expect(mount).toContain('package_grants_router(targets)');
    expect(mount).toContain('"/api/v1/platform/commercial/legacy-grants/preview"');
  });

  it('keeps an owner companies reader executing the bounded statement', () => {
    const overview = read('modules/commercial/server/src/adapters/platform_overview.rs');
    expect(overview).toContain('.route("/api/v1/platform/commercial/packages", get(overview))');
    expect(overview).toContain("kind='company'");
    expect(overview).toContain('fetch_all');
  });

  it('has no Next route files or package export for the retired catch-all', () => {
    expect(existsSync(resolve(root, 'products/admin/ui/src/routes/api/v1/platform/commercial/[[...path]]/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/admin/src/app/api/v1/platform/commercial/[[...path]]/route.ts'))).toBe(false);
    expect(read('products/admin/ui/package.json')).not.toContain('./routes/api/v1/platform/commercial/[[...path]]/route');
  });

  it('keeps the retained TS handler a pure native tunnel with no SQL', () => {
    const ts = read('modules/commercial/server/src/adapters/provider-commercial.ts');
    expect(ts).not.toMatch(/INSERT INTO|UPDATE\s+\w+\s+SET|DELETE FROM|FROM\s+\w+\s+WHERE/i);
    expect(ts).not.toContain('.prepare(');
    expect(ts).not.toContain('nativeCommercialOwnerRead');
  });
});
