import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const file = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
const read = (p: string) => readFileSync(file(p), 'utf8');
const gone = 'modules/sales/ui/src/routes/api/v1/holdings/[holdingSlug]/customer-followups/route.ts';

describe('L07 customer-followups route-gone (native-owned)', () => {
  it('deletes the TS handler and its package export', () => {
    expect(existsSync(file(gone)), gone).toBe(false);
    const pkg = JSON.parse(read('modules/sales/ui/package.json')) as { exports?: Record<string, string> };
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/customer-followups/route']).toBeUndefined();
  });

  it('pins GET/POST customer-followups and POST by id on every holding host', () => {
    const cfg = loadNativeApiPaths(file('scripts/local/native-api-paths.json'));
    expect(cfg.holdingPaths).toContainEqual({ method: 'GET', path: 'customer-followups' });
    expect(cfg.holdingPaths).toContainEqual({ method: 'POST', path: 'customer-followups' });
    expect(cfg.holdingPaths).toContainEqual({ method: 'POST', path: 'customer-followups/{id}' });
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/customer-followups`;
      expect(nativeApiPath(env, base, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, base, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/followup-1`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, base, hostname, 'DELETE')).toBe(false);
      expect(nativeApiPath(env, base, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });

  it('keeps the exact Rust routes and composition mounts', () => {
    const followups = read('modules/sales/server/src/adapters/followups_http.rs');
    expect(followups).toContain('pub fn customer_followups_router');
    expect(followups).toContain('"/api/v1/holdings/{holding_slug}/customer-followups"');
    expect(followups).toContain('"/api/v1/holdings/{holding_slug}/customer-followups/{followup_id}"');
    const api = read('platform/composition/src/private_development_api.rs');
    expect(api).toContain('native_r3_followup_workspace::router_for_holdings(');
    expect(api).toContain('sales_followups::router(');
  });
});
