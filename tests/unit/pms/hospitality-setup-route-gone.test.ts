import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the r15w30 hospitality-setup cutover: GET
// /api/v1/holdings/{holdingSlug}/hospitality/setup is native-owned in
// Rust (pms owner R3 router, composition-mounted via
// hospitality_setup_r3_router in native_lane_mounts); the TS route
// handler, app re-exports and owner TS service are gone.
// Lead: copy this file to tests/unit/pms/hospitality-setup-route-gone.test.ts

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('hospitality-setup route is retired native', () => {
  it('has no Next handler and no app re-export for hospitality/setup', () => {
    expect(existsSync(resolve(root, 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/hospitality/setup/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/pms/src/app/api/v1/holdings/[holdingSlug]/hospitality/setup/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/finance/src/app/api/v1/holdings/[holdingSlug]/hospitality/setup/route.ts'))).toBe(false);
  });

  it('keeps no TS owner service for hospitality-setup', () => {
    expect(existsSync(resolve(root, 'modules/pms/server/src/public/hospitality-setup.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/pms/server/src/adapters/hospitality-setup.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/pms/server/src/application/hospitality-setup.ts'))).toBe(false);
  });

  it('serves setup from the owner R3 router behind the native boundary', () => {
    const http = read('modules/pms/server/src/adapters/native_r3_hospitality_setup.rs');
    expect(http).toContain('pub fn hospitality_setup_r3_router(');
    expect(http).toContain('hospitality_setup_router(targets)');
    expect(http).toContain('SETUP_PROPERTIES_SQL');
    expect(http).toContain('SETUP_BRANCHES_SQL');
    expect(http).toContain('SETUP_ROLES_SQL');
    expect(http).toContain('SETUP_PERIODS_SQL');
    const domain = read('modules/pms/server/src/domain/native_r3_hospitality_setup.rs');
    expect(domain).toContain('pub fn gate_setup_access(');
    expect(domain).toContain('pub fn resolve_branch(');
    expect(domain).toContain('pub fn resolve_property(');
    expect(domain).toContain('pub const ROUTE_PATH');
    const mount = read('platform/composition/src/native_lane_mounts.rs');
    expect(mount).toContain('hospitality_setup_r3_router(');
  });

  it('routes setup to native by the exact gateway entry', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((entry) => entry.path === 'hospitality/setup');
    expect(pins).toEqual([{ method: 'GET', path: 'hospitality/setup' }]);
  });

  it('keeps no dangling package export for the deleted route or service', () => {
    expect(read('platform/workplace/package.json')).not.toContain('hospitality/setup/route');
    expect(read('modules/pms/server/package.json')).not.toContain('hospitality-setup');
  });
});
