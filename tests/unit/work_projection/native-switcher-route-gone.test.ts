import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const apps = ['admin','assets','finance','launcher','learn','legal','manufacturing','people','pms','pos','projects','recruit','sales','service','supply','support'];
const routes = [
  ...apps.map((app) => `apps/${app}/src/app/api/v1/account/switcher-context/route.ts`),
  ...apps.map((app) => `apps/${app}/src/app/api/v1/account/role-selection/route.ts`),
];

describe('account switcher routes gone (native-owned)', () => {
  it('deletes every app switcher-context and role-selection route copy', () => {
    expect(routes).toHaveLength(32);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('keeps native switcher router, mount and gateway pins', () => {
    const http = read('modules/work-projection/server/src/adapters/account_switcher_http.rs');
    expect(http).toContain('.route("/api/v1/account/switcher-context", get(context_handler))');
    expect(http).toContain('.route("/api/v1/account/role-selection", post(select_role_handler))');
    const mounts = read('platform/composition/src/private_development_api.rs');
    expect(mounts).toContain('account_switcher_router(');
    const gateway = read('scripts/local/native-api-paths.json');
    for (const host of ['acme.jesadakorn.com','northstar.jesadakorn.com','erpx-internal.jesadakorn.com','admin.jesadakorn.com','ezze-dev.jesadakorn.com']) {
      expect(gateway).toContain(`"host": "${host}"`);
    }
    expect(gateway.match(/"path": "\/api\/v1\/account\/switcher-context"/g)).toHaveLength(5);
    expect(gateway.match(/"path": "\/api\/v1\/account\/role-selection"/g)).toHaveLength(5);
  });
});
