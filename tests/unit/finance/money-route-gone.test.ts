import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/money/[[...path]]/route.ts';
const apps = [
  'recruit',
  'launcher',
  'learn',
  'sales',
  'projects',
  'admin',
  'pms',
  'manufacturing',
  'supply',
  'pos',
  'support',
  'people',
  'finance',
  'service',
  'legal',
  'assets',
];
const retired = [
  `platform/workplace/src/routes/${suffix}`,
  ...apps.map((app) => `apps/${app}/src/app/${suffix}`),
];
const moneyHttp = 'modules/finance/server/src/adapters/finance_money_http.rs';
const composition = 'platform/composition/src/private_development_api.rs';
const gatewayPaths = 'scripts/local/native-api-paths.json';

describe('holdings money route is retired native transport', () => {
  it('has no Next route and no app re-export for money', () => {
    expect(retired).toHaveLength(17);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('serves GET root/subpath and POST branches from the exact native money router', () => {
    const http = read(moneyHttp);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/money"');
    expect(http).toContain('get(money_root_get).post(money_root_post)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/money/{*rest}"');
    expect(http).toContain('get(money_rest_get).post(money_rest_post)');
    expect(http).toContain('Money resource not found.');
    expect(http).toContain('IDEMPOTENCY_KEY_REQUIRED');
    expect(http).toContain('StatusCode::CREATED');
  });

  it('mounts the money router in composition with the journal backend', () => {
    const gate = read(composition);
    expect(gate).toContain('finance_money_targets');
    expect(gate).toContain('FinanceMoneyBackend::new');
    expect(gate).toContain('finance_money_http_router_with_origin_policy');
  });

  it('keeps the five gateway pins for the live money subpaths', () => {
    const gateway = read(gatewayPaths);
    expect(gateway).toContain('"path": "money"');
    expect(gateway).toContain('"path": "money/preference"');
    expect(gateway).toContain('"path": "money/convert"');
    expect(gateway).toContain('"path": "money/rates"');
    expect(gateway).toContain('"path": "money/scales"');
  });

  it('keeps no dangling package export for the deleted route', () => {
    expect(read('platform/workplace/package.json')).not.toContain('money/[[...path]]/route":');
  });

  it('keeps the internal TS money adapter for non-HTTP callers', () => {
    expect(
      existsSync(resolve(root, 'modules/finance/server/src/adapters/company-money.ts')),
    ).toBe(true);
  });
});
