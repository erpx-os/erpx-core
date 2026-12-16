import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// r16w13 cutover: POST+GET production/posting-setup/{...path} and
// production/initial-physical-stock/[[...path]] are native-owned
// (manufacturing production-subtrees routers); TS handlers and the
// manufacturing app copies are gone. The bare posting-setup root and
// prerequisites stay on their exact native_r3 routers.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const handlers = [
  'modules/manufacturing/ui/src/routes/api/v1/holdings/[holdingSlug]/production/posting-setup/[...path]/route.ts',
  'modules/manufacturing/ui/src/routes/api/v1/holdings/[holdingSlug]/production/initial-physical-stock/[[...path]]/route.ts',
  'apps/manufacturing/src/app/api/v1/holdings/[holdingSlug]/production/posting-setup/[...path]/route.ts',
  'apps/manufacturing/src/app/api/v1/holdings/[holdingSlug]/production/initial-physical-stock/[[...path]]/route.ts',
];

describe('production subtrees are retired native', () => {
  it('has no Next handlers and no app re-exports', () => {
    for (const handler of handlers) {
      expect(existsSync(resolve(root, handler)), handler).toBe(false);
    }
    const uiPackage = read('modules/manufacturing/ui/package.json');
    expect(uiPackage).not.toContain('production/posting-setup/[...path]/route');
    expect(uiPackage).not.toContain('production/initial-physical-stock/[[...path]]/route');
    const globals = read('apps/manufacturing/src/app/globals.css');
    expect(globals).not.toContain('production/posting-setup/[...path]/route.ts');
    expect(globals).not.toContain('production/initial-physical-stock/[[...path]]/route.ts');
  });

  it('serves both families from the owner routers behind the PDA boundary', () => {
    const http = read('modules/manufacturing/server/src/adapters/production_subtrees_http.rs');
    expect(http).toContain('pub fn initial_stock_router(');
    expect(http).toContain('pub fn posting_setup_subtree_router(');
    expect(http).toContain('production/initial-physical-stock');
    expect(http).toContain('production/posting-setup');
    const mount = read('platform/composition/src/private_development_api.rs');
    expect(mount).toContain('initial_stock_router(');
    expect(mount).toContain('posting_setup_subtree_router(');
  });

  it('routes every subtree subpath to native by exact gateway entries', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = (prefix: string) =>
      config.holdingPaths.filter(
        (e) =>
          e.path.startsWith(prefix) &&
          e.path !== 'production/posting-setup/prerequisites',
      );
    expect(pins('production/posting-setup/')).toEqual([
      { method: 'GET', path: 'production/posting-setup/profiles' },
      { method: 'GET', path: 'production/posting-setup/existing' },
      { method: 'POST', path: 'production/posting-setup/charts' },
      { method: 'POST', path: 'production/posting-setup/accounts' },
      { method: 'POST', path: 'production/posting-setup/periods' },
      { method: 'POST', path: 'production/posting-setup/rates' },
      { method: 'POST', path: 'production/posting-setup/existing/confirm' },
      { method: 'POST', path: 'production/posting-setup/profiles' },
      { method: 'POST', path: 'production/posting-setup/profiles/{profile_id}/decide' },
    ]);
    expect(pins('production/initial-physical-stock')).toEqual([
      { method: 'GET', path: 'production/initial-physical-stock' },
      { method: 'POST', path: 'production/initial-physical-stock' },
      { method: 'POST', path: 'production/initial-physical-stock/masters/products' },
      { method: 'POST', path: 'production/initial-physical-stock/masters/warehouses' },
      { method: 'GET', path: 'production/initial-physical-stock/{count_id}' },
      { method: 'GET', path: 'production/initial-physical-stock/{count_id}/flow' },
      { method: 'POST', path: 'production/initial-physical-stock/{count_id}/flow' },
      { method: 'POST', path: 'production/initial-physical-stock/{count_id}/{action}' },
    ]);
  });
});
