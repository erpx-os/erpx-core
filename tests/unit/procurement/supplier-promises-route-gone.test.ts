import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/supplier-promises/[id]/route.ts';
const retired = [
  `products/supply/ui/src/routes/${suffix}`,
  `apps/supply/src/app/${suffix}`,
];
const handler = 'modules/procurement/server/src/adapters/supplier_promise_command_http.rs';
const gateway = 'platform/composition/src/private_development_api.rs';

describe('supplier-promises command is retired native transport', () => {
  it('has no Next route and no app re-export for the supplier promise command', () => {
    expect(retired).toHaveLength(2);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('serves GET and POST from the exact native procurement router', () => {
    const http = read(handler);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/supplier-promises/{order_id}"');
    expect(http).toContain('get(read_detail).post(record_promise)');
    expect(http).toContain('fn require_origin(');
    expect(http).toContain('"ORIGIN_FORBIDDEN"');
    expect(http).toContain('"COMMAND_KEY_REQUIRED"');
  });

  it('keeps the browser {data} receipt the client validates', () => {
    const http = read(handler);
    expect(http).toContain('pub fn value(self) -> serde_json::Value');
    expect(http).toContain('{"data": self.data, "context": self.context}');
    expect(read('modules/procurement/ui/src/components/use-procurement-command.ts')).toContain(
      'result.data.id',
    );
  });

  it('gates GET|POST to registered Holding audiences and mounts the native router', () => {
    const gate = read(gateway);
    expect(gate).toContain('supplier_promise_command_http_router(procurement_command_targets)');
    expect(gate).toContain('"supplier-promises"');
    expect(gate).toContain('state.policy.audience(host).is_some()');
  });
});
