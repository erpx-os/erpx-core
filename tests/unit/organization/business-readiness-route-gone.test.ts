import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the r15w06 cutover: GET /api/v1/holdings/{holdingSlug}/business-readiness
// is native-owned in Rust (Organization owner router, composition-mounted
// via native_lane_mounts); the TS tunnel handler and admin app copy are gone.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('business-readiness route is retired native', () => {
  it('has no Next handler and no app re-export', () => {
    expect(existsSync(resolve(root, 'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/business-readiness/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/admin/src/app/api/v1/holdings/[holdingSlug]/business-readiness/route.ts'))).toBe(false);
  });

  it('serves the handler from the owner router behind the PDA boundary', () => {
    const http = read('modules/organization/server/src/adapters/native_r3_business_readiness.rs');
    expect(http).toContain('pub fn router_for_holdings(');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/business-readiness"');
    const mount = read('platform/composition/src/native_lane_mounts.rs');
    expect(mount).toContain('native_r3_business_readiness::router_for_holdings(');
  });

  it('routes the read to native by the exact gateway holding pin', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((entry) => entry.path === 'business-readiness');
    expect(pins).toEqual([{ method: 'GET', path: 'business-readiness' }]);
  });

  it('keeps no dangling package export for the deleted route', () => {
    expect(read('products/admin/ui/package.json')).not.toContain('business-readiness/route');
  });
});
