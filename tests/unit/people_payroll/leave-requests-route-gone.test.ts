import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffixes = [
  'leave-requests/route.ts',
  'leave-requests/preview/route.ts',
  'leave-requests/[id]/route.ts',
  'leave-requests/[id]/transition/route.ts',
  'leave-requests/[id]/cancellation-review/route.ts',
  'leave-requests/[id]/approve/route.ts',
];
const retired = suffixes.flatMap(suffix => [
  `platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/${suffix}`,
  `apps/launcher/src/app/api/v1/holdings/[holdingSlug]/${suffix}`,
  `apps/people/src/app/api/v1/holdings/[holdingSlug]/${suffix}`,
]);
const combos = [
  ['GET', 'leave-requests'],
  ['POST', 'leave-requests'],
  ['POST', 'leave-requests/preview'],
  ['GET', 'leave-requests/{id}'],
  ['PATCH', 'leave-requests/{id}'],
  ['POST', 'leave-requests/{id}/transition'],
  ['POST', 'leave-requests/{id}/cancellation-review'],
  ['POST', 'leave-requests/{id}/approve'],
] as const;

describe('leave-requests is retired native transport', () => {
  it('has no Next route or app re-export for the six leave-request paths', () => {
    expect(retired).toHaveLength(18);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('serves every path and method from the exact native axum routes', () => {
    const http = read('modules/people-payroll/server/src/adapters/native_r3_leave_requests/http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/leave-requests"');
    expect(http).toContain('routing::get(list).post(create)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/leave-requests/preview"');
    expect(http).toContain('routing::post(preview)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/leave-requests/{id}"');
    expect(http).toContain('routing::get(detail).patch(edit)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/leave-requests/{id}/transition"');
    expect(http).toContain('routing::post(transition)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/leave-requests/{id}/cancellation-review"');
    expect(http).toContain('routing::post(cancellation_review)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/leave-requests/{id}/approve"');
    expect(http).toContain('routing::post(approve)');
    const mounts = read('platform/composition/src/native_lane_mounts.rs');
    expect(mounts).toContain('leave_r3::mount(router, config, pools)');
    const leave = read('platform/composition/src/leave_r3.rs');
    expect(leave).toContain('pg_leave_requests_backend_authorized_with_workflow_and_evidence_bind');
    expect(leave).toContain('WorkflowLeaveApprovalPort');
  });

  it('keeps the eight gateway holdingPaths covering every method', () => {
    const gateway: { holdingPaths: { method: string; path: string }[] } = JSON.parse(read('scripts/local/native-api-paths.json'));
    const entries = new Set(gateway.holdingPaths.map(({ method, path }) => `${method} ${path}`));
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
        const url = `/api/v1/holdings/${holdingSlug}/${path.replace('{id}', 'leave-1')}`;
        expect(nativeApiPath(gateway, url, hostname, method), `${method} ${url}`).toBe(true);
        expect(nativeApiPath(gateway, url, hostname, 'DELETE'), `${method} ${url}`).toBe(false);
        expect(nativeApiPath(gateway, url, 'unregistered.example.test', method), `${method} ${url}`).toBe(false);
      }
    }
  });
});
