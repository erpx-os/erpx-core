import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffixes = [
  'api/v1/platform/operations/route.ts',
  'api/v1/platform/operations/migrate/route.ts',
  'api/v1/platform/operations/recover/route.ts',
];
const retired = [
  ...suffixes.map((suffix) => `products/admin/ui/src/routes/${suffix}`),
  ...suffixes.map((suffix) => `apps/admin/src/app/${suffix}`),
  ...suffixes.map((suffix) => `apps/compat/src/app/${suffix}`),
];
const handler = 'modules/platform-administration/server/src/adapters/platform_http.rs';
const gatewayPaths = 'scripts/local/native-api-paths.json';

describe('platform operations routes are retired native transport', () => {
  it('has no Next handler and no app re-export for operations, migrate, or recover', () => {
    expect(retired).toHaveLength(9);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('serves GET operations and POST migrate and recover from the native platform router', () => {
    const http = read(handler);
    expect(http).toContain('pub fn platform_router(');
    expect(http).toContain('.route("/api/v1/platform/operations", get(read_operations))');
    expect(http).toContain('.route("/api/v1/platform/operations/recover", post(recover))');
    expect(http).toContain('.route("/api/v1/platform/operations/migrate", post(migrate))');
  });

  it('routes every retired path and method to the native owner by exact gateway entry', () => {
    const config = JSON.parse(read(gatewayPaths)) as {
      platform: Array<{ host: string; method: string; path: string }>;
    };
    const pins = config.platform.filter((entry) => entry.path.startsWith('/api/v1/platform/operations'));
    expect(pins).toEqual(
      expect.arrayContaining([
        { host: 'admin.jesadakorn.com', method: 'GET', path: '/api/v1/platform/operations' },
        { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/v1/platform/operations/migrate' },
        { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/v1/platform/operations/recover' },
        { host: 'erpx-internal.jesadakorn.com', method: 'GET', path: '/api/v1/platform/operations' },
        { host: 'erpx-internal.jesadakorn.com', method: 'POST', path: '/api/v1/platform/operations/migrate' },
        { host: 'erpx-internal.jesadakorn.com', method: 'POST', path: '/api/v1/platform/operations/recover' },
      ]),
    );
  });

  it('keeps no dangling package export for the deleted routes', () => {
    const adminPackage = read('products/admin/ui/package.json');
    for (const suffix of suffixes) expect(adminPackage).not.toContain(suffix);
  });
});
