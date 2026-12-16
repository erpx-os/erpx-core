import { existsSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const from = (path: string) => new URL(`../../../${path}`, import.meta.url);
const text = (path: string) => readFileSync(from(path), 'utf8');

const shared = 'products/supply/ui/src/routes/api/v1/holdings/[holdingSlug]/supplier-promises/[id]/route.ts';
const appExports = [
  'apps/supply/src/app/api/v1/holdings/[holdingSlug]/supplier-promises/[id]/route.ts',
];
const nativeRouter = 'modules/procurement/server/src/adapters/supplier_promise_command_http.rs';
const nativeHttpTest = 'tests/unit/procurement/rust-supplier-promise-detail-http.test.rs';

describe('nextapi L03: GET supplier-promises/{id} runs native only', () => {
  it('the shared Next route is deleted (native is the only handler)', () => {
    expect(existsSync(from(shared))).toBe(false);
  });

  it('every app re-export is deleted with the shared route', () => {
    for (const file of appExports) {
      expect(existsSync(from(file))).toBe(false);
    }
  });

  it('native command router serves GET on the exact public path and executes real SQL', () => {
    const source = text(nativeRouter);
    expect(source).toContain('/api/v1/holdings/{holding_slug}/supplier-promises/{order_id}');
    expect(source).toMatch(/get\(read_detail\)\.post\(record_promise\)/);
    const httpTest = text(nativeHttpTest);
    expect(httpTest).toContain('supplier_promise_command_http_router');
    expect(httpTest).toMatch(/\bdata\b/);
  });
});
