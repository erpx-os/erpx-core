import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the r15w02 intake cutover: GET
// /api/v1/holdings/{holdingSlug}/work/intake is native-owned in Rust
// (work-projection work_intake_review router over
// PgWorkIntakeReviewBackend, PDA-mounted with the commercial expense
// probe); the TS tunnel handler and app copies are gone.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const APPS = [
  'recruit', 'launcher', 'learn', 'sales', 'projects', 'admin',
  'manufacturing', 'supply', 'support', 'people', 'finance', 'service',
  'legal', 'assets',
];

describe('work intake route is retired native', () => {
  it('has no Next handler and no app re-export for work intake', () => {
    expect(existsSync(resolve(root, 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/work/intake/route.ts'))).toBe(false);
    for (const app of APPS) {
      expect(existsSync(resolve(root, `apps/${app}/src/app/api/v1/holdings/[holdingSlug]/work/intake/route.ts`))).toBe(false);
    }
  });

  it('serves intake from the owner router behind the PDA boundary', () => {
    const http = read('modules/work-projection/server/src/adapters/work_intake_review_http.rs');
    expect(http).toContain('pub fn work_intake_review_router(');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/work/intake"');
    const mount = read('platform/composition/src/private_development_api.rs');
    expect(mount).toContain('work_intake_review_router(');
    expect(mount).toContain('PgWorkIntakeReviewBackend::new(');
  });

  it('routes intake to native by the exact gateway entry on holding hosts', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((entry) => entry.path === 'work/intake');
    expect(pins).toEqual([{ method: 'GET', path: 'work/intake' }]);
  });

  it('keeps no dangling package export for the deleted route', () => {
    expect(read('platform/workplace/package.json')).not.toContain('work/intake/route');
  });
});
