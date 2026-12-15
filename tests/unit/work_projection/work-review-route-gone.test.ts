import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the r15w03 cutover: GET
// /api/v1/holdings/{holdingSlug}/work/review is native-owned in Rust
// (work-projection owner router work_intake_review_http /
// native_r3_work_review, composition-mounted in the private
// development API); the TS tunnel handler, app copies and the
// work-review server stack are gone.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const apps = ['admin','assets','finance','launcher','learn','legal','manufacturing','people','projects','recruit','sales','service','supply','support'];

describe('work review route is retired native', () => {
  it('has no Next handler and no app re-export for work review', () => {
    expect(existsSync(resolve(root, 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/work/review/route.ts'))).toBe(false);
    for (const app of apps) {
      const file = `apps/${app}/src/app/api/v1/holdings/[holdingSlug]/work/review/route.ts`;
      expect(existsSync(resolve(root, file)), file).toBe(false);
    }
    expect(existsSync(resolve(root, 'modules/work-projection/server/src/adapters/work-review.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/work-projection/server/src/application/work-review.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/work-projection/server/src/public/work-review.ts'))).toBe(false);
  });

  it('serves the review read from the owner router behind the PDA boundary', () => {
    const http = read('modules/work-projection/server/src/adapters/work_intake_review_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/work/review"');
    const mount = read('platform/composition/src/private_development_api.rs');
    expect(mount).toContain('work_intake_review_router(');
  });

  it('routes the review read to native by the exact gateway holding pin', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    expect(config.holdingPaths).toContainEqual({ method: 'GET', path: 'work/review' });
  });

  it('keeps no dangling package exports for the deleted route or stack', () => {
    expect(read('platform/workplace/package.json')).not.toContain('work/review/route');
    expect(read('modules/work-projection/server/package.json')).not.toContain('public/work-review');
  });
});
