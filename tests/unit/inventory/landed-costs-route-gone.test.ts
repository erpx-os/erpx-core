import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/landed-costs/[[...path]]/route.ts';
const retired = [
  `products/supply/ui/src/routes/${suffix}`,
  `apps/supply/src/app/${suffix}`,
];
const detailHandler =
  'modules/inventory/server/src/adapters/native_landed_cost_detail/http.rs';
const commandHandler = 'platform/composition/src/inventory_owner_commands_http.rs';
const gateway = 'platform/composition/src/private_development_api.rs';

describe('landed-costs route is retired native transport', () => {
  it('has no Next route and no app re-export for landed-costs', () => {
    expect(retired).toHaveLength(2);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('serves GET detail from the exact native inventory router', () => {
    const http = read(detailHandler);
    expect(http).toContain('.route(READ_PATH, get(read))');
    expect(
      read('modules/inventory/server/src/adapters/native_landed_cost_detail/domain.rs'),
    ).toContain('"/api/v1/holdings/{holding_slug}/landed-costs/{id}"');
    expect(http).toContain('LANDED_COST_NOT_FOUND');
    expect(http).toContain('private, no-store');
  });

  it('serves POST create/action from the mounted inventory command router', () => {
    const http = read(commandHandler);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/landed-costs"');
    expect(http).toContain('post(post_landed_cost_create');
    expect(http).toContain('post(post_landed_cost_transition');
  });

  it('mounts the detail router and gates GET landed-costs/{id} to Holding audiences', () => {
    const gate = read(gateway);
    expect(gate).toContain('native_landed_cost_detail::router');
    expect(gate).toContain('landed_cost_detail_targets');
    expect(gate).toContain('"landed-costs", id');
    expect(gate).toContain('state.policy.audience(host).is_some()');
  });

  it('keeps no dangling package export for the deleted route', () => {
    expect(read('products/supply/ui/package.json')).not.toContain('landed-costs/[[...path]]/route":');
  });
});
