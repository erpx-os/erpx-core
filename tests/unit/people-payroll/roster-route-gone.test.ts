import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the r15w12 roster cutover: GET|POST
// /api/v1/holdings/{holdingSlug}/people/roster is native-owned in
// Rust (people-payroll owner R3 router, composition-mounted in
// native_lane_mounts + PDA arm in private_development_api).
// Waiver (register): purchase-boundary prime/run + company purchase
// read locks unbound in shadow/enforced modes (503 fail-closed);
// disabled mode fully bound.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('roster route is retired native', () => {
  it('has no Next handler and no app re-export for people/roster', () => {
    expect(existsSync(resolve(root, 'products/people/ui/src/routes/api/v1/holdings/[holdingSlug]/people/roster/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/people/src/app/api/v1/holdings/[holdingSlug]/people/roster/route.ts'))).toBe(false);
  });

  it('serves roster from the owner R3 router behind the native boundary', () => {
    const http = read('modules/people-payroll/server/src/adapters/native_r3_roster/http.rs');
    expect(http).toContain('pub fn router(');
    expect(http).toContain('pub struct RosterPorts');
    const mount = read('platform/composition/src/native_lane_mounts.rs');
    expect(mount).toContain('native_r3_roster::router(');
    expect(mount).toContain('native_r3_roster::pg_roster_ports(');
    const pda = read('platform/composition/src/private_development_api.rs');
    expect(pda).toContain('let people_roster');
    expect(pda).toContain('|| people_roster');
  });

  it('routes roster to native by the exact gateway entries', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((entry) => entry.path === 'people/roster');
    expect(pins).toEqual([
      { method: 'GET', path: 'people/roster' },
      { method: 'POST', path: 'people/roster' },
    ]);
  });
});
