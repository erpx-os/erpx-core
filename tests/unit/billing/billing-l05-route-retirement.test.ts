import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import { loadNativeApiPaths } from '../../../scripts/local/native-api-paths';

// L05 billing deletion (delete.l05.billing): the TypeScript handlers for
// platform ai-gateway, platform target, and holding billing forecast are
// retired. The Rust owner routes and the gateway pins are the sole surface;
// these files must stay absent so no app re-export can resurrect them.
const read = (path: string) =>
  readFile(new URL(`../../../${path}`, import.meta.url), 'utf8');

const handlers = [
  'products/admin/ui/src/routes/api/v1/platform/billing/ai-gateway/route.ts',
  'products/admin/ui/src/routes/api/v1/platform/billing/target/route.ts',
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/billing/forecast/route.ts',
  'products/admin/ui/src/routes/api/v1/platform/billing/[[...path]]/route.ts',
  'products/admin/ui/src/routes/api/v1/holdings/[holdingSlug]/billing/[[...path]]/route.ts',
];

const reExports = [
  'apps/admin/src/app/api/v1/platform/billing/ai-gateway/route.ts',
  'apps/admin/src/app/api/v1/platform/billing/target/route.ts',
  'apps/admin/src/app/api/v1/holdings/[holdingSlug]/billing/forecast/route.ts',
  'apps/compat/src/app/api/v1/platform/billing/ai-gateway/route.ts',
  'apps/compat/src/app/api/v1/platform/billing/target/route.ts',
  'apps/compat/src/app/api/v1/holdings/[holdingSlug]/billing/forecast/route.ts',
  'apps/admin/src/app/api/v1/platform/billing/[[...path]]/route.ts',
  'apps/admin/src/app/api/v1/holdings/[holdingSlug]/billing/[[...path]]/route.ts',
];

describe('L05 billing TS handlers retired', () => {
  it('keeps the three product handlers and every app re-export deleted', async () => {
    for (const file of [...handlers, ...reExports]) {
      await expect(read(file), file).rejects.toThrow();
    }
  });

  it('registers the Rust owner routes for ai-gateway, target, and forecast', async () => {
    const gateway = await read('modules/agent/server/src/adapters/gateway_http.rs');
    expect(gateway).toContain('"/api/v1/platform/billing/ai-gateway"');
    expect(gateway).toContain('"/api/v1/platform/billing/ai-gateway/{*path}"');

    const target = await read(
      'modules/billing/server/src/adapters/native_r3_platform_billing_target.rs',
    );
    expect(target).toContain('.route("/api/v1/platform/billing/target", get(target))');

    const forecast = await read('modules/billing/server/src/adapters/forecast_http.rs');
    expect(forecast).toContain('"/api/v1/holdings/{holding_slug}/billing/forecast"');
    expect(forecast).toContain('billing_forecast_router');
  });

  it('pins every retired route to the native gateway', () => {
    const cfg = loadNativeApiPaths(
      new URL('../../../scripts/local/native-api-paths.json', import.meta.url).pathname,
    );
    expect(cfg.holdingPaths).toContainEqual({ method: 'GET', path: 'billing/forecast' });
    expect(cfg.holdingPaths).toContainEqual({ method: 'GET', path: 'billing/target' });
    expect(cfg.platform ?? []).toContainEqual({
      host: 'admin.jesadakorn.com',
      method: 'GET',
      path: '/api/v1/platform/billing/target',
    });
    expect(cfg.platformPrefixes ?? []).toContainEqual({
      host: 'erpx-internal.jesadakorn.com',
      path: '/api/v1/platform/billing/ai-gateway',
    });
    expect(cfg.platform ?? []).toContainEqual({
      host: 'admin.jesadakorn.com',
      method: 'GET',
      path: '/api/v1/platform/billing',
    });
    expect(cfg.platform ?? []).toContainEqual({
      host: 'erpx-internal.jesadakorn.com',
      method: 'GET',
      path: '/api/v1/platform/billing',
    });
    for (const path of [
      'billing/stripe/portal',
      'billing/stripe/setup',
      'billing/stripe/resolve-legacy',
      'billing/payment-mode',
    ])
      expect(cfg.holdingPaths).toContainEqual({ method: 'POST', path });
  });

  it('registers the Rust accounts route and the payment mount', async () => {
    const accounts = await read(
      'modules/billing/server/src/adapters/platform_accounts_http.rs',
    );
    expect(accounts).toContain('"/api/v1/platform/billing"');

    const composition = await read(
      'platform/composition/src/private_development_api.rs',
    );
    expect(composition).toContain('billing_payment_command_router');
    expect(composition).toContain('BillingPaymentBackend');
    expect(composition).not.toContain('PgBillingPaymentCommand');

    const billingStripe = await read('platform/composition/src/billing_stripe.rs');
    expect(billingStripe).toContain('CompositionStripePayment');
  });
});
