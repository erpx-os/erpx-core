import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the r15w28 account work-context cutover: GET
// /api/v1/account/work-context is native-owned in Rust
// (identity-access owner backend behind account_work_context_router,
// composition-mounted in the private development API); the TS owner
// handler chain, the workplace route and the app re-exports are gone.
// Lead: copy this file to
// tests/unit/identity_access/account-work-context-route-gone.test.ts
// (root resolution walks up to the workspace root so the lane-local
// copy runs before the move as well.)

function findRoot(start: string): string {
  let dir = start;
  for (;;) {
    if (existsSync(resolve(dir, 'scripts/local/native-api-paths.json'))) return dir;
    const parent = dirname(dir);
    if (parent === dir) throw new Error(`workspace root not found from ${start}`);
    dir = parent;
  }
}

const root = findRoot(__dirname);
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('account work-context route is retired native', () => {
  it('has no TS owner handler, application or public re-export', () => {
    expect(existsSync(resolve(root, 'modules/identity-access/server/src/adapters/account-work-context.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/identity-access/server/src/application/account-work-context.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'modules/identity-access/server/src/public/account-work-context.ts'))).toBe(false);
  });

  it('keeps no dangling package export for the deleted handler chain', () => {
    expect(read('modules/identity-access/server/package.json')).not.toContain('account-work-context');
  });

  it('resolves the decision and cookie from the Rust owner backend', () => {
    const domain = read('modules/identity-access/server/src/domain/native_r3_account_work_context.rs');
    expect(domain).toContain('pub async fn resolve_work_context(');
    expect(domain).toContain('pub trait WorkContextPorts');
    expect(domain).toContain('"INVALID_WORKSPACE"');
    expect(domain).toContain('pub fn assignment_applies(');
    const adapter = read('modules/identity-access/server/src/adapters/native_r3_account_work_context.rs');
    expect(adapter).toContain('pub struct NativeAccountWorkContextBackend');
    expect(adapter).toContain('impl AccountWorkContextBackend for NativeAccountWorkContextBackend');
    expect(adapter).toContain('async fn company_cookie(');
    expect(adapter).toContain('WorkContextHoldingBinding');
  });

  it('mounts the work-context router behind the PDA boundary', () => {
    const mount = read('platform/composition/src/private_development_api.rs');
    expect(mount).toContain('account_work_context_router(');
    expect(mount).toContain('NativeAccountWorkContextBackend');
  });

  it('routes GET work-context to native by exact gateway entries', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      platform: Array<{ host: string; method: string; path: string }>;
    };
    const pins = config.platform.filter((entry) => entry.path === '/api/v1/account/work-context');
    expect(pins).toEqual(
      expect.arrayContaining([
        { host: 'account-dev-erpx.jesadakorn.com', method: 'GET', path: '/api/v1/account/work-context' },
        { host: 'acme.jesadakorn.com', method: 'GET', path: '/api/v1/account/work-context' },
        { host: 'northstar.jesadakorn.com', method: 'GET', path: '/api/v1/account/work-context' },
        { host: 'admin.jesadakorn.com', method: 'GET', path: '/api/v1/account/work-context' },
        { host: 'ezze-dev.jesadakorn.com', method: 'GET', path: '/api/v1/account/work-context' },
        { host: 'admin-dev-erpx.jesadakorn.com', method: 'GET', path: '/api/v1/account/work-context' },
      ]),
    );
    expect(pins.every((entry) => entry.method === 'GET')).toBe(true);
    // erpx-internal.jesadakorn.com is a generic-404 tombstone (ops/macos/holding-development.md:5).
    expect(pins.some((entry) => entry.host === 'erpx-internal.jesadakorn.com')).toBe(false);
  });

  it('has no Next route handler or app re-export for work-context', () => {
    expect(existsSync(resolve(root, 'platform/workplace/src/routes/api/v1/account/work-context/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/launcher/src/app/api/v1/account/work-context/route.ts'))).toBe(false);
  });
});
