import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const file = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
const read = (p: string) => readFileSync(file(p), 'utf8');
const gone = [
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/pms/route.ts',
  'apps/pms/src/app/api/v1/holdings/[holdingSlug]/pms/route.ts',
  'apps/finance/src/app/api/v1/holdings/[holdingSlug]/pms/route.ts',
];

// impl.r12i18.pms-views: the TS bare workspace handler and its app
// re-exports are deleted; the Rust pms_http ingress owns GET/POST on the
// bare /pms path behind the gateway holding pins. Provider/stripe authority
// ops fail closed at composition (PMS_PROVIDER_AUTHORITY); the 18
// NotYetNative operations fail closed 503 until their family lanes land.
describe('pms bare route-gone (native-owned)', () => {
  it('deletes the TS handler, app re-exports, package export, and css sources', () => {
    for (const f of gone) expect(existsSync(file(f)), f).toBe(false);
    const pkg = JSON.parse(read('platform/workplace/package.json')) as {
      exports?: Record<string, string>;
    };
    expect(
      pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/pms/route'],
    ).toBeUndefined();
    for (const css of ['apps/pms/src/app/globals.css', 'apps/finance/src/app/globals.css']) {
      expect(read(css), css).not.toContain('[holdingSlug]/pms/route.ts');
    }
  });

  it('pins GET and POST pms on every holding host only', () => {
    const cfg = loadNativeApiPaths(file('scripts/local/native-api-paths.json'));
    expect(cfg.holdingPaths).toContainEqual({ method: 'GET', path: 'pms' });
    expect(cfg.holdingPaths).toContainEqual({ method: 'POST', path: 'pms' });
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/pms`;
      expect(nativeApiPath(env, base, hostname, 'GET'), `${hostname} GET pms`).toBe(true);
      expect(nativeApiPath(env, base, hostname, 'POST'), `${hostname} POST pms`).toBe(true);
      expect(nativeApiPath(env, base, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });

  it('keeps the exact Rust routes and composition dispatch', () => {
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('pub fn pms_http_router');
    const backend = read('platform/composition/src/pms.rs');
    expect(backend).toContain('fn workspace_command');
    expect(backend).toContain('PMS_PROVIDER_AUTHORITY');
    expect(backend).toContain('PMS_UNKNOWN_OPERATION');
    expect(backend).toContain('decode_cashier_command');
    expect(backend).toContain('decode_records_command');
    expect(backend).toContain('read_pms_workspace');
  });
});
