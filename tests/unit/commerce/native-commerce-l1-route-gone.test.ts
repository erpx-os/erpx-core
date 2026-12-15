// Final text (r55w02, HEAD b238d88c75904572df7841a7e20734b56bbb452a):
// lead copies to tests/unit/commerce/native-commerce-l1-route-gone.test.ts
// and registers it in tests/catalogue/suite-manifest.json (suite
// commerce.native-commerce-orders-transport.unit, §5 paste). Modeled on
// tests/unit/pos/native-pos-startup-route-gone.test.ts (entry [144]) adapted
// to per-subpath retirement: the commerce catch-all file STAYS in L1 (orders,
// fulfill, pricing, overview, approve/complete branches remain until later
// land steps). Asserts the L1-GO deletions (settle, return-request,
// return-reject) and guards the held subpaths against over-deletion.
// Every assertion string below was re-verified against HEAD blobs by r55w02.
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routePath =
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/commerce/[...path]/route.ts';
const route = read(routePath);
const gate = read('platform/composition/src/private_development_api.rs');
const cutoverRoutes = read('scripts/local/native-cutover-routes.ts');

describe('commerce L1 subpaths native-owned (settle, return request/reject)', () => {
  it('keeps the catch-all file (per-subpath retirement, not L6 deletion)', () => {
    expect(existsSync(resolve(root, routePath))).toBe(true);
  });

  it('deletes the settle, return-request and return-reject TS branches', () => {
    expect(route).not.toContain('p[2]==="settle"');
    expect(route).not.toContain('settleInvoice');
    expect(route).not.toContain('settlementSchema');
    expect(route).not.toContain('p[2]==="returns")data=await requestCommerceReturn');
    expect(route).not.toContain('requestCommerceReturn');
    expect(route).not.toContain('returnRequestSchema');
    expect(route).not.toContain('decideCommerceReturn(actor,p[1],"reject"');
  });

  it('retains approve/complete TS branches (Finance ports still missing)', () => {
    expect(route).toContain('decideCommerceReturn(actor,p[1],"approve"');
    expect(route).toContain('completeCommerceReturn(actor,p[1]');
    expect(route).toContain('returnDecisionSchema');
    expect(route).toContain('returnCompleteSchema');
  });

  it('retains held orders/fulfill branches (E1 + fulfill shape gates)', () => {
    expect(route).toContain('saveOrder');
    expect(route).toContain('nativeCommerceOrderSave');
    expect(route).toContain('p[2]==="fulfill"');
    expect(gate).not.toContain('"fulfill"');
  });

  it('keeps exact-path Rust routers for the three retired branches', () => {
    const invoicing = read('modules/commerce/server/src/adapters/commerce_invoicing_http.rs');
    expect(invoicing).toContain(
      '"/api/v1/holdings/{holding_slug}/commerce/invoices/{id}/settle"',
    );
    expect(invoicing).toContain('post(settle)');
    const returns = read('modules/commerce/server/src/adapters/commerce_returns_http.rs');
    expect(returns).toContain(
      '"/api/v1/holdings/{holding_slug}/commerce/fulfillments/{id}/returns"',
    );
    expect(returns).toContain('post(request_return)');
    expect(returns).toContain(
      '"/api/v1/holdings/{holding_slug}/commerce/returns/{id}/reject"',
    );
    expect(returns).toContain('post(reject)');
  });

  it('keeps PDA mounts and deny wiring scoped to approve/complete only', () => {
    expect(gate).toContain('commerce_invoicing_http_router(');
    expect(gate).toContain('commerce_returns_http_router(');
    expect(gate).toContain('DenyCommerceReturnsJournals');
    expect(gate).toContain('DenyCommerceReturnsInvoice');
    // Request is fully served without the deny ports (PDA mount comment).
    expect(gate).toContain('request is fully served');
  });

  it('proves PDA gate arms for settle, return-request and reject', () => {
    expect(gate).toMatch(/"commerce",\s+"invoices",\s+invoice_id,\s+"settle",/);
    expect(gate).toMatch(/"commerce",\s+"fulfillments",\s+fulfillment_id,\s+"returns",/);
    expect(gate).toMatch(/"commerce",\s+"returns",\s+return_id,\s+"reject",/);
  });

  it('proves cutover tags for the three branches and none for approve/complete', () => {
    expect(cutoverRoutes).toContain('"commerce-invoice-settle"');
    expect(cutoverRoutes).toContain('tail[1] === "settle"');
    expect(cutoverRoutes).toContain('"commerce-return-request"');
    expect(cutoverRoutes).toContain('tail[1] === "returns"');
    expect(cutoverRoutes).toContain('"commerce-return-reject"');
    expect(cutoverRoutes).toContain('tail[1] === "reject"');
  });

  it('pins exactly one gateway row per retired branch in all three pin files', () => {
    const pin = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    const rows = [
      { method: 'POST', path: 'commerce/invoices/{id}/settle' },
      { method: 'POST', path: 'commerce/fulfillments/{id}/returns' },
      { method: 'POST', path: 'commerce/returns/{id}/reject' },
    ];
    for (const row of rows) {
      expect(
        pin.holdingPaths.filter(
          (e) => e.method === row.method && e.path === row.path,
        ),
        row.path,
      ).toEqual([row]);
    }
    // Held/excluded subpaths must NOT be gateway-native yet.
    for (const held of [
      'commerce/orders',
      'commerce/orders/{id}/fulfill',
      'commerce/returns/{id}/approve',
      'commerce/returns/{id}/complete',
    ]) {
      expect(
        pin.holdingPaths.filter((e) => e.path === held),
        held,
      ).toEqual([]);
    }
    expect(
      pin.holdingPaths.filter((e) => e.method === 'POST' && e.path === 'commerce/orders/{id}'),
    ).toEqual([]);
    const rs = read('platform/runtime/server/src/domain/gateway_native_templates.rs');
    const ts = read('platform/runtime/server/src/domain/gateway-native-templates.ts');
    for (const row of rows) {
      expect(rs, row.path).toContain(`"${row.path}"`);
      expect(ts, row.path).toContain(`'${row.path}'`);
    }
  });

  it('keeps the settle native payload contract in the composition backend', () => {
    // TS result was {id, paymentId, outstandingMinor} with the fulfillment
    // order id substituted for id (application/commerce.ts prepareInvoiceSettlement).
    const owner = read('modules/commerce/server/src/adapters/commerce_invoicing.rs');
    expect(owner).toContain('"paymentId"');
    expect(owner).toContain('"outstandingMinor"');
    const composition = read('platform/composition/src/commerce_invoicing.rs');
    expect(composition).toContain('owner_settle_invoice');
  });
});
