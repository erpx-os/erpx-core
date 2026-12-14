import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/platform/executive/route.ts';
const retired = [
  `products/admin/ui/src/routes/${suffix}`,
  `apps/admin/src/app/${suffix}`,
  `apps/compat/src/app/${suffix}`,
];
const handler = 'modules/platform-administration/server/src/adapters/platform_executive_http.rs';
const gatewayPaths = 'scripts/local/native-api-paths.json';

describe('platform executive route is retired native transport', () => {
  it('has no Next handler and no app re-export for platform executive', () => {
    expect(retired).toHaveLength(3);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('serves GET platform executive from the native executive router', () => {
    const http = read(handler);
    expect(http).toContain('pub fn platform_executive_router(');
    expect(http).toContain('.route("/api/v1/platform/executive", get(read_executive))');
  });

  it('routes GET platform executive to the native owner by exact gateway entry', () => {
    const config = JSON.parse(read(gatewayPaths)) as {
      platform: Array<{ host: string; method: string; path: string }>;
    };
    const pins = config.platform.filter((entry) => entry.path === '/api/v1/platform/executive');
    expect(pins).toEqual(
      expect.arrayContaining([
        { host: 'admin.jesadakorn.com', method: 'GET', path: '/api/v1/platform/executive' },
        { host: 'erpx-internal.jesadakorn.com', method: 'GET', path: '/api/v1/platform/executive' },
      ]),
    );
  });

  it('keeps no dangling package export for the deleted route', () => {
    const adminPackage = read('products/admin/ui/package.json');
    expect(adminPackage).not.toContain(suffix);
  });
});
