import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const retired = [
  'products/people/ui/src/routes/api/v1/holdings/[holdingSlug]/leave/admin/route.ts',
  'apps/people/src/app/api/v1/holdings/[holdingSlug]/leave/admin/route.ts',
];
const combos = [
  ['GET', 'leave/admin'],
  ['POST', 'leave/admin'],
] as const;

describe('leave-admin is retired native transport', () => {
  it('has no Next route or app re-export for leave/admin', () => {
    expect(retired).toHaveLength(2);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('serves GET and POST from the exact native axum route', () => {
    const http = read('modules/people-payroll/server/src/adapters/native_r3_leave_admin/http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/leave/admin"');
    expect(http).toContain('get(data).post(command)');
    const composition = read('platform/composition/src/leave_r3.rs');
    expect(composition).toContain('PgLeaveAdminCommand::new(pools[index + 1].clone())');
    expect(composition).not.toContain('UnavailableLeaveAdminCommand');
    const mounts = read('platform/composition/src/native_lane_mounts.rs');
    expect(mounts).toContain('leave_r3::mount(router, config, pools)');
  });

  it('keeps both gateway holdingPaths covering every method', () => {
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json'));
    const entries = new Set(gateway.holdingPaths.map(({ method, path }: { method: string; path: string }) => `${method} ${path}`));
    for (const [method, path] of combos) expect(entries.has(`${method} ${path}`), `${method} ${path}`).toBe(true);
  });

  it('gateway entry matches every registered Holding without a rewrite', () => {
    const gateway = {
      NODE_ENV: 'test' as const,
      ERPX_DEV_NATIVE_PATHS: holdingHosts
        .flatMap(({ hostname, holdingSlug }) =>
          combos.map(([method, path]) => `${hostname}|${method}|/api/v1/holdings/${holdingSlug}/${path}`),
        )
        .join(','),
      ERPX_DEV_NATIVE_REWRITES: '',
    };
    for (const { hostname, holdingSlug } of holdingHosts) {
      for (const [method, path] of combos) {
        const url = `/api/v1/holdings/${holdingSlug}/${path}`;
        expect(nativeApiPath(gateway, url, hostname, method), `${method} ${url}`).toBe(true);
        expect(nativeApiPath(gateway, url, hostname, 'DELETE'), `${method} ${url}`).toBe(false);
        expect(nativeApiPath(gateway, url, 'unregistered.example.test', method), `${method} ${url}`).toBe(false);
      }
    }
  });
});
