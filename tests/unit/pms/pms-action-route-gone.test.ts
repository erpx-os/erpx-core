import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const file = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
const read = (p: string) => readFileSync(file(p), 'utf8');
const gone = [
  'modules/pms/ui/src/routes/api/v1/holdings/[holdingSlug]/pms/[action]/route.ts',
  'apps/pms/src/app/api/v1/holdings/[holdingSlug]/pms/[action]/route.ts',
];

// L10 delete.l10.pms-action: the TS staff booking-search catch-all and its
// apps/pms re-export were deleted in 58df9092d5; the Rust pms_http ingress
// owns POST pms/{availability|quote} behind the gateway holding pins.
describe('L10 pms [action] route-gone (native-owned)', () => {
  it('deletes the TS handler, the app re-export, and the package export', () => {
    for (const f of gone) expect(existsSync(file(f)), f).toBe(false);
    const pkg = JSON.parse(read('modules/pms/ui/package.json')) as {
      exports?: Record<string, string>;
    };
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/pms/[action]/route']).toBeUndefined();
  });

  it('pins POST pms/availability and pms/quote on every holding host only', () => {
    const cfg = loadNativeApiPaths(file('scripts/local/native-api-paths.json'));
    expect(cfg.holdingPaths).toContainEqual({ method: 'POST', path: 'pms/availability' });
    expect(cfg.holdingPaths).toContainEqual({ method: 'POST', path: 'pms/quote' });
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/pms`;
      for (const action of ['availability', 'quote']) {
        expect(nativeApiPath(env, `${base}/${action}`, hostname, 'POST'), `${hostname} POST ${action}`).toBe(true);
        expect(nativeApiPath(env, `${base}/${action}`, hostname, 'GET'), `${hostname} GET ${action}`).toBe(false);
      }
      expect(nativeApiPath(env, `${base}/unknown-action`, hostname, 'POST')).toBe(false);
      expect(nativeApiPath(env, `${base}/availability`, 'unregistered.example.test', 'POST')).toBe(false);
    }
  });

  it('keeps the exact Rust route, action guard, and composition mount', () => {
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('pub fn pms_http_router');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/{action}"');
    expect(http).toContain('post(staff_booking_search_command)');
    expect(http).toContain('pub fn parse_staff_booking_search_command');
    expect(http).toContain('if action != "availability" && action != "quote"');
    const backend = read('platform/composition/src/pms.rs');
    expect(backend).toContain('fn staff_booking_search');
    expect(backend).toContain('staff_booking_search_on_postgres');
    expect(read('platform/composition/src/private_development_api.rs')).toContain('pms_http_router(');
  });

  it('rewires booking-flow staff search to the gateway-native Holding base', () => {
    const flow = read('modules/pms/ui/src/components/booking-flow.tsx');
    expect(flow).toContain('`${staffApiBase(staff.base)}/availability`');
    expect(flow).toContain('`${staffApiBase(staff.base)}/quote`');
  });
});
