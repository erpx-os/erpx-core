import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/profiles/[userId]';
const apps = ['admin','assets','finance','launcher','learn','legal','manufacturing','people','pms','pos','projects','recruit','sales','service','supply','support'];
const routes = [
  `platform/workplace/src/routes/${suffix}/route.ts`,
  ...apps.map((app) => `apps/${app}/src/app/${suffix}/route.ts`),
];

describe('member profile view route gone (native-owned)', () => {
  it('deletes every workplace and app profile-view route copy', () => {
    expect(routes).toHaveLength(17);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('keeps native GET router, PDA mount and gateway pin', () => {
    const http = read('modules/organization/server/src/adapters/member_profile_view_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/profiles/{user_id}"');
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('member_profile_view_router(');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json'));
    expect(gateway.holdingPaths).toContainEqual({ method: 'GET', path: 'profiles/{userId}' });
  });
});
