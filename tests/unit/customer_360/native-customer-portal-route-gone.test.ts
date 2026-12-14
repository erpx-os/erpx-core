import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the idx174 deletion commit (post-pin gateway smoke):
// the TS customer-portal transport handler is gone; native Rust
// portal_http owns GET+POST /api/customer-portal/{holding_slug}.
// Href audit: the projection emits no href/*Href/*_href keys, so the
// retired canonicalDestinationLinks wrap was a no-op on this payload.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const gone = [
  'products/portal/ui/src/routes/api/customer-portal/[holdingSlug]/route.ts',
  'apps/portal/src/app/api/customer-portal/[holdingSlug]/route.ts',
];

describe('customer-portal route gone (native-owned)', () => {
  it('deletes the shared handler and app re-export', () => {
    for (const file of gone) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('removes the portal-ui package export for the handler', () => {
    const pkg = JSON.parse(read('products/portal/ui/package.json')) as {
      exports: Record<string, string>;
    };
    expect(pkg.exports).not.toHaveProperty('./routes/api/customer-portal/[holdingSlug]/route');
  });

  it('keeps the native router, composition mount and gateway pins', () => {
    const http = read('modules/customer-360/server/src/adapters/portal_http.rs');
    expect(http).toContain('"/api/customer-portal/{holding_slug}"');
    expect(http).toContain('get(read).post(command)');
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('customer_portal_http_router(');
    expect(mounts).toContain('ERPX_NATIVE_CUSTOMER_PORTAL_CONFIG');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      platform: { host: string; method: string; path: string }[];
    };
    const bare = gateway.platform.filter((e) => e.path === '/api/customer-portal/{holdingSlug}');
    expect(bare).toHaveLength(8);
    for (const host of ['acme.jesadakorn.com', 'northstar.jesadakorn.com', 'admin.jesadakorn.com', 'ezze-dev.jesadakorn.com']) {
      expect(bare).toContainEqual({ host, method: 'GET', path: '/api/customer-portal/{holdingSlug}' });
      expect(bare).toContainEqual({ host, method: 'POST', path: '/api/customer-portal/{holdingSlug}' });
    }
  });

  it('keeps retained boundaries intact', () => {
    expect(existsSync(resolve(root, 'products/portal/ui/src/routes/customer-portal/[holdingSlug]/page.tsx'))).toBe(true);
    expect(read('platform/composition/src/private_development_api.rs')).toContain('customer_portal_targets');
  });
});
