import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the entry-[144] deletion stamp: the TS handler is gone;
// native Rust owns GET pos/startup at its exact path.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const handler =
  'modules/pos/ui/src/routes/api/v1/holdings/[holdingSlug]/pos/startup/route.ts';
const appCopy =
  'apps/pos/src/app/api/v1/holdings/[holdingSlug]/pos/startup/route.ts';

describe('pos startup route gone (native-owned)', () => {
  it('deletes the shared handler and the pos app re-export', () => {
    expect(existsSync(resolve(root, handler)), handler).toBe(false);
    expect(existsSync(resolve(root, appCopy)), appCopy).toBe(false);
  });

  it('keeps the exact-path router, the composition session bind, and the GET pin', () => {
    expect(
      read('modules/pos/server/src/adapters/startup_http.rs'),
    ).toContain('"/api/v1/holdings/{holding_slug}/pos/startup"');
    expect(read('platform/composition/src/pos_startup_session.rs')).toContain(
      'StartupSessionAdapter',
    );
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('pos_startup_targets');
    expect(mounts).toContain('pos_startup_router(');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    expect(
      gateway.holdingPaths.filter((e) => e.path === 'pos/startup'),
    ).toEqual([{ method: 'GET', path: 'pos/startup' }]);
  });

  it('deletes the TS startup catch-all controller and app re-export ([143])', () => {
    for (const file of [
      'modules/pos/ui/src/routes/api/v1/holdings/[holdingSlug]/pos/startup/[...path]/route.ts',
      'apps/pos/src/app/api/v1/holdings/[holdingSlug]/pos/startup/[...path]/route.ts',
    ])
      expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('mounts the seven startup commands behind the Finance money port ([143])', () => {
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('pos_startup_command_targets');
    expect(mounts).toContain('pos_startup_commands_router(');
    expect(mounts).toContain('FinanceProductMoneyAdapter');
    expect(read('modules/pos/server/src/adapters/startup_commands_pg.rs')).not.toContain(
      'POS_STARTUP_PRODUCT_UNAVAILABLE',
    );
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const action of ['charts', 'accounts', 'periods', 'rates', 'mapping', 'products', 'warehouses'])
      expect(gateway.holdingPaths).toContainEqual({ method: 'POST', path: `pos/startup/${action}` });
  });
});
