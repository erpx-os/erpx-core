import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routes = [
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/feature-catalogue/route.ts',
  'apps/admin/src/app/api/v1/holdings/[holdingSlug]/feature-catalogue/route.ts',
];

describe('feature-catalogue routes gone (native-owned)', () => {
  it('deletes the source route and the admin app copy', () => {
    expect(routes).toHaveLength(2);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('keeps the native router, composition backend/mount and gateway pins', () => {
    const http = read('modules/pms/server/src/adapters/feature_catalogue_http.rs');
    expect(http).toContain('pub fn feature_catalogue_router(');
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('feature_catalogue_router(');
    expect(mounts).toContain('struct FeatureCatalogueBackend');
    expect(mounts).toContain('release_acceptance_status_value');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const entry of [
      { method: 'GET', path: 'feature-catalogue' },
      { method: 'POST', path: 'feature-catalogue' },
    ]) {
      expect(gateway.holdingPaths).toContainEqual(entry);
    }
  });
});
