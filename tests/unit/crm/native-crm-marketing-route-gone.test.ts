import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the idx122 deletion commit (post-envelope-wrap smoke):
// the TS handler is gone; native Rust owns the route and wraps every
// report in {data} like the retired handler did. Mirrors
// tests/unit/ecommerce/native-ecommerce-route-gone.test.ts.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const handler =
  'modules/sales/ui/src/routes/api/v1/holdings/[holdingSlug]/reports/crm-marketing/route.ts';
const appCopies = [
  'apps/sales/src/app/api/v1/holdings/[holdingSlug]/reports/crm-marketing/route.ts',
  'apps/compat/src/app/api/v1/holdings/[holdingSlug]/reports/crm-marketing/route.ts',
];

describe('crm-marketing route gone (native-owned)', () => {
  it('deletes the shared handler and never had app copies', () => {
    expect(existsSync(resolve(root, handler)), handler).toBe(false);
    for (const file of appCopies) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('removes the sales-ui package export for the handler', () => {
    const pkg = JSON.parse(read('modules/sales/ui/package.json')) as {
      exports: Record<string, string>;
    };
    expect(pkg.exports).not.toHaveProperty(
      './routes/api/v1/holdings/[holdingSlug]/reports/crm-marketing/route',
    );
  });

  it('keeps the native router, composition mount and gateway pin', () => {
    const http = read('modules/crm/server/src/adapters/crm_marketing_report_http.rs');
    expect(http).toContain('CRM_MARKETING_REPORT_PATH');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/reports/crm-marketing"');
    expect(http).toContain('json!({"data": value})');
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('crm_marketing_report_router(');
    expect(read('platform/composition/src/crm.rs')).toContain(
      'read_crm_marketing_report(connection',
    );
    const pg = read('modules/crm/server/src/adapters/crm_marketing_report_postgres.rs');
    expect(pg).toContain('read_sales_report');
    expect(pg).toContain('crm_marketing_analytics');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    expect(gateway.holdingPaths).toContainEqual({ method: 'GET', path: 'reports/crm-marketing' });
    expect(gateway.holdingPaths).toContainEqual({ method: 'GET', path: 'reports/sales-crm' });
    expect(
      gateway.holdingPaths.filter((e) => e.path === 'reports/crm-marketing'),
    ).toHaveLength(1);
    expect(
      gateway.holdingPaths.filter((e) => e.path === 'reports/sales-crm'),
    ).toHaveLength(1);
  });

  it('keeps retained boundaries intact', () => {
    expect(read('modules/sales/ui/src/public/native-crm-report.ts')).toContain('nativeCrmReport');
    expect(read('modules/crm/server/src/public/crm-marketing-report.ts')).toContain(
      'crmAnalytics',
    );
  });
});
