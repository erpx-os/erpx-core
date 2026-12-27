import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const file = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
const read = (p: string) => readFileSync(file(p), 'utf8');
const gone = 'modules/sales/ui/src/routes/api/v1/holdings/[holdingSlug]/customer-followups/route.ts';

describe('L07 customer-followups route-gone (native-owned)', () => {
  it('deletes the TS handler and its package export', () => {
    expect(existsSync(file(gone)), gone).toBe(false);
    const pkg = JSON.parse(read('modules/sales/ui/package.json')) as { exports?: Record<string, string> };
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/customer-followups/route']).toBeUndefined();
  });

  it('pins GET/POST customer-followups and POST by id on every holding host', () => {
    const cfg = loadNativeApiPaths(file('scripts/local/native-api-paths.json'));
    expect(cfg.holdingPaths).toContainEqual({ method: 'GET', path: 'customer-followups' });
    expect(cfg.holdingPaths).toContainEqual({ method: 'POST', path: 'customer-followups' });
    expect(cfg.holdingPaths).toContainEqual({ method: 'POST', path: 'customer-followups/{id}' });
    const env = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/customer-followups`;
      expect(nativeApiPath(env, base, hostname, 'GET')).toBe(true);
      expect(nativeApiPath(env, base, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, `${base}/followup-1`, hostname, 'POST')).toBe(true);
      expect(nativeApiPath(env, base, hostname, 'DELETE')).toBe(false);
      expect(nativeApiPath(env, base, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });

  it('deletes the retired followups TS chain and its sales-server exports', () => {
    for (const p of [
      'modules/sales/server/src/adapters/followups.ts',
      'modules/sales/server/src/application/followups.ts',
      'modules/sales/server/src/public/customer-followups.ts',
    ]) expect(existsSync(file(p)), p).toBe(false);
    expect(existsSync(file('modules/sales/server/src/domain/followups.ts'))).toBe(true);
    const pkg = JSON.parse(read('modules/sales/server/package.json')) as { exports?: Record<string, string> };
    expect(pkg.exports?.['./adapters/followups']).toBeUndefined();
    expect(pkg.exports?.['./application/followups']).toBeUndefined();
    expect(pkg.exports?.['./public/customer-followups']).toBeUndefined();
    expect(pkg.exports?.['./domain/followups']).toBe('./src/domain/followups.ts');
  });

  it('keeps the collection GET solely on the native_r3 workspace router (no duplicate)', () => {
    const followupsHttp = read('modules/sales/server/src/adapters/followups_http.rs');
    const strictClient = read('modules/sales/ui/src/public/native-sales-followups.ts');
    expect(followupsHttp).not.toContain('get(workspace_handler)');
    expect(followupsHttp).toContain('workspace_router_builds_without_duplicate_get_route');
    expect(strictClient).toContain('nativeCustomerFollowupWorkspaceRead');
    expect(strictClient).toContain("'x-erpx-context-user': actor.userId");
    expect(strictClient).toContain("transport('GET', url, headers, new Uint8Array()");
  });

  it('repoints the presenter detail read to the native by-id route', () => {
    const presenter = read('platform/workplace/src/routes/holdings/[holdingSlug]/_presenters/customer-followups/[id]/screen.tsx');
    const detailDomain = read('modules/sales/server/src/adapters/native_r3_followup_detail/domain.rs');
    const detailHttp = read('modules/sales/server/src/adapters/native_r3_followup_detail/http.rs');
    const strictClient = read('modules/sales/ui/src/public/native-sales-followups.ts');
    expect(presenter).not.toContain('customerFollowupDetail');
    expect(presenter).not.toContain('@erpx/sales-server/public/customer-followups');
    expect(presenter).toContain('nativeCustomerFollowupDetailRead(a,id,(await currentSession()).requestHeaders)');
    expect(strictClient).toContain('nativeCustomerFollowupDetailRead');
    expect(strictClient).toContain('client.detail(incoming, pageContext(actor), id, signal)');
    expect(detailDomain).toContain('pub const DETAIL_PATH: &str = "/api/v1/holdings/{holding_slug}/customer-followups/{followup_id}"');
    expect(detailHttp).toContain('.route(DETAIL_PATH, get(read))');
  });

  it('keeps the exact Rust routes and composition mounts', () => {
    const followups = read('modules/sales/server/src/adapters/followups_http.rs');
    expect(followups).toContain('pub fn customer_followups_router');
    expect(followups).toContain('"/api/v1/holdings/{holding_slug}/customer-followups"');
    expect(followups).toContain('"/api/v1/holdings/{holding_slug}/customer-followups/{followup_id}"');
    const api = read('platform/composition/src/private_development_api.rs');
    expect(api).toContain('native_r3_followup_workspace::router_for_holdings(');
    expect(api).toContain('native_r3_followup_detail::router_for_holdings(');
    expect(api).toContain('sales_followups::router(');
  });
});
