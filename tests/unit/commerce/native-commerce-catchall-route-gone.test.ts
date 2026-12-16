import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Route-gone spec for the register family
// /api/v1/holdings/{holdingSlug}/commerce/{...path} (L03, routes[37] in
// docs/status/next-api-route-retirement.json). The TS catch-all handler,
// its 3 app re-exports, the workplace package export and the apps'
// globals.css @source lines are deleted; every subpath is served by a
// mounted native Rust router behind the private-development gate and a
// gateway pin (see commerce-route-branches.test.ts for branch-level
// ownership). Retained waiver: linked purchase order saves fail closed
// with COMMERCE_ORDER_HANDOFF_UNAVAILABLE until the Records/Procurement
// handoff port is wired in composition (was TS saveOrder execution);
// command-plan/lock-plan remain plan-only R2 endpoints by design.
const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const handlerPath =
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/commerce/[...path]/route.ts';
const gate = read('platform/composition/src/private_development_api.rs');
const pins = (
  JSON.parse(read('scripts/local/native-api-paths.json')) as {
    holdingPaths: { method: string; path: string }[];
  }
).holdingPaths;
const pin = (method: string, path: string) =>
  expect(pins, `${method} ${path}`).toContainEqual({ method, path });

describe('commerce catch-all route gone (native-owned)', () => {
  it('deletes the handler, the 3 app re-exports, the package export and globals refs', () => {
    const files = [
      handlerPath,
      'apps/sales/src/app/api/v1/holdings/[holdingSlug]/commerce/[...path]/route.ts',
      'apps/supply/src/app/api/v1/holdings/[holdingSlug]/commerce/[...path]/route.ts',
      'apps/finance/src/app/api/v1/holdings/[holdingSlug]/commerce/[...path]/route.ts',
    ];
    for (const file of files) expect(existsSync(resolve(root, file)), file).toBe(false);
    const pkg = JSON.parse(read('platform/workplace/package.json')) as {
      exports: Record<string, string>;
    };
    expect(pkg.exports).not.toHaveProperty(
      './routes/api/v1/holdings/[holdingSlug]/commerce/[...path]/route',
    );
    for (const app of ['sales', 'supply', 'finance']) {
      expect(read(`apps/${app}/src/app/globals.css`), app).not.toContain(
        'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/commerce/[...path]/route.ts',
      );
    }
  });

  it('mounts every native family router in composition', () => {
    for (const mount of [
      'commerce_masters_http_router(',
      'commerce_invoicing_http_router(',
      'commerce_returns_http_router(',
      'commerce_receipt_http_router_with_origin_policy(',
      'commerce_order_http_router',
      'commerce_overview_http_router(',
      'commerce_pricing_http_router(',
      'commerce_pricing_commands_http_router(',
      'commerce_notifications_http_router(',
      'commerce_reads::commerce_overview_backend(',
      'commerce_reads::commerce_pricing_backend(',
      'PricingCommandsBackend::new(',
      'NotificationsBackend::new(',
    ]) {
      expect(gate, mount).toContain(mount);
    }
  });

  it('pins every subpath at the gateway, including the former pin debt', () => {
    for (const sub of ['products', 'parties', 'warehouses']) {
      pin('POST', `commerce/${sub}`);
      pin('POST', `commerce/${sub}/{id}`);
    }
    pin('POST', 'commerce/fulfillments/{id}/invoice');
    pin('GET', 'commerce/reorder-policies');
    pin('POST', 'commerce/reorder-policies');
    pin('POST', 'commerce/reorder-policies/{id}/{action}');
    pin('GET', 'commerce/editor-options');
    pin('GET', 'commerce/pending-quotations');
    pin('GET', 'commerce/quality-receipt-origin');
    pin('POST', 'commerce/command-plan');
    pin('POST', 'commerce/lock-plan');
    pin('POST', 'commerce/invoices/{id}/settle');
    pin('POST', 'commerce/fulfillments/{id}/returns');
    pin('POST', 'commerce/returns/{id}/approve');
    pin('POST', 'commerce/returns/{id}/reject');
    pin('POST', 'commerce/returns/{id}/complete');
    pin('POST', 'commerce/purchase-orders/{id}/goods-receipts');
    pin('POST', 'commerce/orders');
    pin('POST', 'commerce/orders/{id}');
    pin('POST', 'commerce/orders/{id}/fulfill');
    pin('POST', 'commerce/orders/{id}/transition');
    pin('POST', 'commerce/orders/{id}/reservations');
    pin('GET', 'commerce');
    pin('GET', 'commerce/pricing');
    pin('POST', 'commerce/pricing');
    pin('POST', 'commerce/pricing/{id}/edit');
    pin('POST', 'commerce/pricing/{id}');
    pin('POST', 'commerce/fulfillments/{id}/notify');
    pin('POST', 'commerce/customer-notifications/settings');
    pin('POST', 'commerce/customer-notifications/{id}/reconcile');
    pin('POST', 'commerce/customer-notifications/{id}/retry');
  });

  it('keeps the linked-purchase handoff fail-closed as the recorded waiver', () => {
    const http = read('modules/commerce/server/src/adapters/order_http.rs');
    expect(http).toContain('const KEYS: [&str; 14]');
    expect(http).toContain('parse_sales_delivery(');
    expect(http).not.toContain('fulfill_facts');
    expect(http).not.toContain('receive_purchase');
    expect(read('modules/commerce/server/src/application/order.rs')).toContain(
      'purchase_handoff_unavailable',
    );
    const receipt = read('modules/commerce/server/src/adapters/receipt_http.rs');
    expect(receipt).toContain(
      '"/api/v1/holdings/{holding_slug}/commerce/purchase-orders/{order_id}/goods-receipts"',
    );
  });
});
