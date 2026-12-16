// R18W01 draft — land as tests/unit/collaboration/apps-collaboration-route-gone.test.ts
// together with the presence bind and the TS deletions (see lane REPORT.md
// apply sequence). Fails before the flip by design.
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/collaboration';
// The TS handler and its launcher re-export are deleted together. The
// register deletionPlan says "two re-exports"; the HEAD tree has exactly
// one app re-export file (apps/launcher), verified by r18w01.
const routes = [
  `products/apps/ui/src/routes/${suffix}/route.ts`,
  `apps/launcher/src/app/${suffix}/route.ts`,
];
const handler = 'modules/collaboration/server/src/adapters/collaboration_work_http.rs';
const gateway = 'platform/composition/src/private_development_api.rs';
const composition = 'platform/composition/src/collaboration.rs';

describe('collaboration route is gone from TypeScript and native-owned', () => {
  it('deletes the TS handler and launcher re-export together', () => {
    expect(routes).toHaveLength(2);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('removes the product-apps-ui package export for the route', () => {
    const pkg = JSON.parse(read('products/apps/ui/package.json')) as {
      exports?: Record<string, string>;
    };
    expect(
      pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/collaboration/route'],
    ).toBeUndefined();
  });

  it('registers the native workspace, csv export and field gates on the work router', () => {
    const http = read(handler);
    expect(http).toContain('pub fn collaboration_work_router(');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/collaboration"');
    // CSV presentation: erpx-collaboration.csv disposition, unquoted ETag.
    expect(http).toContain('attachment; filename=\\"erpx-collaboration.csv\\"');
    expect(http).toContain('(HeaderName::from_static("etag"), digest)');
    // Fail-closed field gates behind the presence port.
    expect(http).toContain('NATIVE_FIELD_EXPORT_UNAVAILABLE');
    expect(http).toContain('NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID');
    expect(http).toContain('fn field_presence<');
  });

  it('binds field_service presence in composition and admits the route at the gateway', () => {
    const bound = read(composition);
    expect(bound).toContain("fn field_presence<'a>(");
    expect(bound).toContain('module == "field_service"');
    const gate = read(gateway);
    expect(gate).toContain('collaboration_work_http::collaboration_work_router(');
    expect(gate).toContain('collaboration_work_targets');
    const paths = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const method of ['GET', 'POST']) {
      expect(paths.holdingPaths).toContainEqual({ method, path: 'collaboration' });
    }
  });
});
