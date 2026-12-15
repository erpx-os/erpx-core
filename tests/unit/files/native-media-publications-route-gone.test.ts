import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/media-publications';
const apps = ['admin', 'assets', 'finance', 'launcher', 'learn', 'legal', 'manufacturing', 'people', 'projects', 'recruit', 'sales', 'service', 'supply', 'support'];
const routes = [
  `platform/workplace/src/routes/${suffix}/route.ts`,
  ...apps.map((app) => `apps/${app}/src/app/${suffix}/route.ts`),
];

describe('media publications routes gone (native-owned)', () => {
  it('deletes every workplace and app media-publications route copy', () => {
    expect(routes).toHaveLength(15);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('removes the package export, CSS sources and app-route entries', () => {
    expect(read('platform/workplace/package.json')).not.toContain(
      '"./routes/api/v1/holdings/[holdingSlug]/media-publications/route"',
    );
    expect(read('scripts/architecture/workspace-app-routes.json')).not.toContain(
      '"src/app/api/v1/holdings/[holdingSlug]/media-publications/route.ts"',
    );
    for (const app of apps) {
      expect(read(`apps/${app}/src/app/globals.css`), app).not.toContain(
        `api/v1/holdings/[holdingSlug]/media-publications/route.ts`,
      );
      expect(read(`apps/${app}/turbo.json`), app).not.toContain(
        'media-publications/route.ts',
      );
    }
  });

  it('keeps native GET/POST router, mount and gateway pin', () => {
    const http = read('modules/files/server/src/adapters/native_media_publications/http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/media-publications"');
    const mounts = read('platform/composition/src/media_r3.rs');
    expect(mounts).toContain('mount_publications');
    const gateway = read('scripts/local/native-api-paths.json');
    expect(gateway).toContain('"path": "media-publications"');
  });

  it('keeps sibling order/approve/revoke and public-content routes', () => {
    const workspace = read('scripts/architecture/workspace-app-routes.json');
    expect(workspace).toContain(
      '"src/app/api/v1/holdings/[holdingSlug]/media-publications/order/route.ts"',
    );
    expect(
      existsSync(
        resolve(
          root,
          'platform/workplace/src/routes/api/public/holdings/[holdingSlug]/media-publications/[publicationId]/content/route.ts',
        ),
      ),
    ).toBe(true);
  });
});
