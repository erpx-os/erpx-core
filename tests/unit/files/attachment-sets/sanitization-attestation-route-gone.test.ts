import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../../scripts/local/native-api-proxy';

const root = resolve(__dirname, '../../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix =
  'api/v1/holdings/[holdingSlug]/attachment-sets/[setId]/sanitization-attestation/route.ts';
const apps = [
  'admin', 'assets', 'compat', 'finance', 'launcher', 'learn', 'legal', 'manufacturing',
  'people', 'pms', 'pos', 'projects', 'recruit', 'sales', 'service', 'supply', 'support',
] as const;
const retired = [
  `platform/workplace/src/routes/${suffix}`,
  ...apps.map(app => `apps/${app}/src/app/${suffix}`),
];

describe('sanitization attestation is retired native transport (L04)', () => {
  it('has no Next route and no app re-export for the attestation POST', () => {
    expect(retired).toHaveLength(18);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('serves the attestation POST from the exact native axum route', () => {
    const http = read('modules/files/server/src/adapters/native_r3_attestation.rs');
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/attachment-sets/{set_id}/sanitization-attestation"',
    );
    expect(http).toContain('post(attest)');
    const mounts = read('platform/composition/src/native_lane_mounts.rs');
    expect(mounts).toContain('attestation_r3::mount');
  });

  it('pins the attestation POST in the native gateway paths', () => {
    const pin = JSON.parse(
      read('scripts/local/native-api-paths.json'),
    ) as { holdingPaths: { method: string; path: string }[] };
    expect(pin.holdingPaths).toContainEqual({
      method: 'POST',
      path: 'attachment-sets/{setId}/sanitization-attestation',
    });
  });

  it('planned gateway entry matches every registered Holding without a rewrite', () => {
    const gateway = {
      NODE_ENV: 'test' as const,
      ERPX_DEV_NATIVE_PATHS: holdingHosts
        .map(
          ({ hostname, holdingSlug }) =>
            `${hostname}|POST|/api/v1/holdings/${holdingSlug}/attachment-sets/{setId}/sanitization-attestation`,
        )
        .join(','),
      ERPX_DEV_NATIVE_REWRITES: '',
    };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const path = `/api/v1/holdings/${holdingSlug}/attachment-sets/set-1/sanitization-attestation`;
      expect(nativeApiPath(gateway, path, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, path, hostname, 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, path, 'unregistered.example.test', 'POST')).toBe(false);
    }
  });
});
