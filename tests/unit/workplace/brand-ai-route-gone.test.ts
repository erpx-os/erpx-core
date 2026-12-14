import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const file = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
const read = (p: string) => readFileSync(file(p), 'utf8');
const gone = [
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/brand/route.ts',
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/ai-providers/[[...path]]/route.ts',
  'apps/admin/src/app/api/v1/holdings/[holdingSlug]/brand/route.ts',
  'apps/admin/src/app/api/v1/holdings/[holdingSlug]/ai-providers/[[...path]]/route.ts',
  'apps/compat/src/app/api/v1/holdings/[holdingSlug]/brand/route.ts',
  'apps/compat/src/app/api/v1/holdings/[holdingSlug]/ai-providers/[[...path]]/route.ts',
];

describe('L05 brand + ai-providers route-gone (native-owned)', () => {
  it('deletes the TS handlers and every app re-export', () => {
    for (const f of gone) expect(existsSync(file(f)), f).toBe(false);
    const pkg = JSON.parse(read('products/admin/ui/package.json')) as { exports?: Record<string, string> };
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/brand/route']).toBeUndefined();
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/ai-providers/[[...path]]/route']).toBeUndefined();
  });

  it('pins brand GET/POST and the ai-providers prefix on every holding host', () => {
    const cfg = loadNativeApiPaths(file('scripts/local/native-api-paths.json'));
    expect(cfg.holdingPaths).toContainEqual({ method: 'GET', path: 'brand' });
    expect(cfg.holdingPaths).toContainEqual({ method: 'POST', path: 'brand' });
    expect(cfg.holdingPrefixes).toContain('ai-providers');
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}`;
      expect(nativeApiPath(env, `${base}/brand`, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, `${base}/brand`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/brand`, hostname, 'DELETE')).toBe(false);
      for (const p of ['ai-providers', 'ai-providers/ai-1/models', 'ai-providers/discover', 'ai-providers/selection', 'ai-providers/ai-1/test'])
        for (const m of ['GET', 'POST'])
          expect(nativeApiPath(env, `${base}/${p}`, hostname, m), `${hostname} ${m} ${p}`).toBe(true);
      expect(nativeApiPath(env, `${base}/brand`, 'unregistered.example.test', 'GET')).toBe(false);
      expect(nativeApiPath(env, `${base}/ai-providers`, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });

  it('keeps the exact Rust routes and composition mounts', () => {
    const brand = read('platform/composition/src/brand_identity_http.rs');
    expect(brand).toContain('pub fn brand_identity_router');
    expect(brand).toContain('"/api/v1/holdings/{holding_slug}/brand"');
    expect(brand).toContain('get(read::<C>).post(command::<C>)');
    const providers = read('modules/agent/server/src/adapters/provider_http.rs');
    expect(providers).toContain('pub fn ai_provider_http_router');
    expect(providers).toContain('"/api/v1/holdings/{holding_slug}/ai-providers"');
    expect(providers).toContain('"/api/v1/holdings/{holding_slug}/ai-providers/{*path}"');
    expect(providers).toContain('get(read).post(command)');
    expect(providers).toContain('get(read_path).post(command_path)');
    const api = read('platform/composition/src/private_development_api.rs');
    expect(api).toContain('brand_identity_router(');
    expect(api).toContain('ai_provider_http_router(');
  });
});
