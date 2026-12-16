// Register [41]: TS catch-all deleted; native Rust owns
// GET|POST production/initial-physical-stock at its exact subtree.
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const handler =
  'modules/manufacturing/ui/src/routes/api/v1/holdings/[holdingSlug]/production/initial-physical-stock/[[...path]]/route.ts';
const appCopy =
  'apps/manufacturing/src/app/api/v1/holdings/[holdingSlug]/production/initial-physical-stock/[[...path]]/route.ts';

describe('production initial physical stock route gone (native-owned)', () => {
  it('deletes the shared handler and the manufacturing app re-export', () => {
    expect(existsSync(resolve(root, handler)), handler).toBe(false);
    expect(existsSync(resolve(root, appCopy)), appCopy).toBe(false);
  });

  it('keeps the owner router, the composition backend, and the eight pins', () => {
    expect(
      read('modules/manufacturing/server/src/adapters/production_subtrees_http.rs'),
    ).toContain('/production/initial-physical-stock');
    expect(read('modules/manufacturing/server/src/adapters/production_subtrees_http.rs')).toContain(
      'initial_stock_router',
    );
    expect(read('platform/composition/src/manufacturing_initial_stock.rs')).toContain(
      'InitialStockBackend',
    );
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('manufacturing_initial_stock_targets');
    expect(mounts).toContain('initial_stock_router(');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const pin of [
      { method: 'GET', path: 'production/initial-physical-stock' },
      { method: 'GET', path: 'production/initial-physical-stock/{id}' },
      { method: 'GET', path: 'production/initial-physical-stock/{id}/flow' },
      { method: 'POST', path: 'production/initial-physical-stock' },
      { method: 'POST', path: 'production/initial-physical-stock/masters/products' },
      { method: 'POST', path: 'production/initial-physical-stock/masters/warehouses' },
      { method: 'POST', path: 'production/initial-physical-stock/{id}/flow' },
      { method: 'POST', path: 'production/initial-physical-stock/{id}/{action}' },
    ]) {
      expect(gateway.holdingPaths, JSON.stringify(pin)).toContainEqual(pin);
    }
  });

  it('keeps the browser client on the production resource (no rewire owed)', () => {
    const client = read(
      'modules/inventory/ui/src/lib/manufacturing-initial-physical-stock-count-command.ts',
    );
    expect(client).toContain('production/initial-physical-stock');
    expect(client).not.toContain('stock-counts/initial-physical');
  });
});
