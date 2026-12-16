import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const retired = [
  'products/people/ui/src/routes/api/v1/holdings/[holdingSlug]/people/explorer-detail/route.ts',
  'apps/people/src/app/api/v1/holdings/[holdingSlug]/people/explorer-detail/route.ts',
  'tests/integration/people_payroll/people-explorer-history.test.ts',
  'modules/people-payroll/server/src/adapters/native_r3_explorer_detail/http.rs',
  'modules/people-payroll/server/src/public/native_r3_explorer_detail.rs',
];

// impl.r15w13.explorer-detail: TS handler + app re-export deleted; the Rust
// native_r3_people_explorer_detail router owns GET people/explorer-detail
// behind the existing gateway pin, mounted per-Holding in PDA with the
// canonical destination-links response layer. The duplicate sibling
// native_r3_explorer_detail implementation is deleted (kept module wins).
describe('people explorer-detail is retired native transport', () => {
  it('has no Next route, app re-export, history test, or sibling duplicate', () => {
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
    const pkg = JSON.parse(read('products/people/ui/package.json')) as {
      exports?: Record<string, string>;
    };
    expect(
      pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/people/explorer-detail/route'],
    ).toBeUndefined();
    for (const mod of [
      'modules/people-payroll/server/src/adapters/mod.rs',
      'modules/people-payroll/server/src/public/mod.rs',
    ]) {
      expect(read(mod), mod).not.toContain('mod native_r3_explorer_detail;');
      expect(read(mod), mod).toContain('native_r3_people_explorer_detail');
    }
  });

  it('serves GET from the exact native axum route with parity codes', () => {
    const adapters = read('modules/people-payroll/server/src/adapters/native_r3_people_explorer_detail.rs');
    expect(adapters).toContain('"/api/v1/holdings/{holding_slug}/people/explorer-detail"');
    expect(adapters).toContain('INVALID_EXPLORER_SELECTION');
    const domain = read('modules/people-payroll/server/src/domain/native_r3_people_explorer_detail.rs');
    expect(domain).toContain('EXPLORER_ITEM_NOT_FOUND');
    expect(domain).toContain('EXPLORER_TAB_FORBIDDEN');
    expect(domain).toContain('people_explorer_tabs');
  });

  it('mounts per-Holding in PDA with bounded bindings and canonical layer', () => {
    const pda = read('platform/composition/src/private_development_api.rs');
    expect(pda).toContain('native_r3_people_explorer_detail');
    expect(pda).toContain('bounded_people_explorer_ports');
    expect(pda).toContain('people_explorer_bindings::explorer_bindings');
    expect(pda).toContain('canonical_public_booking_response');
    const bindings = read('platform/composition/src/people_explorer_bindings.rs');
    for (const symbol of [
      'PgPeopleCorePorts',
      'list_brand_profiles',
      'handle_authority_overview',
      'purchased_accesses',
      'organization_overview',
    ]) {
      expect(bindings, symbol).toContain(symbol);
    }
  });

  it('keeps the GET gateway holdingPath on every registered Holding', () => {
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json'));
    const entries = new Set(
      gateway.holdingPaths.map(
        ({ method, path }: { method: string; path: string }) => `${method} ${path}`,
      ),
    );
    expect(entries.has('GET people/explorer-detail')).toBe(true);
    const env = {
      NODE_ENV: 'test' as const,
      ERPX_DEV_NATIVE_PATHS: holdingHosts
        .map(
          ({ hostname, holdingSlug }) =>
            `${hostname}|GET|/api/v1/holdings/${holdingSlug}/people/explorer-detail`,
        )
        .join(','),
      ERPX_DEV_NATIVE_REWRITES: '',
    };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const url = `/api/v1/holdings/${holdingSlug}/people/explorer-detail`;
      expect(nativeApiPath(env, url, hostname, 'GET'), `${hostname} GET`).toBe(true);
      expect(nativeApiPath(env, url, hostname, 'POST'), `${hostname} POST`).toBe(false);
      expect(nativeApiPath(env, url, hostname, 'DELETE'), `${hostname} DELETE`).toBe(false);
      expect(nativeApiPath(env, url, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });
});
