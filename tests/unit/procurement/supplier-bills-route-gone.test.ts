import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/supplier-bills/[id]/route.ts';
const retired = [
  `products/supply/ui/src/routes/${suffix}`,
  `apps/supply/src/app/${suffix}`,
];
const handler = 'modules/procurement/server/src/adapters/supplier_bill_id_http.rs';
const gateway = 'platform/composition/src/private_development_api.rs';

describe('supplier-bills/{id} is retired native transport', () => {
  it('has no Next route and no app re-export for the supplier-bill detail/decide shell', () => {
    expect(retired).toHaveLength(2);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('serves GET detail and POST decide from the exact native procurement router', () => {
    const http = read(handler);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/supplier-bills/{id}"');
    expect(http).toContain('get(read_detail).post(decide_bill)');
    expect(http).toContain('"ORIGIN_FORBIDDEN"');
    expect(http).toContain('"COMMAND_KEY_REQUIRED"');
    expect(http).toContain('"SUPPLIER_BILL_NOT_FOUND"');
  });

  it('mounts the native router and gates GET|POST to registered Holding audiences', () => {
    const gate = read(gateway);
    expect(gate).toContain('supplier_bill_id_http_router(procurement_bill_id_targets)');
    expect(gate).toContain('"supplier-bills"');
    expect(gate).toContain('state.policy.audience(host).is_some()');
    expect(read('platform/composition/src/procurement.rs')).toContain('SupplierBillDetailHttpBackend');
  });

  it('keeps no dangling package export for the deleted route', () => {
    expect(read('products/supply/ui/package.json')).not.toContain('supplier-bills/[id]/route":');
  });
});
