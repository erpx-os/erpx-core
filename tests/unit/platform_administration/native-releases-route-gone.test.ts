import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routes = [
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/business-readiness/releases/[[...path]]/route.ts',
  'apps/admin/src/app/api/v1/holdings/[holdingSlug]/business-readiness/releases/[[...path]]/route.ts',
];

describe('business-readiness releases routes gone (native-owned)', () => {
  it('deletes the source catch-all and the admin app copy', () => {
    expect(routes).toHaveLength(2);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('keeps the native catch-all router, composition mount and gateway pins', () => {
    const http = read('modules/platform-administration/server/src/adapters/native_release_acceptance_write/http.rs');
    expect(http).toContain('pub fn release_acceptance_router(');
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('release_acceptance_router(release_acceptance_targets)');
    expect(mounts).toContain('struct ReleaseAcceptanceBackend');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const entry of [
      { method: 'GET', path: 'business-readiness/releases' },
      { method: 'GET', path: 'business-readiness/releases/{release_id}' },
      { method: 'POST', path: 'business-readiness/releases' },
      { method: 'POST', path: 'business-readiness/releases/{release_id}/review' },
      { method: 'POST', path: 'business-readiness/releases/{release_id}/revoke' },
      { method: 'POST', path: 'business-readiness/releases/{release_id}/evidence' },
    ]) {
      expect(gateway.holdingPaths).toContainEqual(entry);
    }
  });
});
