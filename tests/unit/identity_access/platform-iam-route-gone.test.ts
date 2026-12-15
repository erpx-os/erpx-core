import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the f13 IAM cutover: POST /api/v1/platform/iam/{roles,reviews,
// access-reviews,...} is native-owned in Rust (identity-access owner router,
// composition-mounted via platform_iam in the private development API); the
// TS tunnel handler and admin app copy are gone.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('platform iam route is retired native', () => {
  it('has no Next handler and no app re-export for platform iam', () => {
    expect(existsSync(resolve(root, 'products/admin/ui/src/routes/api/v1/platform/iam/[[...path]]/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/admin/src/app/api/v1/platform/iam/[[...path]]/route.ts'))).toBe(false);
  });

  it('serves the five commands from the owner router behind the PDA boundary', () => {
    const http = read('modules/identity-access/server/src/adapters/iam_roles_http.rs');
    expect(http).toContain('pub fn iam_platform_roles_reviews_http_router(');
    expect(http).toContain('"/api/v1/platform/iam/roles"');
    expect(http).toContain('"/api/v1/platform/iam/reviews/{review_id}/decide"');
    expect(http).toContain('"/api/v1/platform/iam/access-review-items/{item_id}/decide"');
    expect(http).toContain('"/api/v1/platform/iam/access-reviews/{campaign_id}/cancel"');
    const mount = read('platform/composition/src/private_development_api.rs');
    expect(mount).toContain('iam_platform_roles_reviews_http_router(');
    expect(mount).toContain('let platform_iam =');
  });

  it('routes the five commands to native by exact gateway entries on the admin host', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      platform: Array<{ host: string; method: string; path: string }>;
    };
    const pins = config.platform.filter((entry) => entry.path.startsWith('/api/v1/platform/iam/'));
    expect(pins).toEqual(
      expect.arrayContaining([
        { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/v1/platform/iam/roles' },
        { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/v1/platform/iam/reviews/{id}/decide' },
        { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/v1/platform/iam/access-reviews' },
        { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/v1/platform/iam/access-review-items/{id}/decide' },
        { host: 'admin.jesadakorn.com', method: 'POST', path: '/api/v1/platform/iam/access-reviews/{id}/cancel' },
      ]),
    );
    expect(pins).toHaveLength(5);
  });

  it('keeps no dangling package export for the deleted route', () => {
    expect(read('products/admin/ui/package.json')).not.toContain('platform/iam/[[...path]]/route');
  });
});
