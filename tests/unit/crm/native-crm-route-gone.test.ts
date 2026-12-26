import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the idx115 deletion commit (post-P0 wrap + P1 pin smoke):
// the TS crm handler is gone; native Rust owns GET+POST /crm and wraps
// lead/opportunity receipts in {data} like the retired handler did.
// Mirrors tests/unit/crm/native-crm-marketing-route-gone.test.ts.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const gone = [
  'modules/sales/ui/src/routes/api/v1/holdings/[holdingSlug]/crm/route.ts',
  'apps/sales/src/app/api/v1/holdings/[holdingSlug]/crm/route.ts',
  'modules/sales/ui/src/public/native-crm-command.ts',
  'modules/crm/server/src/adapters/native-guest-history.ts',
  'tests/unit/crm/native-crm-command-transport.test.ts',
];

describe('crm route gone (native-owned)', () => {
  it('deletes the shared handler, app bridge, sales-ui transport and guest-history bridge', () => {
    for (const file of gone) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('removes the sales-ui package exports and the guest-history re-export', () => {
    const pkg = JSON.parse(read('modules/sales/ui/package.json')) as {
      exports: Record<string, string>;
    };
    expect(pkg.exports).not.toHaveProperty('./public/native-crm-command');
    expect(pkg.exports).not.toHaveProperty(
      './routes/api/v1/holdings/[holdingSlug]/crm/route',
    );
    expect(read('modules/crm/server/src/public/crm-identities.ts')).not.toContain(
      'nativeGuestHistoryGet',
    );
  });

  it('keeps the native routers, composition mounts and gateway pins', () => {
    const getHttp = read('modules/crm/server/src/adapters/crm_route_http.rs');
    expect(getHttp).toContain('"/api/v1/holdings/{holding_slug}/crm"');
    expect(getHttp).toContain('get(read_crm_route)');
    const postHttp = read('modules/crm/server/src/adapters/crm_route_command_http.rs');
    expect(postHttp).toContain('serde_json::json!({"data": value})');
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('crm_route_http_router(');
    expect(mounts).toContain('crm_route_command_http_router(');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    expect(gateway.holdingPaths).toContainEqual({ method: 'GET', path: 'crm' });
    expect(gateway.holdingPaths).toContainEqual({ method: 'POST', path: 'crm' });
    expect(gateway.holdingPaths.filter((e) => e.path === 'crm')).toHaveLength(2);
    expect(gateway.holdingPaths).toContainEqual({ method: 'GET', path: 'crm/work' });
    expect(gateway.holdingPaths).toContainEqual({ method: 'GET', path: 'crm/case-events' });
  });

  it('keeps retained boundaries intact', () => {
    expect(read('modules/crm/server/src/adapters/native-crm-command.ts')).toContain(
      'CRM_NATIVE_COMMAND_UNAVAILABLE',
    );
    expect(read('modules/crm/server/src/public/crm-identities.ts')).toContain(
      'changeCRMIdentity',
    );
  });
});
