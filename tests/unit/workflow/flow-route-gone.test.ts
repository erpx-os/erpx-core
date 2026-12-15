import { describe, expect, it } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

// Route-gone + native-payload pins for
// GET|POST /api/v1/holdings/{holdingSlug}/flows/{kind}/{id}
// (retirement register lane L16, handler platform/workplace flows route).
// The TS-absence case stays red until the lead deletes the handler, its
// two app re-exports and the workplace package export (REPORT r16w06).
const repoFile = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
const read = (p: string) => readFileSync(repoFile(p), 'utf8');
const checkedIn = loadNativeApiPaths(repoFile('scripts/local/native-api-paths.json'));
const environment = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(checkedIn, holdingHosts).paths };

const handler = 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/flows/[kind]/[id]/route.ts';
const consumers = [
  'apps/supply/src/app/api/v1/holdings/[holdingSlug]/flows/[kind]/[id]/route.ts',
  'apps/finance/src/app/api/v1/holdings/[holdingSlug]/flows/[kind]/[id]/route.ts',
];
const exportKey = './routes/api/v1/holdings/[holdingSlug]/flows/[kind]/[id]/route';

describe('flows/{kind}/{id} route-gone (workflow native-owned)', () => {
  it('deletes the TS handler, both app consumers, and the package export', () => {
    for (const file of [handler, ...consumers]) expect(existsSync(repoFile(file)), file).toBe(false);
    const pkg = JSON.parse(read('platform/workplace/package.json')) as { exports?: Record<string, string> };
    expect(pkg.exports?.[exportKey]).toBeUndefined();
  });

  it('pins GET and POST flows/{kind}/{id} on every public holding host and no other method', () => {
    expect(checkedIn.holdingPaths).toContainEqual({ method: 'GET', path: 'flows/{kind}/{id}' });
    expect(checkedIn.holdingPaths).toContainEqual({ method: 'POST', path: 'flows/{kind}/{id}' });
    for (const { hostname, holdingSlug } of holdingHosts) {
      const path = `/api/v1/holdings/${holdingSlug}/flows/order/ord-1`;
      for (const method of ['GET', 'POST'] as const)
        expect(nativeApiPath(environment, path, hostname, method), `${hostname} ${method} ${path}`).toBe(true);
      for (const method of ['PUT', 'PATCH', 'DELETE'] as const)
        expect(nativeApiPath(environment, path, hostname, method), `${hostname} ${method} ${path}`).toBe(false);
      expect(nativeApiPath(environment, path, 'unregistered.example.test', 'GET')).toBe(false);
    }
    const [first, second] = holdingHosts;
    if (!first || !second) throw new Error('two holding hosts required');
    expect(nativeApiPath(environment, `/api/v1/holdings/${first.holdingSlug}/flows/order/ord-1`, second.hostname, 'POST')).toBe(false);
  });

  it('keeps the exact native route, composition mount, and eleven-kind contract', () => {
    const owner = read('modules/workflow/server/src/adapters/flow_http.rs');
    expect(owner).toContain('"/api/v1/holdings/{holding_slug}/flows/{kind}/{id}"');
    expect(owner).toContain('get(resolve_flow).post(assign_flow)');
    const composition = read('platform/composition/src/private_development_api.rs');
    expect(composition).toContain('erpx_workflow_server::public::flow_http::flow_http_router(flow_http_targets)');
    expect(composition).toContain('PgFlowHttpBackend::new(');
    const kinds = read('modules/workflow/server/src/domain/routing_attention.rs');
    for (const kind of ['expense', 'leave', 'staff_task', 'request', 'stock_count', 'transfer', 'order', 'invoice', 'journal', 'payroll', 'record'])
      expect(kinds, kind).toContain(`"${kind}"`);
    const backend = read('modules/workflow/server/src/adapters/flow_http_postgres.rs');
    for (const branch of ['FlowKind::StockCount', 'FlowKind::Journal', 'FlowKind::Invoice'])
      expect(backend, branch).toContain(branch);
    expect(backend).toContain('resolve_special');
    expect(backend).toContain('assign_special');
  });
});
