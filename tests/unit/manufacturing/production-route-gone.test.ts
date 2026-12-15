import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// r15w18 cutover: POST /api/v1/holdings/{holdingSlug}/production is
// native-owned (manufacturing production-root router); TS handler and
// manufacturing app copy gone.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const route = 'api/v1/holdings/[holdingSlug]/production/route.ts';

describe('production root route is retired native', () => {
  it('has no Next handler and no app re-export', () => {
    expect(existsSync(resolve(root, `modules/manufacturing/ui/src/routes/${route}`))).toBe(false);
    expect(existsSync(resolve(root, `apps/manufacturing/src/app/${route}`))).toBe(false);
    expect(read('modules/manufacturing/ui/package.json')).not.toContain('holdings/[holdingSlug]/production/route');
    expect(read('apps/manufacturing/src/app/globals.css')).not.toContain('production/route.ts');
  });

  it('serves the multiplex from the owner router behind the PDA boundary', () => {
    const http = read('modules/manufacturing/server/src/adapters/production_root_http.rs');
    expect(http).toContain('pub fn production_root_router(');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/production"');
    const domain = read('modules/manufacturing/server/src/domain/production_root.rs');
    expect(domain).toContain('pub fn classify(');
    const mount = read('platform/composition/src/private_development_api.rs');
    expect(mount).toContain('production_root_router(');
  });

  it('routes POST production to native by the exact gateway entry', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((e) => e.path === 'production');
    expect(pins).toEqual([{ method: 'POST', path: 'production' }]);
  });
});
