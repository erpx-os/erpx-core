import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routePath = 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/commerce/[...path]/route.ts';
const gate = read('platform/composition/src/private_development_api.rs');
const orderHttp = read('modules/commerce/server/src/adapters/order_http.rs');
const orderDomain = read('modules/commerce/server/src/domain/order.rs');
const cutoverRoutes = read('scripts/local/native-cutover-routes.ts');
const pins = (
  JSON.parse(read('scripts/local/native-api-paths.json')) as {
    holdingPaths: { method: string; path: string }[];
  }
).holdingPaths;
const pin = (method: string, path: string) =>
  expect(pins, `${method} ${path}`).toContainEqual({ method, path });

// The Next catch-all is deleted: every former branch is owned by a
// mounted native router behind a commerce gate arm and a gateway pin.
// Branch-level specs (mounts/pins/files) live in
// native-commerce-catchall-route-gone.test.ts.
describe('commerce catch-all route branch ownership (native-owned)', () => {
  it('deletes the catch-all file entirely', () => {
    expect(existsSync(resolve(root, routePath))).toBe(false);
  });

  it('retires only the order transition branch, proven native-mounted and gated', () => {
    expect(orderHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/orders/{order_id}/transition"');
    expect(orderHttp).toContain('post(transition_handler)');
    expect(gate).toMatch(/"commerce",\s+"orders",\s+order_id,\s+"transition",/);
    // The general cutover wiring tags POST .../orders/{id}/transition for the
    // native handler, so the deleted Next branch stays deleted.
    expect(cutoverRoutes).toContain('"commerce-order-transition"');
    expect(cutoverRoutes).toContain('tail[1] === "transition"');
  });

  it('retires the order reservations branch, proven native-mounted and gated', () => {
    expect(orderHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/orders/{order_id}/reservations"');
    expect(orderHttp).toContain('post(reservation_handler)');
    expect(gate).toMatch(/"commerce",\s+"orders",\s+order_id,\s+"reservations",/);
    // The general cutover wiring tags POST .../orders/{id}/reservations for
    // the native handler, so the deleted Next branch stays deleted.
    expect(cutoverRoutes).toContain('"commerce-order-reservations"');
    expect(cutoverRoutes).toContain('tail[1] === "reservations"');
  });

  it('retires the sales-service-products branches, proven native-mounted and gated', () => {
    const http = read('modules/commerce/server/src/adapters/sales_service_products_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/commerce/sales-service-products"');
    expect(http).toContain('get(list).post(create)');
    expect(gate).toMatch(/"commerce",\s+"sales-service-products"/);
    expect(cutoverRoutes).toContain('segment === "sales-service-products"');
    expect(cutoverRoutes).toContain('"commerce-sales-service-products"');
    // Accepted Rust parity divergences (W21 §4): query strings are 422
    // COMMERCE_SALES_SERVICE_PRODUCTS_REQUEST_INVALID (TS 404), a present
    // Origin mismatch is 403 ORIGIN_FORBIDDEN on GET too (TS served GET),
    // and schema violations are 422 COMMERCE_SALES_SERVICE_PRODUCT_INVALID
    // (TS VALIDATION_FAILED).
    expect(http).toContain('"COMMERCE_SALES_SERVICE_PRODUCTS_REQUEST_INVALID"');
    expect(http).toContain('"Use the registered application origin."');
    expect(read('modules/commerce/server/src/domain/sales_service_products.rs')).toContain('"COMMERCE_SALES_SERVICE_PRODUCT_INVALID"');
  });

  it('retires the posting-setup family branches, proven native-mounted and gated', () => {
    const http = read('modules/commerce/server/src/adapters/posting_setup_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/commerce/posting-setup"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/commerce/sales-goods-posting-setup"');
    expect(http).toContain('get(get_posting).post(init_posting)');
    expect(http).toContain('get(get_sales_goods).post(init_sales_goods)');
    expect(gate).toMatch(/"commerce",\s+"posting-setup"/);
    expect(gate).toMatch(/"commerce",\s+"sales-goods-posting-setup"/);
    expect(cutoverRoutes).toContain('segment === "posting-setup"');
    expect(cutoverRoutes).toContain('"commerce-posting-setup"');
    // Accepted Rust parity divergences (OC39 §4): query strings are 422
    // COMMERCE_POSTING_SETUP_REQUEST_INVALID (TS ignored query), a present
    // Origin mismatch is 403 ORIGIN_FORBIDDEN on GET too (TS served GET),
    // and schema violations are 422 COMMERCE_POSTING_SETUP_INVALID /
    // SALES_GOODS_POSTING_SETUP_INVALID (TS VALIDATION_FAILED).
    expect(http).toContain('"COMMERCE_POSTING_SETUP_REQUEST_INVALID"');
    expect(http).toContain('"Use the registered application origin."');
    expect(read('modules/commerce/server/src/domain/posting_setup.rs')).toContain('"COMMERCE_POSTING_SETUP_INVALID"');
    expect(read('modules/commerce/server/src/domain/posting_setup.rs')).toContain('"SALES_GOODS_POSTING_SETUP_INVALID"');
  });

  it('repoints posting prerequisites and chart/account/period/rate creates + sales defaults to the native router, proven mounted and gated', () => {
    const http = read('modules/finance/server/src/adapters/native_r3_posting_prereq_http.rs');
    for (const path of [
      '"/api/v1/holdings/{holding_slug}/commerce/posting-setup/prerequisites"',
      '"/api/v1/holdings/{holding_slug}/commerce/posting-setup/charts"',
      '"/api/v1/holdings/{holding_slug}/commerce/posting-setup/accounts"',
      '"/api/v1/holdings/{holding_slug}/commerce/posting-setup/periods"',
      '"/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup"',
      '"/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/charts"',
      '"/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/accounts"',
      '"/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/periods"',
      '"/api/v1/holdings/{holding_slug}/commerce/posting-setup/rates"',
      '"/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/rates"',
      '"/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/defaults"',
      '"/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/defaults/{default_id}/decide"',
    ]) expect(http, path).toContain(path);
    expect(gate).toContain('posting_prerequisites_router');
  });

  it('owns the former TS GET reads natively: overview and pricing workspace', () => {
    const overview = read('modules/commerce/server/src/adapters/commerce_overview_http.rs');
    expect(overview).toContain('pub fn commerce_overview_http_router(');
    expect(overview).toContain('"/api/v1/holdings/{holding_slug}/commerce"');
    expect(read('modules/commerce/server/src/adapters/commerce_overview_backend.rs')).toContain('PgCommerceOverviewTx');
    expect(gate).toContain('commerce_overview_http_router(');
    pin('GET', 'commerce');
    const pricing = read('modules/commerce/server/src/adapters/commerce_pricing_http.rs');
    expect(pricing).toContain('pub fn commerce_pricing_http_router(');
    expect(pricing).toContain('"/api/v1/holdings/{holding_slug}/commerce/pricing"');
    expect(read('modules/commerce/server/src/adapters/commerce_pricing_backend.rs')).toContain('PgCommercePricingTx');
    expect(gate).toContain('commerce_pricing_http_router(');
    pin('GET', 'commerce/pricing');
  });

  it('owns the former TS delegates natively: pricing writes and notifications forward to Sales', () => {
    const pricingCommands = read(
      'modules/commerce/server/src/adapters/commerce_pricing_commands_http.rs',
    );
    expect(pricingCommands).toContain('pub fn commerce_pricing_commands_http_router(');
    expect(pricingCommands).toContain('"/api/v1/holdings/{holding_slug}/commerce/pricing/{id}/edit"');
    expect(gate).toContain('commerce_pricing_commands_http_router(');
    expect(gate).toContain('PricingCommandsBackend::new(');
    const notifications = read(
      'modules/commerce/server/src/adapters/commerce_notifications_http.rs',
    );
    expect(notifications).toContain('pub fn commerce_notifications_http_router(');
    expect(notifications).toContain(
      '"/api/v1/holdings/{holding_slug}/commerce/fulfillments/{id}/notify"',
    );
    expect(notifications).toContain(
      '"/api/v1/holdings/{holding_slug}/commerce/customer-notifications/settings"',
    );
    expect(gate).toContain('commerce_notifications_http_router(');
    expect(gate).toContain('NotificationsBackend::new(');
  });

  it('keeps POST orders native with the linked-purchase handoff fail-closed (recorded waiver)', () => {
    // The Rust create contract accepts the TS handoff fields (parse_save
    // whitelists 14 keys incl. requestId/rfqId), but execution fails
    // closed while any link is present: the Records/Procurement port is
    // not wired in composition. Waiver: linked saves return
    // COMMERCE_ORDER_HANDOFF_UNAVAILABLE instead of TS saveOrder.
    expect(orderHttp).toContain('post(save_create_handler)');
    expect(orderHttp).toContain('post(save_update_handler)');
    expect(orderHttp).toContain('const KEYS: [&str; 14]');
    expect(orderHttp).toContain('"requestId"');
    expect(orderHttp).toContain('"rfqId"');
    expect(orderDomain).toContain('request_id');
    expect(orderDomain).toContain('rfq_id');
    expect(orderDomain).toContain('has_purchase_link');
    expect(read('modules/commerce/server/src/application/order.rs')).toContain(
      'purchase_handoff_unavailable',
    );
  });

  it('accepts the Rust missing-order code after the TS 404 guard deletion', () => {
    // Former TS guard: 404 NOT_FOUND "Workflow action not found." for
    // every id. Rust detail (application order_detail -> domain
    // not_found): 404 ORDER_NOT_FOUND "Order not found in this
    // workspace." for a missing or foreign order. Status and envelope
    // match; code and message diverge (accepted at cutover).
    expect(orderDomain).toContain('"ORDER_NOT_FOUND"');
    expect(orderDomain).toContain('"Order not found in this workspace."');
    expect(orderHttp).toContain('get(detail_handler)');
  });

  it('owns fulfilment natively behind the fulfill gate arm', () => {
    expect(gate).toMatch(/"commerce",\s+"orders",\s+order_id,\s+"fulfill",/);
    // Native fulfill owns service + sales goods/mixed only; purchase
    // goods goes to the separate receipt route (no fulfill fold).
    expect(orderHttp).toContain('parse_sales_delivery(');
    expect(orderHttp).toContain('post(fulfill_handler)');
    expect(orderHttp).not.toContain('fulfill_facts');
    expect(orderHttp).not.toContain('receive_purchase');
  });

  it('leaves pending-quotations to the native handler and gateway cutover', () => {
    expect(orderHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/pending-quotations"');
    const cutover = read('scripts/local/native-cutover-routes.ts');
    expect(cutover).toContain('segment === "pending-quotations"');
    expect(cutover).toContain('"quotation-summary"');
  });

  it('planned gateway entries match every registered Holding without a rewrite', () => {
    const planned = (method: string, template: (slug: string) => string) =>
      holdingHosts.map(({ hostname, holdingSlug }) =>
        `${hostname}|${method}|${template(holdingSlug)}`).join(',');
    const gateway = {
      NODE_ENV: 'test' as const,
      ERPX_DEV_NATIVE_PATHS: [
        planned('POST', s => `/api/v1/holdings/${s}/commerce/orders/{orderId}/transition`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/orders/{orderId}/reservations`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/orders`),
        planned('GET', s => `/api/v1/holdings/${s}/commerce/orders/{orderId}`),
        planned('GET', s => `/api/v1/holdings/${s}/commerce/sales-service-products`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/sales-service-products`),
        planned('GET', s => `/api/v1/holdings/${s}/commerce/posting-setup`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/posting-setup`),
        planned('GET', s => `/api/v1/holdings/${s}/commerce/sales-goods-posting-setup`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/sales-goods-posting-setup`),
      ].join(','),
      ERPX_DEV_NATIVE_REWRITES: '',
    };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/commerce/orders/order-1`;
      expect(nativeApiPath(gateway, `${base}/transition`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `${base}/transition`, hostname, 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `${base}/reservations`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `${base}/reservations`, hostname, 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `${base}/reservations`, 'unregistered.example.test', 'POST'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/orders`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, base, hostname, 'GET'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `${base}/transition`, 'unregistered.example.test', 'POST'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/sales-service-products`, hostname, 'GET'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/sales-service-products`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/sales-service-products`, hostname, 'DELETE'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/sales-service-products`, 'unregistered.example.test', 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/posting-setup`, hostname, 'GET'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/posting-setup`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/sales-goods-posting-setup`, hostname, 'GET'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/sales-goods-posting-setup`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/posting-setup`, 'DELETE'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/posting-setup`, 'unregistered.example.test', 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/sales-goods-posting-setup`, 'unregistered.example.test', 'POST'), hostname).toBe(false);
    }
  });
});
