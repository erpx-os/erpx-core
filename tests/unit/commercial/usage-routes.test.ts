import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the idx79 deletion commit: GET
// /api/v1/holdings/{holdingSlug}/usage is native-owned in Rust (owner
// usage_report router, composition-mounted via billing_r3 with the
// lane-44 billing.usage.read stamp); the TS handler and admin app copy
// are gone. Mirrors native-platform-billing-usage-route-gone.test.ts.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('holding usage route is retired native', () => {
  it('has no Next handler and no app re-export for holding usage', () => {
    expect(
      existsSync(
        resolve(
          root,
          'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/usage/route.ts',
        ),
      ),
    ).toBe(false);
    expect(
      existsSync(
        resolve(root, 'apps/admin/src/app/api/v1/holdings/[holdingSlug]/usage/route.ts'),
      ),
    ).toBe(false);
  });

  it('serves the exact usage route from the owner router behind the stamp backstop', () => {
    const http = read('modules/commercial/server/src/adapters/usage_report.rs');
    expect(http).toContain('.route("/api/v1/holdings/{holding_slug}/usage", get(holding_usage))');
    const mount = read('platform/composition/src/billing_r3.rs');
    expect(mount).toContain('router_with_readers(');
    expect(mount).toContain('PgHoldingUsageRead::new(');
    expect(mount).toContain('usage_holdings');
    const bridge = read(
      'modules/identity-access/server/src/adapters/native_lane_44/session_context.rs',
    );
    expect(bridge).toContain('billing_usage_read');
    expect(bridge).toContain('billing.usage.read');
    const proxy = read('scripts/local/native-api-proxy.ts');
    expect(proxy).toContain('billingUsageRead');
    expect(proxy).toContain('Usage is unavailable in your current work role.');
  });

  it('routes GET usage to the native owner by exact gateway entry once', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((entry) => entry.path === 'usage');
    expect(pins).toEqual([{ method: 'GET', path: 'usage' }]);
  });

  it('keeps no dangling package export for the deleted route', () => {
    expect(read('products/admin/ui/package.json')).not.toContain(
      'holdings/[holdingSlug]/usage/route',
    );
  });
});
