import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * W216 route-gone pins for the supplier-promise write path.
 *
 * The TypeScript writer (`recordSupplierPromise`) is deleted. The mutation
 * executes only in the native Rust command route
 * (`supplier_promise_command_http`, POST
 * `/api/v1/holdings/{holding_slug}/supplier-promises/{order_id}`), reached
 * from TypeScript only through the native transport client
 * (`native-supplier-promise-history.ts`). There is no live native-server
 * harness in this TS integration lane, so writer behaviour is covered by
 * the Rust PostgreSQL suites
 * (`rust-supplier-promise-command-postgres.test.rs`,
 * `rust-supplier-promise-staged-composition-postgres.test.rs`,
 * `rust-supplier-promise-detail-postgres.test.rs`) and the transport unit
 * tests (`native-supplier-promise-history-transport.test.ts`,
 * `supplier-promises-route-gone.test.ts`). Retained TS reads
 * (`supplierPromiseDetail`/`supplierPromiseWork`) stay read-only.
 */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/supplier-promises/[id]/route.ts';

describe('supplier-promises write path is retired to the native POST route', () => {
  it('exports no TypeScript promise writer', () => {
    const pub = read('modules/procurement/server/src/public/supplier-promises.ts');
    expect(pub).not.toContain('recordSupplierPromise');
    expect(pub).toContain('supplierPromiseDetail');
    expect(pub).toContain('supplierPromiseWork');
    expect(read('modules/procurement/server/src/adapters/supplier-promises.ts')).not.toContain('export const recordSupplierPromise');
    expect(read('modules/procurement/server/src/application/supplier-promises.ts')).not.toContain('async record(');
    expect(read('modules/procurement/server/src/domain/supplier-promises.ts')).not.toContain('supplierPromiseSchema');
    expect(read('modules/procurement/server/src/domain/supplier-promises.ts')).not.toContain('preparePromiseLines');
  });

  it('has no Next supplier-promises route', () => {
    for (const file of [
      `products/supply/ui/src/routes/${suffix}`,
      `apps/supply/src/app/${suffix}`,
    ]) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('serves the write only from the mounted native command router', () => {
    const http = read('modules/procurement/server/src/adapters/supplier_promise_command_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/supplier-promises/{order_id}"');
    expect(http).toContain('get(read_detail).post(record_promise)');
    expect(http).toContain('"COMMAND_KEY_REQUIRED"');
    expect(read('platform/composition/src/private_development_api.rs')).toContain(
      'supplier_promise_command_http_router(procurement_command_targets)',
    );
  });

  it('reaches the native POST route only through the native transport client', () => {
    const transport = read('modules/procurement/ui/src/public/native-supplier-promise-history.ts');
    expect(transport).toContain('supplier-promises/${encodeURIComponent(orderId)}');
    expect(transport).toContain('idempotency-key');
    expect(transport).toContain('supplier-promise-${key}');
  });
});
