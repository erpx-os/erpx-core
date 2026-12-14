import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the idx71 deletion commit: GET /api/v1/platform/billing/usage
// is native-owned in Rust (owner usage_report router, composition-mounted
// via billing_r3); the TS handler and admin app copy are gone.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('platform billing usage route is retired native', () => {
  it('has no Next handler and no app re-export for platform billing usage', () => {
    expect(existsSync(resolve(root, 'products/admin/ui/src/routes/api/v1/platform/billing/usage/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/admin/src/app/api/v1/platform/billing/usage/route.ts'))).toBe(false);
  });

  it('serves the exact usage route from the owner router behind the platform role gate', () => {
    const http = read('modules/commercial/server/src/adapters/usage_report.rs');
    expect(http).toContain('.route("/api/v1/platform/billing/usage", get(platform_usage))');
    expect(http).toContain('HeaderName::from_static("x-erpx-platform-role")');
    expect(http).toContain('Platform billing permission required.');
    const mount = read('platform/composition/src/billing_r3.rs');
    expect(mount).toContain('PgPlatformUsageRead::new(');
    expect(mount).toContain('router_with_readers(');
  });

  it('routes GET usage to the native owner by exact gateway entry on both platform hosts', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      platform: Array<{ host: string; method: string; path: string }>;
    };
    const pins = config.platform.filter((entry) => entry.path === '/api/v1/platform/billing/usage');
    expect(pins).toEqual(
      expect.arrayContaining([
        { host: 'admin.jesadakorn.com', method: 'GET', path: '/api/v1/platform/billing/usage' },
        { host: 'erpx-internal.jesadakorn.com', method: 'GET', path: '/api/v1/platform/billing/usage' },
      ]),
    );
    expect(pins).toHaveLength(2);
  });

  it('keeps no dangling package export for the deleted route', () => {
    expect(read('products/admin/ui/package.json')).not.toContain('platform/billing/usage/route');
  });
});
