import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const retired = [
  'products/supply/ui/src/routes/api/v1/holdings/[holdingSlug]/procurement-rfqs/route.ts',
  'products/supply/ui/src/routes/api/v1/holdings/[holdingSlug]/procurement-rfqs/[id]/route.ts',
  'apps/supply/src/app/api/v1/holdings/[holdingSlug]/procurement-rfqs/route.ts',
  'apps/supply/src/app/api/v1/holdings/[holdingSlug]/procurement-rfqs/[id]/route.ts',
];
const handler = 'modules/procurement/server/src/adapters/native_r3_rfq_http.rs';
const gateway = 'scripts/local/native-api-paths.json';

describe('procurement-rfqs is retired native transport (W389 L03)', () => {
  it('has no Next route and no app re-export for list or detail', () => {
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('serves GET|POST workspace/detail from the exact native RFQ router', () => {
    const http = read(handler);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/procurement-rfqs"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/procurement-rfqs/{id}"');
    expect(http).toContain('get(workspace).post(create)');
    expect(http).toContain('get(detail).post(act)');
    expect(http).toContain('"ORIGIN_FORBIDDEN"');
    expect(http).toContain('"COMMAND_KEY_REQUIRED"');
    expect(http).toContain('{"data": self.data}');
  });

  it('mounts the native router in composition and gates all four methods', () => {
    const gate = read('platform/composition/src/private_development_api.rs');
    expect(gate).toContain('native_r3_rfq::rfq_router(rfq_targets)');
    const paths = read(gateway);
    expect(paths).toContain('"method": "GET",\n      "path": "procurement-rfqs"');
    expect(paths).toContain('"method": "POST",\n      "path": "procurement-rfqs"');
    expect(paths).toContain('"method": "GET",\n      "path": "procurement-rfqs/{id}"');
    expect(paths).toContain('"method": "POST",\n      "path": "procurement-rfqs/{id}"');
  });

  it('keeps no dangling package export for the deleted routes', () => {
    const pkg = read('products/supply/ui/package.json');
    expect(pkg).not.toContain('procurement-rfqs/route":');
    expect(pkg).not.toContain('procurement-rfqs/[id]/route":');
  });
});
