import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/profiles/me/media/[kind]';
const apps = ['admin','assets','finance','launcher','learn','legal','manufacturing','people','pms','pos','projects','recruit','sales','service','supply','support'];
const routes = [
  `platform/workplace/src/routes/${suffix}/route.ts`,
  ...apps.map((app) => `apps/${app}/src/app/${suffix}/route.ts`),
];

describe('profile media write routes gone (native-owned)', () => {
  it('deletes every workplace and app profile-media write route copy', () => {
    expect(routes).toHaveLength(17);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('keeps native writes router, mount and gateway pin', () => {
    const http = read('modules/files/server/src/adapters/native_r3_profile_media_writes.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/profiles/me/media/{kind}"');
    const mounts = read('platform/composition/src/native_lane_mounts.rs');
    expect(mounts).toContain('crate::media_r3::mount(router, config, pools)?');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json'));
    for (const method of ['POST', 'DELETE'])
      expect(gateway.holdingPaths).toContainEqual({ method, path: 'profiles/me/media/{kind}' });
  });
});
