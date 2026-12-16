import { describe, expect, it } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

describe('authority catch-all route-gone (native-owned)', () => {
  const repoFile = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
  const read = (p: string) => readFileSync(repoFile(p), 'utf8');
  const checkedIn = loadNativeApiPaths(repoFile('scripts/local/native-api-paths.json'));
  const environment = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(checkedIn, holdingHosts).paths };

  it('deletes the TS catch-all handler, the sole app consumer, and the package export', () => {
    for (const file of [
      'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/authority/[[...path]]/route.ts',
      'apps/admin/src/app/api/v1/holdings/[holdingSlug]/authority/[[...path]]/route.ts',
    ]) expect(existsSync(repoFile(file)), file).toBe(false);
    const pkg = JSON.parse(read('products/admin/ui/package.json')) as { exports?: Record<string, string> };
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/authority/[[...path]]/route']).toBeUndefined();
  });

  it('pins GET authority and the three POST operations on every public holding host', () => {
    expect(checkedIn.holdingPaths).toContainEqual({ method: 'GET', path: 'authority' });
    expect(checkedIn.holdingPaths).toContainEqual({ method: 'POST', path: 'authority/appointments' });
    expect(checkedIn.holdingPaths).toContainEqual({ method: 'POST', path: 'authority/flows' });
    expect(checkedIn.holdingPaths).toContainEqual({ method: 'POST', path: 'authority/decisions' });
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/authority`;
      expect(nativeApiPath(environment, base, hostname, 'GET'), `${hostname} GET ${base}`).toBe(true);
      expect(nativeApiPath(environment, `${base}/appointments`, hostname, 'POST'), `${hostname} POST ${base}/appointments`).toBe(true);
      expect(nativeApiPath(environment, `${base}/flows`, hostname, 'POST'), `${hostname} POST ${base}/flows`).toBe(true);
      expect(nativeApiPath(environment, `${base}/decisions`, hostname, 'POST'), `${hostname} POST ${base}/decisions`).toBe(true);
      expect(nativeApiPath(environment, base, hostname, 'POST'), `${hostname} POST ${base}`).toBe(false);
      expect(nativeApiPath(environment, `${base}/appointments`, hostname, 'GET'), `${hostname} GET ${base}/appointments`).toBe(false);
      expect(nativeApiPath(environment, base, 'unregistered.example.test', 'GET')).toBe(false);
    }
    const [first, second] = holdingHosts;
    if (!first || !second) throw new Error('two holding hosts required');
    expect(nativeApiPath(environment, `/api/v1/holdings/${first.holdingSlug}/authority`, second.hostname, 'GET')).toBe(false);
  });

  it('keeps the exact native catch-all routes and mount', () => {
    const composition = read('platform/composition/src/private_development_api.rs');
    expect(composition).toContain('"/api/v1/holdings/{holding_slug}/authority"');
    expect(composition).toContain('"/api/v1/holdings/{holding_slug}/authority/{*path}"');
    expect(composition).toContain('authority_catch_all_router(');
    expect(composition).toContain('PgAuthorityCatchAll');
    expect(composition).toContain('handle_catch_all');
  });

  it('pins owner dispatch parity against the retained TS contract', () => {
    const domain = read('modules/organization/server/src/domain/native_r3_authority.rs');
    for (const key of ['classify_catch_all', '"appointments"', '"flows"', '"decisions"', 'ORIGIN_FORBIDDEN', 'IDEMPOTENCY_KEY_REQUIRED', 'Authority operation not found.'])
      expect(domain, key).toContain(key);
    const overview = read('modules/organization/server/src/adapters/native_r3_authority.rs');
    expect(overview).toContain('authority_seats');
    expect(overview).toContain('private, no-store');
  });
});
