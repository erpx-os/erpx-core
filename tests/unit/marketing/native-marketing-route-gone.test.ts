
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the entry-[120] deletion stamp: the TS handler is
// gone; native Rust owns GET (workspace + ?id= detail) and the
// 7-command POST dispatch at the exact marketing path. Mirrors
// tests/unit/crm/native-crm-marketing-route-gone.test.ts.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const handler =
  'modules/sales/ui/src/routes/api/v1/holdings/[holdingSlug]/marketing/route.ts';
const appCopy =
  'apps/sales/src/app/api/v1/holdings/[holdingSlug]/marketing/route.ts';

describe('marketing route gone (native-owned)', () => {
  it('deletes the shared handler and the sales app re-export', () => {
    expect(existsSync(resolve(root, handler)), handler).toBe(false);
    expect(existsSync(resolve(root, appCopy)), appCopy).toBe(false);
  });

  it('removes the sales-ui package export for the handler', () => {
    const pkg = JSON.parse(read('modules/sales/ui/package.json')) as {
      exports: Record<string, string>;
    };
    expect(pkg.exports).not.toHaveProperty(
      './routes/api/v1/holdings/[holdingSlug]/marketing/route',
    );
  });

  it('keeps both exact-path routers, the composition bind/mount and both pins', () => {
    expect(
      read('modules/marketing/server/src/adapters/marketing_route_http.rs'),
    ).toContain('"/api/v1/holdings/{holding_slug}/marketing"');
    expect(
      read('modules/marketing/server/src/adapters/marketing_route_command_http.rs'),
    ).toContain('"/api/v1/holdings/{holding_slug}/marketing"');
    expect(read('platform/composition/src/marketing.rs')).toContain(
      'MarketingWorkspacePortsImpl',
    );
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('marketing_route_targets');
    expect(mounts).toContain('marketing_route_http_router(');
    expect(mounts).toContain('marketing_route_command_http_router(');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    expect(
      gateway.holdingPaths.filter((e) => e.path === 'marketing'),
    ).toEqual([
      { method: 'POST', path: 'marketing' },
      { method: 'GET', path: 'marketing' },
    ]);
  });

  it('keeps retained boundaries intact (waivers W4/W5)', () => {
    expect(read('modules/marketing/server/src/adapters/marketing.ts')).toContain(
      'marketingWorkspace',
    );
    expect(
      read('modules/marketing/ui/src/public/native-marketing-lead.ts'),
    ).toContain('nativeMarketingLeadDetail');
    expect(
      read('platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/marketing/screen.tsx'),
    ).toContain('marketingWorkspace');
  });
});
