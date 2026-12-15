import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the r15w24 daily-plan cutover: GET|POST
// /api/v1/holdings/{holdingSlug}/daily-plan is native-owned in Rust
// (work-projection owner router, composition-mounted via
// daily_plan_r3_router in the private development API); the TS route
// handler, launcher re-export and owner TS service are gone.
// Lead: copy this file to tests/unit/work_projection/daily-plan-route-gone.test.ts

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('daily-plan route is retired native', () => {
  it('has no Next handler and no app re-export for daily-plan', () => {
    expect(existsSync(resolve(root, 'products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/daily-plan/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/launcher/src/app/api/v1/holdings/[holdingSlug]/daily-plan/route.ts'))).toBe(false);
  });

  it('keeps no TS owner service for daily-plan', () => {
    expect(existsSync(resolve(root, 'modules/work-projection/server/src/public/daily-plan.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/work-projection/server/src/adapters/daily-plan.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/work-projection/server/src/application/daily-plan.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/work-projection/server/src/domain/daily-plan.ts'))).toBe(false);
  });

  it('serves GET and POST from the owner router behind the PDA boundary', () => {
    const http = read('modules/work-projection/server/src/adapters/native_r3_daily_plan.rs');
    expect(http).toContain('pub fn daily_plan_r3_router(');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/daily-plan"');
    expect(http).toContain('SQL_DAILY_PLAN_READ');
    expect(http).toContain('SQL_DAILY_PLAN_WRITE');
    const domain = read('modules/work-projection/server/src/domain/native_r3_daily_plan.rs');
    expect(domain).toContain('pub fn parse_daily_plan_save(');
    expect(domain).toContain('pub fn resolve_read_view(');
    const mount = read('platform/composition/src/private_development_api.rs');
    expect(mount).toContain('daily_plan_r3_router(');
    expect(mount).toContain('let daily_plan_targets =');
  });

  it('routes GET and POST to native by exact gateway entries', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((entry) => entry.path === 'daily-plan');
    expect(pins).toEqual(
      expect.arrayContaining([
        { method: 'GET', path: 'daily-plan' },
        { method: 'POST', path: 'daily-plan' },
      ]),
    );
    expect(pins).toHaveLength(2);
  });

  it('keeps no dangling package export for the deleted route or service', () => {
    expect(read('products/apps/ui/package.json')).not.toContain('daily-plan/route');
    expect(read('modules/work-projection/server/package.json')).not.toContain('daily-plan');
  });
});
