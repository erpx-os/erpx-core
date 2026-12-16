import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/supplier-bills/route.ts';
const retired = [
  `products/supply/ui/src/routes/${suffix}`,
  `apps/supply/src/app/${suffix}`,
];

describe('supplier-bills exact path is retired native transport', () => {
  it('has no Next route and no app re-export for the workspace/capture shell', () => {
    expect(retired).toHaveLength(2);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
    expect(read('products/supply/ui/package.json')).not.toContain('supplier-bills/route":');
  });

  it('serves GET workspace and POST capture from the exact native routers', () => {
    const workspace = read('modules/procurement/server/src/adapters/native_r3_supplier_bill_workspace_http.rs');
    expect(workspace).toContain('"/api/v1/holdings/{holding_slug}/supplier-bills"');
    expect(workspace).toContain('get(read_workspace)');
    const command = read('modules/procurement/server/src/adapters/supplier_bill_command_http.rs');
    expect(command).toContain('"/api/v1/holdings/{holding_slug}/supplier-bills"');
    expect(command).toContain('"/api/v1/holdings/{holding_slug}/supplier-bills/capture"');
    expect(command).toContain('"COMMAND_KEY_REQUIRED"');
  });

  it('mounts both routers and pins the exact gateway paths', () => {
    const gate = read('platform/composition/src/private_development_api.rs');
    expect(gate).toContain('supplier_bill_workspace_router(procurement_bill_workspace_targets)');
    expect(gate).toContain('supplier_bill_command_http_router(procurement_bill_command_targets)');
    const pins = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    expect(pins.holdingPaths).toContainEqual({ method: 'GET', path: 'supplier-bills' });
    expect(pins.holdingPaths).toContainEqual({ method: 'POST', path: 'supplier-bills' });
  });
});
