// Register [140]: TS handler deleted; native Rust owns
// GET|POST pos/initial-physical-stock at its exact subtree.
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const handler =
  'modules/pos/ui/src/routes/api/v1/holdings/[holdingSlug]/pos/initial-physical-stock/[[...path]]/route.ts';
const appCopy =
  'apps/pos/src/app/api/v1/holdings/[holdingSlug]/pos/initial-physical-stock/[[...path]]/route.ts';

describe('pos initial physical stock route gone (native-owned)', () => {
  it('deletes the shared handler and the pos app re-export', () => {
    expect(existsSync(resolve(root, handler)), handler).toBe(false);
    expect(existsSync(resolve(root, appCopy)), appCopy).toBe(false);
  });

  it('keeps the POS-path router, the composition backend, and the six pins', () => {
    expect(
      read('modules/pos/server/src/adapters/initial_physical_stock_http.rs'),
    ).toContain('/pos/initial-physical-stock/{*path}');
    expect(read('platform/composition/src/pos_initial_stock.rs')).toContain(
      'PosInitialStockBackend',
    );
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('pos_initial_stock_targets');
    expect(mounts).toContain('pos_initial_stock_router(');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const pin of [
      { method: 'GET', path: 'pos/initial-physical-stock' },
      { method: 'GET', path: 'pos/initial-physical-stock/{id}' },
      { method: 'GET', path: 'pos/initial-physical-stock/{id}/flow' },
      { method: 'POST', path: 'pos/initial-physical-stock' },
      { method: 'POST', path: 'pos/initial-physical-stock/{id}/flow' },
      { method: 'POST', path: 'pos/initial-physical-stock/{id}/{action}' },
    ])
      expect(gateway.holdingPaths).toContainEqual(pin);
  });

  it('retires the overlapping r3 detail mount and rewires POS commands to the POS path', () => {
    expect(read('platform/composition/src/native_lane_mounts.rs')).not.toContain(
      'native_r3_initial_stock_detail::router_for_holdings',
    );
    const client = read(
      'modules/inventory/ui/src/lib/pos-initial-physical-stock-count-command.ts',
    );
    expect(client).toContain('pos/initial-physical-stock');
    expect(client).not.toContain('stock-counts/initial-physical');
  });
});
