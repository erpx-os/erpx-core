import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the ecom idx114 deletion commit (post-smoke): the TS
// handler and sales app copy are gone; native Rust owns the route.
// Mirrors tests/unit/pms/native-feature-catalogue-route-gone.test.ts.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routes = [
  'modules/sales/ui/src/routes/api/v1/holdings/[holdingSlug]/ecommerce/route.ts',
  'apps/sales/src/app/api/v1/holdings/[holdingSlug]/ecommerce/route.ts',
];

describe('ecommerce routes gone (native-owned)', () => {
  it('deletes the product handler and the sales app copy', () => {
    expect(routes).toHaveLength(2);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('removes the product package export and sales css source for the handler', () => {
    const pkg = JSON.parse(read('modules/sales/ui/package.json')) as {
      exports: Record<string, string>;
    };
    expect(pkg.exports).not.toHaveProperty(
      './routes/api/v1/holdings/[holdingSlug]/ecommerce/route',
    );
    expect(read('apps/sales/src/app/globals.css')).not.toContain(
      'modules/sales/ui/src/routes/api/v1/holdings/[holdingSlug]/ecommerce/route.ts',
    );
  });

  it('keeps the native routers, composition mounts and gateway pins', () => {
    const command = read(
      'modules/ecommerce/server/src/adapters/ecommerce_route_command_http.rs',
    );
    expect(command).toContain('pub fn ecommerce_route_command_http_router(');
    expect(command).toContain('"/api/v1/holdings/{holding_slug}/ecommerce"');
    const readRouter = read(
      'modules/ecommerce/server/src/adapters/ecommerce_route_http.rs',
    );
    expect(readRouter).toContain('pub fn ecommerce_route_http_router(');
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('ecommerce_route_command_http_router(');
    expect(mounts).toContain('ecommerce_route_http_router(');
    const routeBackend = read('platform/composition/src/ecommerce_route.rs');
    expect(routeBackend).toContain('EcommerceRouteCommandBackend');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const entry of [
      { method: 'GET', path: 'ecommerce' },
      { method: 'POST', path: 'ecommerce' },
    ]) {
      expect(gateway.holdingPaths).toContainEqual(entry);
    }
  });
});
