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

describe('PMS subpath gateway templates (S0, register [38])', () => {
  it('pins bare pms GET/POST plus exactly one GET entry each for rooms and front-desk, nothing else', () => {
    const hits = (cfg.holdingPaths ?? []).filter((e) =>
      ['pms/rooms', 'pms/front-desk', 'pms'].includes(e.path));
    expect(hits).toEqual([
      { method: 'GET', path: 'pms' },
      { method: 'POST', path: 'pms' },
      { method: 'GET', path: 'pms/rooms' },
      { method: 'GET', path: 'pms/front-desk' },
    ]);
  });

  it('pins the mounted Rust routes in pms_http_router and the PDA merge', () => {
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('get(read_workspace).post(workspace_command)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/rooms", get(read_rooms)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/front-desk"');
    expect(http).toContain('get(read_front_desk)');
    expect(read('platform/composition/src/private_development_api.rs')).toContain(
      'erpx_pms_server::public::pms_http::pms_http_router(pms_targets)',
    );
  });

  it('routes bare pms GET/POST and subpath GET on every registered Holding and nothing else', () => {
    for (const { hostname, holdingSlug } of holdingHosts) {
      for (const sub of ['pms/rooms', 'pms/front-desk']) {
        const url = `/api/v1/holdings/${holdingSlug}/${sub}?property=property-1`;
        expect(nativeApiPath(env, url, hostname, 'GET'), hostname).toBe(true);
        expect(nativeApiPath(env, url, hostname, 'POST'), hostname).toBe(false);
        expect(nativeApiPath(env, url, hostname, 'HEAD'), hostname).toBe(false);
        expect(nativeApiPath(env, url, hostname, 'OPTIONS'), hostname).toBe(false);
      }
      const bare = `/api/v1/holdings/${holdingSlug}/pms?view=list&section=rooms`;
      expect(nativeApiPath(env, bare, hostname, 'GET'), hostname).toBe(true);
      expect(nativeApiPath(env, bare, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(env, bare, hostname, 'HEAD'), hostname).toBe(false);
      expect(nativeApiPath(env, bare, hostname, 'OPTIONS'), hostname).toBe(false);
    }
    expect(
      nativeApiPath(env, '/api/v1/holdings/acme/pms/rooms', 'unregistered.example.test', 'GET'),
    ).toBe(false);
  });
});
