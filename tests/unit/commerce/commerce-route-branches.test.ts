import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routePath = 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/commerce/[...path]/route.ts';
const route = read(routePath);
const gate = read('platform/composition/src/private_development_api.rs');
const orderHttp = read('modules/commerce/server/src/adapters/order_http.rs');
const orderDomain = read('modules/commerce/server/src/domain/order.rs');
const cutoverRoutes = read('scripts/local/native-cutover-routes.ts');

// Subpaths the Next catch-all still owns. A token leaves this list only when
// its branch is deleted because the native handler, the composition mount
// and the private-development gate arm all cover the exact method + path.
const stillOwned = [

  // POST setup writes (TS owner functions). Supply/sales posting-setup
  // prerequisites views and chart/account/period/rate creates plus sales
  // defaults prepare/decide moved to the native posting-prerequisites
  // router. The posting-setup / sales-goods-posting-setup initialize
  // writes moved to the native posting-setup router (Slice B).
  // POST fulfilment, invoice, settlement and return writes (TS functions).
  // Settlement, return-request and return-reject moved to the native
  // invoicing/returns routers (gateway + gate + cutover). Approve/complete
  // stay in TS until the Finance journal/invoice ports land.
  'decideCommerceReturn', 'completeCommerceReturn',
  // POST native delegates owned by other modules. The Next branch is their
  // only browser transport, so it stays until a gateway arm replaces it.
];

describe('commerce catch-all route branch ownership', () => {
  it('keeps the catch-all file (no wholesale deletion)', () => {
    expect(existsSync(resolve(root, routePath))).toBe(true);
  });

  it('retires only the order transition branch, proven native-mounted and gated', () => {
    expect(route).not.toContain('p[2]==="transition"');
    expect(route).not.toContain('nativeCommerceOrderTransition');
    expect(route).not.toContain('nativeSalesConfirmedCancellation');
    expect(route).not.toContain('transitionSchema');
    expect(orderHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/orders/{order_id}/transition"');
    expect(orderHttp).toContain('post(transition_handler)');
    expect(gate).toMatch(/"commerce",\s+"orders",\s+order_id,\s+"transition",/);
    // The general cutover wiring tags POST .../orders/{id}/transition for the
    // native handler, so the deleted Next branch stays deleted.
    expect(cutoverRoutes).toContain('"commerce-order-transition"');
    expect(cutoverRoutes).toContain('tail[1] === "transition"');
  });

  it('retires the order reservations branch, proven native-mounted and gated', () => {
    expect(route).not.toContain('p[2]==="reservations"');
    expect(route).not.toContain('changeOrderReservation');
    expect(orderHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/orders/{order_id}/reservations"');
    expect(orderHttp).toContain('post(reservation_handler)');
    expect(gate).toMatch(/"commerce",\s+"orders",\s+order_id,\s+"reservations",/);
    // The general cutover wiring tags POST .../orders/{id}/reservations for
    // the native handler, so the deleted Next branch stays deleted.
    expect(cutoverRoutes).toContain('"commerce-order-reservations"');
    expect(cutoverRoutes).toContain('tail[1] === "reservations"');
  });

  it('retires the sales-service-products branches, proven native-mounted and gated', () => {
    expect(route).not.toContain('salesServiceProducts');
    expect(route).not.toContain('createSalesServiceProduct');
    expect(route).not.toContain('salesServiceProductSchema');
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
    expect(route).not.toContain('salesGoodsPostingSetup');
    expect(route).not.toContain('commercePostingSetup');
    expect(route).not.toContain('initializeCommercePostingSetup');
    expect(route).not.toContain('initializeSalesGoodsPostingSetup');
    expect(route).not.toContain('commercePostingSetupSchema');
    expect(route).not.toContain('salesGoodsPostingSetupSchema');
    // Finance-owned prerequisites rows were deleted from the TS proxy
    // (N102/OC794): the native posting_prerequisites_router owns them.
    expect(route).not.toContain('nativePostingPrerequisites');
    expect(route).not.toContain('ERPX_NATIVE_FINANCE_SETUP_CONFIG');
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

  it('retires the GET pricing-read and overview branches, proven native-mounted and gated', () => {
    expect(route).not.toContain('pricingWorkspace');
    expect(route).not.toContain('commerceOverview');
    const pricingHttp = read('modules/commerce/server/src/adapters/commerce_pricing_http.rs');
    expect(pricingHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/pricing"');
    expect(pricingHttp).toContain('get(workspace)');
    const overviewHttp = read('modules/commerce/server/src/adapters/commerce_overview_http.rs');
    expect(overviewHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce"');
    expect(overviewHttp).toContain('get(overview)');
    expect(gate).toMatch(/"commerce",\s+"pricing",/);
    expect(gate).toMatch(/"holdings",\s+slug,\s+"commerce",\s+\]/);
    expect(cutoverRoutes).toContain('"commerce-pricing-read"');
    expect(cutoverRoutes).toContain('segment === "pricing"');
    expect(cutoverRoutes).toContain('"commerce-overview"');
    expect(cutoverRoutes).toContain('segment === undefined');
    // Accepted Rust parity divergences: query strings are 422
    // COMMERCE_PRICING_REQUEST_INVALID / COMMERCE_OVERVIEW_REQUEST_INVALID
    // (TS GET ignored the query), a present Origin mismatch is 403
    // ORIGIN_FORBIDDEN on GET too (TS served GET), and unknown GET
    // commerce/{segment} fallthrough overview answers are now 404.
    expect(pricingHttp).toContain('"COMMERCE_PRICING_REQUEST_INVALID"');
    expect(pricingHttp).toContain('"COMMERCE_OVERVIEW_REQUEST_INVALID"');
  });

  it('repoints posting prerequisites and chart/account/period/rate creates + sales defaults to the native router, proven mounted and gated', () => {
    for (const token of [
      'supplyPostingPrerequisites', 'createSupplyPostingChart',
      'createSupplyPostingAccount', 'createSupplyPostingPeriod',
      'salesPostingSetup', 'createSalesPostingChart',
      'createSalesPostingAccount', 'createSalesPostingPeriod',
      'confirmSupplyPostingRate', 'confirmSalesPostingRate',
      'prepareSalesPostingDefaults', 'decideSalesPostingDefaults',
    ]) expect(route, token).not.toContain(token);
    expect(route).not.toContain('nativePostingPrerequisites');
    expect(route).not.toContain("ERPX_NATIVE_FINANCE_SETUP_CONFIG");
    for (const path of [
      "'commerce/posting-setup/prerequisites'",
      "'commerce/posting-setup/charts'",
      "'commerce/posting-setup/accounts'",
      "'commerce/posting-setup/periods'",
      "'commerce/sales-posting-setup'",
      "'commerce/sales-posting-setup/charts'",
      "'commerce/sales-posting-setup/accounts'",
      "'commerce/sales-posting-setup/periods'",
      "'commerce/posting-setup/rates'",
      "'commerce/sales-posting-setup/rates'",
      "'commerce/sales-posting-setup/defaults'",
    ]) expect(route, path).not.toContain(path);
    expect(route).not.toContain('commerce/sales-posting-setup/defaults/${p[2]}/decide');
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

  it('pins every remaining branch the Next route still owns', () => {
    for (const token of stillOwned) expect(route, token).toContain(token);
    // GET order detail stays a 404 guard so no TS owner executes the read;
    // the Axum detail handler owns the path (see native-commerce-orders-transport).
    expect(route).toContain("if(path[0]==='orders'&&path[1])throw new ApiError(404,'NOT_FOUND','Workflow action not found.');");
  });

  it('retires the POST orders branch: native save owns create and update', () => {
    expect(route).not.toContain('p[0]==="orders"&&p.length<=2');
    expect(route).not.toContain('saveOrder');
    expect(route).not.toContain('nativeCommerceOrderSave');
    expect(route).not.toContain('orderSchema');
    expect(orderHttp).toContain('const KEYS: [&str; 14]');
    expect(orderHttp).toContain('"requestId"');
    expect(orderHttp).toContain('"rfqId"');
    expect(orderHttp).toContain('post(save_create_handler)');
    expect(orderDomain).toContain('request_id');
    expect(orderDomain).toContain('rfq_id');
    expect(gate).toMatch(/"commerce",\s+"orders",\s+order_id,\s*\]/);
    expect(cutoverRoutes).toContain('"commerce-order-create"');
    expect(cutoverRoutes).toContain('"commerce-order-update"');
    expect(cutoverRoutes).toContain('tail.length === 1');
  });

  it('keeps the GET order-detail 404 guard: Rust missing-order code diverges', () => {
    // TS guard: 404 NOT_FOUND "Workflow action not found." for every id.
    // Rust detail (application order_detail -> domain not_found): 404
    // ORDER_NOT_FOUND "Order not found in this workspace." for a missing or
    // foreign order. Status and envelope match; code and message do not, so
    // the guard stays until the Rust-side code is the accepted contract.
    expect(route).toContain("if(path[0]==='orders'&&path[1])throw new ApiError(404,'NOT_FOUND','Workflow action not found.');");
    expect(orderDomain).toContain('"ORDER_NOT_FOUND"');
    expect(orderDomain).toContain('"Order not found in this workspace."');
    expect(orderHttp).toContain('get(detail_handler)');
  });

  it('retires the fulfill branch: native dispatch owns all four completion modes', () => {
    expect(route).not.toContain('p[2]==="fulfill"');
    expect(route).not.toContain('nativeCommerceOrderFulfill');
    expect(route).not.toContain('nativeCommerceGoodsReceipt');
    expect(route).not.toContain('nativeCommerceSalesDelivery');
    expect(route).not.toContain('fulfillmentSchema');
    expect(orderHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/orders/{order_id}/fulfill"');
    expect(orderHttp).toContain('receive_purchase');
    expect(orderHttp).toContain('fulfill_facts');
    expect(gate).toMatch(/"commerce",\s+"orders",\s+order_id,\s+"fulfill",/);
    expect(cutoverRoutes).toContain('"commerce-order-fulfill"');
    expect(cutoverRoutes).toContain('tail[1] === "fulfill"');
  });

  it('retires the notify branches: native sales notification handlers own all four ops', () => {
    expect(route).not.toContain('nativeQueueDeliveryNotification');
    expect(route).not.toContain('nativeUpdateCustomerNotificationSettings');
    expect(route).not.toContain('nativeSalesNotificationReconcile');
    expect(route).not.toContain('nativeRetryCustomerNotification');
    expect(route).not.toContain('salesNotificationReconciliationInput');
    const commandsHttp = read('modules/sales/server/src/adapters/notification_commands_http.rs');
    expect(commandsHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/fulfillments/{fulfillment_id}/notify"');
    expect(commandsHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/customer-notifications/settings"');
    expect(commandsHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/customer-notifications/{notification_id}/retry"');
    const reconcileHttp = read('modules/sales/server/src/adapters/sales_notification_reconciliation_http.rs');
    expect(reconcileHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/customer-notifications/{notification_id}/reconcile"');
    expect(gate).toMatch(/"commerce",\s+"fulfillments",\s+fulfillment_id,\s+"notify",/);
    expect(gate).toMatch(/"commerce",\s+"customer-notifications",\s+"settings",/);
    expect(gate).toMatch(/"commerce",\s+"customer-notifications",\s+notification_id,\s+"retry",/);
    expect(gate).toMatch(/"commerce",\s+"customer-notifications",\s+notification_id,\s+"reconcile",/);
    expect(cutoverRoutes).toContain('"commerce-fulfillment-notify"');
    expect(cutoverRoutes).toContain('"commerce-customer-notification"');
    expect(cutoverRoutes).toContain('tail[1] === "notify"');
    expect(cutoverRoutes).toContain('tail[0] === "settings"');
  });

  it('retires the pricing write branches: native sales price-list handlers own create/update/decide', () => {
    expect(route).not.toContain('nativePricing');
    expect(route).not.toContain('nativeSalesPricingCommand');
    expect(route).not.toContain('pricingWorkspace');
    const priceHttp = read('modules/sales/server/src/adapters/price_lists_http.rs');
    expect(priceHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/pricing"');
    expect(priceHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/pricing/{price_list_id}/edit"');
    expect(priceHttp).toContain('"/api/v1/holdings/{holding_slug}/commerce/pricing/{price_list_id}"');
    expect(gate).toMatch(/"commerce",\s+"pricing",\s+price_list_id,\s+"edit",/);
    expect(gate).toMatch(/"commerce",\s+"pricing",\s+price_list_id,\s+\],/);
    expect(gate).toMatch(/"commerce",\s+"pricing",\s+\],/);
    expect(cutoverRoutes).toContain('"commerce-pricing"');
    expect(cutoverRoutes).toContain('segment === "pricing"');
  });

  it('leaves pending-quotations to the native handler and gateway cutover', () => {
    expect(route).not.toContain('pending-quotations');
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
        planned('POST', s => `/api/v1/holdings/${s}/commerce/orders/{orderId}`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/orders/{orderId}/fulfill`),
        planned('GET', s => `/api/v1/holdings/${s}/commerce/orders/{orderId}`),
        planned('GET', s => `/api/v1/holdings/${s}/commerce/sales-service-products`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/sales-service-products`),
        planned('GET', s => `/api/v1/holdings/${s}/commerce/posting-setup`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/posting-setup`),
        planned('GET', s => `/api/v1/holdings/${s}/commerce/sales-goods-posting-setup`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/sales-goods-posting-setup`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/invoices/{invoiceId}/settle`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/fulfillments/{fulfillmentId}/returns`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/returns/{returnId}/reject`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/pricing`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/pricing/{priceListId}/edit`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/pricing/{priceListId}`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/fulfillments/{fulfillmentId}/notify`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/customer-notifications/settings`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/customer-notifications/{notificationId}/retry`),
        planned('POST', s => `/api/v1/holdings/${s}/commerce/customer-notifications/{notificationId}/reconcile`),
        planned('GET', s => `/api/v1/holdings/${s}/commerce/pricing`),
        planned('GET', s => `/api/v1/holdings/${s}/commerce`),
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
      expect(nativeApiPath(gateway, base, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `${base}/fulfill`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `${base}/fulfill`, hostname, 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `${base}/fulfill`, 'unregistered.example.test', 'POST'), hostname).toBe(false);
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
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/posting-setup`, hostname, 'DELETE'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/posting-setup`, 'unregistered.example.test', 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/sales-goods-posting-setup`, 'unregistered.example.test', 'POST'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/invoices/invoice-1/settle`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/invoices/invoice-1/settle`, hostname, 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/invoices/invoice-1/settle`, 'unregistered.example.test', 'POST'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/fulfillments/fulfillment-1/returns`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/fulfillments/fulfillment-1/returns`, hostname, 'DELETE'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/returns/return-1/reject`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/pricing`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/pricing`, hostname, 'GET'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/pricing`, 'unregistered.example.test', 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce`, hostname, 'GET'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce`, hostname, 'POST'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce`, 'unregistered.example.test', 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/pricing`, 'unregistered.example.test', 'POST'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/pricing/price-list-1/edit`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/pricing/price-list-1/edit`, hostname, 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/pricing/price-list-1`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/pricing/price-list-1`, hostname, 'DELETE'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/fulfillments/fulfillment-1/notify`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/fulfillments/fulfillment-1/notify`, hostname, 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/fulfillments/fulfillment-1/notify`, 'unregistered.example.test', 'POST'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/customer-notifications/settings`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/customer-notifications/settings`, hostname, 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/customer-notifications/notification-1/retry`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/customer-notifications/notification-1/retry`, 'unregistered.example.test', 'POST'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/customer-notifications/notification-1/reconcile`, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/customer-notifications/notification-1/retry`, hostname, 'DELETE'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/returns/return-1/approve`, hostname, 'POST'), hostname).toBe(false);
      expect(nativeApiPath(gateway, `/api/v1/holdings/${holdingSlug}/commerce/returns/return-1/complete`, hostname, 'POST'), hostname).toBe(false);
    }
  });
});
