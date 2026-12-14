import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Draft for the post-smoke deletion commit. Lead copies this file to
// tests/unit/pms/native-public-booking-route-gone.test.ts and adds that
// path to a new catalogue suite (see REPORT.md in the r11w38 lane).
// Mirrors tests/unit/pms/native-feature-catalogue-route-gone.test.ts.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routes = [
  'products/booking/ui/src/routes/api/public/booking/[holdingSlug]/[action]/route.ts',
  'apps/booking/src/app/api/public/booking/[holdingSlug]/[action]/route.ts',
];
const bookingHosts = [
  'acme.jesadakorn.com',
  'northstar.jesadakorn.com',
  'admin.jesadakorn.com',
  'ezze-dev.jesadakorn.com',
  'booking-dev-erpx.jesadakorn.com',
];

describe('public booking routes gone (native-owned)', () => {
  it('deletes the product handler and the booking app copy', () => {
    expect(routes).toHaveLength(2);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('removes the product package export for the deleted handler', () => {
    const pkg = JSON.parse(read('products/booking/ui/package.json')) as {
      exports: Record<string, string>;
    };
    expect(pkg.exports).not.toHaveProperty(
      './routes/api/public/booking/[holdingSlug]/[action]/route',
    );
  });

  it('keeps the native router, composition mount/wrap and gateway pins', () => {
    const http = read('modules/pms/server/src/adapters/public_booking_http.rs');
    expect(http).toContain('pub fn public_booking_router(');
    expect(http).toContain('"/api/public/booking/{holding_slug}/{action}"');
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('public_booking_router(');
    expect(mounts).toContain('async fn canonical_public_booking_response(');
    expect(mounts).toContain('"booking-dev-erpx.jesadakorn.com"');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      platform: { host: string; method: string; path: string }[];
    };
    for (const host of bookingHosts) {
      for (const method of ['GET', 'POST']) {
        expect(gateway.platform).toContainEqual({
          host,
          method,
          path: '/api/public/booking/{holdingSlug}/{action}',
        });
      }
    }
  });
});
