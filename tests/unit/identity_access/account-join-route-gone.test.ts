import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the r15w11 join cutover: POST /api/v1/join is native-owned
// in Rust (identity-access account_join_router over PgAccountJoinBackend,
// PDA-mounted for the account host behind the account_join boundary arm);
// the TS thin-forward handler, app copy and nativeAccountJoin bridge are
// gone.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('account join route is retired native', () => {
  it('has no Next handler, no app re-export and no bridge for join', () => {
    expect(existsSync(resolve(root, 'products/account/ui/src/routes/api/v1/join/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/account/src/app/api/v1/join/route.ts'))).toBe(false);
    expect(read('modules/identity-access/server/src/adapters/native-account-entry.ts')).not.toContain('nativeAccountJoin');
    expect(read('modules/identity-access/server/src/public/native-account-entry.ts')).not.toContain('nativeAccountJoin');
  });

  it('serves join from the owner router behind the PDA boundary', () => {
    const http = read('modules/identity-access/server/src/adapters/account_entry_http.rs');
    expect(http).toContain('pub fn account_join_router(');
    expect(http).toContain('"/api/v1/join"');
    const backend = read('modules/identity-access/server/src/adapters/account_join_postgres.rs');
    expect(backend).toContain('PgAccountJoinBackend');
    const mount = read('platform/composition/src/private_development_api.rs');
    expect(mount).toContain('account_join_router(');
    expect(mount).toContain('PgAccountJoinBackend::new(');
  });

  it('routes join to native by the exact gateway entry on the account host', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      platform: Array<{ host: string; method: string; path: string }>;
    };
    const pins = config.platform.filter((entry) => entry.path === '/api/v1/join');
    expect(pins).toEqual([
      { host: 'account-dev-erpx.jesadakorn.com', method: 'POST', path: '/api/v1/join' },
    ]);
  });

  it('keeps no dangling package export for the deleted route', () => {
    expect(read('products/account/ui/package.json')).not.toContain('routes/api/v1/join/route');
    expect(read('apps/account/src/app/globals.css')).not.toContain('api/v1/join/route.ts');
  });
});
