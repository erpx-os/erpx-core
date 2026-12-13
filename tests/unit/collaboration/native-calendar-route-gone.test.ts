import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/calendar';
const apps = ['admin','assets','finance','launcher','learn','legal','manufacturing','people','projects','recruit','sales','service','supply','support'];
const routes = [
  `platform/workplace/src/routes/${suffix}/route.ts`,
  `platform/workplace/src/routes/${suffix}/[...path]/route.ts`,
  ...apps.map((app) => `apps/${app}/src/app/${suffix}/route.ts`),
  ...apps.map((app) => `apps/${app}/src/app/${suffix}/[...path]/route.ts`),
];

describe('calendar routes gone (native-owned)', () => {
  it('deletes every workplace and app calendar route copy', () => {
    expect(routes).toHaveLength(30);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('keeps native GET and POST routers, mounts and gateway pins', () => {
    const getHttp = read('modules/collaboration/server/src/adapters/calendar_http.rs');
    for (const path of ['/calendar', '/calendar/availability', '/calendar/announcements', '/calendar/appointments', '/calendar/hierarchy'])
      expect(getHttp).toContain(`"/api/v1/holdings/{holding_slug}${path}"`);
    const postHttp = read('modules/collaboration/server/src/adapters/calendar_post_http.rs');
    for (const path of ['/calendar', '/calendar/announcements', '/calendar/appointments', '/calendar/tasks', '/calendar/shifts'])
      expect(postHttp).toContain(`"/api/v1/holdings/{holding_slug}${path}"`);
    const mounts = read('platform/composition/src/native_lane_mounts.rs');
    expect(mounts).toContain('calendar_http::calendar_router(calendar_targets)');
    expect(mounts).toContain('calendar_post_http::calendar_post_router(');
    const gateway = read('scripts/local/native-api-paths.json');
    for (const path of ['"calendar"', '"calendar/availability"', '"calendar/announcements"', '"calendar/appointments"', '"calendar/hierarchy"', '"calendar/tasks"', '"calendar/shifts"'])
      expect(gateway).toContain(path);
  });
});
