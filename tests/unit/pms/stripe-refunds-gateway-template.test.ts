import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const read = (file: string) =>
  readFileSync(fileURLToPath(new URL(`../../../${file}`, import.meta.url)), 'utf8');

const cfg = loadNativeApiPaths(
  fileURLToPath(new URL('../../../scripts/local/native-api-paths.json', import.meta.url)),
);
const env = {
  NODE_ENV: 'test' as const,
  ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths,
};

describe('PMS stripe-refunds gateway template (OC216 residual)', () => {
  it('pins exactly one POST template entry and no GET entry', () => {
    const hits = (cfg.holdingPaths ?? []).filter((e) => e.path === 'pms/stripe-refunds');
    expect(hits).toEqual([{ method: 'POST', path: 'pms/stripe-refunds' }]);
  });

  it('pins the mounted Rust route in pms_http_router', () => {
    expect(read('modules/pms/server/src/adapters/pms_http.rs')).toContain(
      '"/api/v1/holdings/{holding_slug}/pms/stripe-refunds",\n            post(stripe_refund_command)',
    );
    expect(read('platform/composition/src/private_development_api.rs')).toContain(
      'erpx_pms_server::public::pms_http::pms_http_router(pms_targets)',
    );
  });

  it('routes POST on every registered Holding and nothing else', () => {
    for (const { hostname, holdingSlug } of holdingHosts) {
      const url = `/api/v1/holdings/${holdingSlug}/pms/stripe-refunds`;
      expect(nativeApiPath(env, url, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(env, url, hostname, 'GET'), hostname).toBe(false);
    }
    expect(
      nativeApiPath(env, '/api/v1/holdings/acme/pms/stripe-refunds', 'unregistered.example.test', 'POST'),
    ).toBe(false);
  });
});
